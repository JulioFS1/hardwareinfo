//! Ícone na área de notificação, com menu e avisos.
//!
//! O ícone pertence a uma janela invisível em uma thread própria, para
//! responder mesmo com a janela principal ocupada ou escondida.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{
                NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIIF_WARNING,
                NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_BALLOONUSERCLICK, NIN_SELECT,
                NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
                DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, HICON, KillTimer,
                LoadIconW, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage,
                RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, SetTimer,
                TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP,
                WM_CONTEXTMENU, WM_DESTROY, WM_NULL, WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW,
                WS_OVERLAPPED,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

use super::collector_error;
use crate::{
    core::{error::CollectorError, hardware::Field, liveness},
    platform::{TrayEvent, TrayMenu},
};

pub const CLASS: PCWSTR = w!("HardwareMonitorBandeja");
const WM_ICON: u32 = WM_APP + 1;
const WM_COMMANDS: u32 = WM_APP + 2;
/// Prazo para uma janela auxiliar existir.
pub const PATIENCE: Duration = Duration::from_secs(5);
/// Outra cópia foi aberta. O parâmetro é a versão dela.
pub const WM_SECOND_INSTANCE: u32 = WM_APP + 3;
/// Resposta de quem vai fechar para dar lugar a outra versão.
pub const QUITTING: usize = 2;
pub const SHOWN: usize = 1;
/// A janela desta cópia parou de responder.
pub const FROZEN: usize = 3;

const ICON_ID: u32 = 1;
/// Logo depois do logon, o Explorer pode ainda não aceitar ícones.
const RETRY: usize = 1;
const RETRY_MILLISECONDS: u32 = 2_000;
const ITEMS: [(usize, TrayEvent); 4] = [
    (1, TrayEvent::Open),
    (2, TrayEvent::ToggleOverlay),
    (3, TrayEvent::TogglePause),
    (4, TrayEvent::Quit),
];

/// Versão do aplicativo em um número, para comparar duas cópias.
pub fn version() -> usize {
    let parts = env!("CARGO_PKG_VERSION").split('.');
    parts.fold(0, |all, part| all * 1_000 + part.parse().unwrap_or(0))
}

enum Command {
    Tip(String),
    Menu(TrayMenu),
    Notify {
        title: String,
        text: String,
        urgent: bool,
    },
    Stop,
}

type Commands = Arc<Mutex<VecDeque<Command>>>;

pub struct Tray {
    /// Endereço da janela invisível. `HWND` não pode mudar de thread.
    window: usize,
    commands: Commands,
    visible: Arc<AtomicBool>,
    events: Receiver<TrayEvent>,
    thread: Option<JoinHandle<()>>,
}

impl Tray {
    pub fn start(notify: impl Fn() + Send + 'static) -> Field<Self> {
        let commands = Commands::default();
        let (sender, events) = mpsc::channel();
        let (ready, started) = mpsc::channel();
        let shared = commands.clone();
        let visible = Arc::new(AtomicBool::new(false));
        let shown = visible.clone();
        let thread = thread::Builder::new()
            .name("bandeja".into())
            .spawn(move || {
                let state = State {
                    icon: NOTIFYICONDATAW::default(),
                    taskbar_created: 0,
                    commands: shared,
                    visible: shown,
                };
                OUTPUT.with(|output| {
                    *output.borrow_mut() = Some(Output {
                        events: sender,
                        notify: Box::new(notify),
                    });
                });
                match create(state) {
                    Ok(window) => {
                        if ready.send(Ok(window.0 as usize)).is_err() {
                            // Ninguém mais espera por esta janela.
                            // SAFETY: ela pertence a esta thread.
                            let _ = unsafe { DestroyWindow(window) };
                        }
                        pump();
                    }
                    Err(error) => {
                        let _ = ready.send(Err(error));
                    }
                }
            })
            .map_err(|error| CollectorError::Query(error.to_string()))?;
        // Um Explorer travado não pode segurar a janela principal.
        let window = started
            .recv_timeout(PATIENCE)
            .map_err(|_| CollectorError::Query("a thread do ícone não respondeu".into()))??;
        Ok(Self {
            window,
            commands,
            visible,
            events,
            thread: Some(thread),
        })
    }

    fn send(&self, command: Command) {
        let mut commands = self.commands.lock().unwrap_or_else(PoisonError::into_inner);
        commands.push_back(command);
        drop(commands);
        // SAFETY: a janela vive até `Stop`, enviado só em `drop`.
        let sent = unsafe {
            let window = HWND(self.window as *mut _);
            PostMessageW(Some(window), WM_COMMANDS, WPARAM(0), LPARAM(0))
        };
        if let Err(error) = sent {
            tracing::warn!(%error, "o ícone da bandeja não respondeu");
        }
    }

    /// O Windows aceitou o ícone. Até lá, novas tentativas seguem sozinhas.
    pub fn is_visible(&self) -> bool {
        self.visible.load(Ordering::Relaxed)
    }

    pub fn try_events(&self) -> impl Iterator<Item = TrayEvent> {
        self.events.try_iter()
    }

    pub fn set_tip(&self, text: String) {
        self.send(Command::Tip(text));
    }

    pub fn set_menu(&self, menu: TrayMenu) {
        self.send(Command::Menu(menu));
    }

    pub fn notify(&self, title: String, text: String, urgent: bool) {
        self.send(Command::Notify {
            title,
            text,
            urgent,
        });
    }
}

impl Drop for Tray {
    /// Espera o ícone sair, para ele não ficar na bandeja sem dono.
    fn drop(&mut self) {
        self.send(Command::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct State {
    icon: NOTIFYICONDATAW,
    /// Mensagem do Explorer quando a barra de tarefas é recriada.
    taskbar_created: u32,
    commands: Commands,
    visible: Arc<AtomicBool>,
}

struct Output {
    events: Sender<TrayEvent>,
    notify: Box<dyn Fn()>,
}

// O Explorer entrega cliques enquanto a thread espera a resposta dele em
// `Shell_NotifyIconW`, com `STATE` em uso. O que um clique precisa fica à
// parte, para ele não se perder.
thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static OUTPUT: RefCell<Option<Output>> = const { RefCell::new(None) };
    static MENU: Cell<TrayMenu> = const { Cell::new(TrayMenu { paused: false, overlay: false }) };
}

fn with_state<R>(run: impl FnOnce(&mut State) -> R) -> Option<R> {
    // Uma mensagem enviada por uma chamada nossa encontra o estado em uso.
    STATE.with(|state| Some(run(state.try_borrow_mut().ok()?.as_mut()?)))
}

fn create(mut state: State) -> Field<HWND> {
    // SAFETY: a classe usa um procedimento válido por todo o programa. O ícone
    // 1 é embutido por `build.rs`; sem ele, o sistema usa um padrão.
    unsafe {
        let module = GetModuleHandleW(None).map_err(|e| collector_error(&e))?;
        let instance = HINSTANCE::from(module);
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            // A classe continua registrada se o ícone já foi criado antes.
            tracing::debug!("classe da bandeja já registrada");
        }
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS,
            w!("Hardware Monitor"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
        .map_err(|e| collector_error(&e))?;
        let icon = LoadIconW(Some(instance), PCWSTR(1 as _));
        state.taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        state.icon = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window,
            uID: ICON_ID,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: WM_ICON,
            hIcon: icon.unwrap_or(HICON::default()),
            ..Default::default()
        };
        copy_text(&mut state.icon.szTip, "Hardware Monitor");
        if !add(&mut state) {
            tracing::info!("o Windows ainda não aceitou o ícone na bandeja");
            SetTimer(Some(window), RETRY, RETRY_MILLISECONDS, None);
        }
        STATE.with(|place| *place.borrow_mut() = Some(state));
        Ok(window)
    }
}

fn add(state: &mut State) -> bool {
    // SAFETY: a estrutura está completa e a janela pertence a esta thread.
    unsafe {
        // Com o Explorer ocupado, a inclusão pode falhar por demora e mesmo
        // assim ter valido. Nesse caso, a alteração funciona.
        let added = Shell_NotifyIconW(NIM_ADD, &state.icon).as_bool()
            || Shell_NotifyIconW(NIM_MODIFY, &state.icon).as_bool();
        state.icon.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let added = added && Shell_NotifyIconW(NIM_SETVERSION, &state.icon).as_bool();
        state.visible.store(added, Ordering::Relaxed);
        added
    }
}

/// Copia o que cabe, sempre terminado em zero e sem partir um caractere.
fn copy_text<const N: usize>(place: &mut [u16; N], text: &str) {
    *place = [0; N];
    let mut used = 0;
    for letter in text.chars() {
        let end = used + letter.len_utf16();
        if end >= N {
            break;
        }
        letter.encode_utf16(&mut place[used..end]);
        used = end;
    }
}

/// Laço de mensagens de uma thread com janelas.
pub fn pump() {
    let mut message = MSG::default();
    // SAFETY: a mensagem vive durante as chamadas. O laço termina com
    // `PostQuitMessage`, ou com -1 em caso de erro.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
    }
}

extern "system" fn procedure(window: HWND, message: u32, first: WPARAM, second: LPARAM) -> LRESULT {
    match message {
        WM_COMMANDS => {
            commands(window);
            LRESULT(0)
        }
        WM_ICON => {
            // Na versão 4, o evento vem na metade baixa do segundo parâmetro.
            match (second.0 & 0xFFFF) as u32 {
                NIN_SELECT | NIN_BALLOONUSERCLICK => emit(TrayEvent::Open),
                WM_CONTEXTMENU => menu(window),
                _ => {}
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if with_state(add) == Some(true) {
                // SAFETY: o temporizador pertence a esta janela.
                let _ = unsafe { KillTimer(Some(window), RETRY) };
            }
            LRESULT(0)
        }
        WM_SECOND_INSTANCE if liveness::is_frozen() => LRESULT(FROZEN as isize),
        WM_SECOND_INSTANCE => {
            let same = first.0 == version();
            emit(if same {
                TrayEvent::Open
            } else {
                TrayEvent::Quit
            });
            LRESULT(if same { SHOWN } else { QUITTING } as isize)
        }
        WM_DESTROY => {
            // SAFETY: a estrutura identifica o ícone criado por esta janela.
            with_state(|state| unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &state.icon);
            });
            // SAFETY: encerra só o laço desta thread.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => {
            let created =
                with_state(|state| message == state.taskbar_created && message != 0 && add(state));
            if created == Some(true) {
                return LRESULT(0);
            }
            // SAFETY: repassa os mesmos parâmetros recebidos.
            unsafe { DefWindowProcW(window, message, first, second) }
        }
    }
}

fn emit(event: TrayEvent) {
    OUTPUT.with_borrow(|output| {
        if let Some(output) = output {
            let _ = output.events.send(event);
            (output.notify)();
        }
    });
}

fn commands(window: HWND) {
    let stop = with_state(|state| {
        let pending = state.commands.clone();
        let mut pending = pending.lock().unwrap_or_else(PoisonError::into_inner);
        let mut stop = false;
        for command in pending.drain(..) {
            match command {
                Command::Tip(text) => copy_text(&mut state.icon.szTip, &text),
                Command::Menu(menu) => {
                    MENU.set(menu);
                    continue;
                }
                Command::Notify {
                    title,
                    text,
                    urgent,
                } => {
                    copy_text(&mut state.icon.szInfoTitle, &title);
                    copy_text(&mut state.icon.szInfo, &text);
                    state.icon.dwInfoFlags = if urgent { NIIF_WARNING } else { NIIF_INFO };
                    state.icon.uFlags |= NIF_INFO;
                }
                Command::Stop => {
                    stop = true;
                    break;
                }
            }
            // SAFETY: a estrutura está completa e identifica o nosso ícone.
            unsafe {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &state.icon);
            }
            // Sem isto, a próxima mudança repetiria o aviso.
            state.icon.uFlags &= !NIF_INFO;
        }
        stop
    });
    if stop == Some(true) {
        // SAFETY: a janela pertence a esta thread.
        unsafe {
            let _ = DestroyWindow(window);
        }
    }
}

fn menu(window: HWND) {
    let state = MENU.get();
    let labels = [
        "Abrir o Hardware Monitor",
        if state.overlay {
            "Ocultar o painel flutuante"
        } else {
            "Mostrar o painel flutuante"
        },
        if state.paused {
            "Retomar o monitoramento"
        } else {
            "Pausar o monitoramento"
        },
        "Sair",
    ];
    // SAFETY: o menu é criado, usado e destruído aqui. Trazer a janela para a
    // frente e enviar uma mensagem vazia é o que o Windows pede para o menu
    // fechar com um clique fora dele.
    let chosen = unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        for ((id, event), label) in ITEMS.into_iter().zip(labels) {
            if event == TrayEvent::Quit {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            }
            let _ = AppendMenuW(menu, MF_STRING, id, &HSTRING::from(label));
        }
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let _ = SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, flags, at.x, at.y, None, window, None);
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        usize::try_from(chosen.0).unwrap_or(0)
    };
    if let Some((_, event)) = ITEMS.into_iter().find(|(id, _)| *id == chosen) {
        emit(event);
    }
}
