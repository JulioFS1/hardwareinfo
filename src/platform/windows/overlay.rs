//! Painel flutuante: uma janela comum, translúcida, que fica acima das outras e
//! deixa os cliques passarem.
//!
//! Nada é injetado em outros programas. Por isso ele não aparece sobre jogos em
//! tela cheia exclusiva, que tomam o monitor inteiro para si.

use std::{
    cell::RefCell,
    sync::{Arc, Mutex, Once, PoisonError, mpsc},
    thread::{self, JoinHandle},
};

use windows::{
    Win32::{
        Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::Gdi::{
            ANTIALIASED_QUALITY, AddFontMemResourceEx, BeginPaint, BitBlt, CLIP_DEFAULT_PRECIS,
            CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreateSolidBrush,
            DEFAULT_CHARSET, DeleteDC, DeleteObject, EndPaint, FW_MEDIUM, FillRect, GetDC,
            GetMonitorInfoW, GetTextExtentPoint32W, HDC, HFONT, InvalidateRect,
            MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, OUT_DEFAULT_PRECIS,
            PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
            TextOutW,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::GetDpiForWindow,
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_TOPMOST, LWA_ALPHA,
                PostMessageW, PostQuitMessage, RegisterClassW, SWP_NOACTIVATE, SWP_SHOWWINDOW,
                SetLayeredWindowAttributes, SetWindowPos, WM_APP, WM_DESTROY, WM_DISPLAYCHANGE,
                WM_PAINT, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
                WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

use super::{
    collector_error,
    tray::{PATIENCE, pump},
};
use crate::{
    assets,
    core::{
        error::CollectorError,
        hardware::Field,
        overlay::{Scene, Tone},
    },
};

/// As fontes embutidas valem para o programa inteiro.
static FONTS: Once = Once::new();

const CLASS: PCWSTR = w!("HardwareMonitorPainel");
const WM_SCENE: u32 = WM_APP + 1;
const WM_STOP: u32 = WM_APP + 2;

/// Distância até a borda da tela e entre a borda do painel e o texto.
const MARGIN: f32 = 12.0;
const PADDING: f32 = 9.0;

const BACKGROUND: COLORREF = rgb(0x10, 0x17, 0x26);
const ACCENT: COLORREF = rgb(0x13, 0xAF, 0xC8);
const NAME: COLORREF = rgb(0xB4, 0xC0, 0xD4);

const fn rgb(red: u8, green: u8, blue: u8) -> COLORREF {
    COLORREF(red as u32 | (green as u32) << 8 | (blue as u32) << 16)
}

fn color(tone: Tone) -> COLORREF {
    match tone {
        Tone::Normal => rgb(0xFF, 0xFF, 0xFF),
        Tone::Muted => rgb(0x9A, 0xA6, 0xBA),
        Tone::Alert => rgb(0xFF, 0xB4, 0x3C),
    }
}

type Shared = Arc<Mutex<Option<Scene>>>;

pub struct Overlay {
    /// Endereço da janela. `HWND` não pode mudar de thread.
    window: usize,
    scene: Shared,
    thread: Option<JoinHandle<()>>,
}

impl Overlay {
    pub fn start() -> Field<Self> {
        let scene = Shared::default();
        let shared = scene.clone();
        let (ready, started) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("painel".into())
            .spawn(move || match create(shared) {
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
            })
            .map_err(|error| CollectorError::Query(error.to_string()))?;
        // Um Explorer travado não pode segurar a janela principal.
        let window = started
            .recv_timeout(PATIENCE)
            .map_err(|_| CollectorError::Query("a thread do painel não respondeu".into()))??;
        Ok(Self {
            window,
            scene,
            thread: Some(thread),
        })
    }

    /// Troca o conteúdo. A primeira chamada torna o painel visível.
    pub fn show(&self, scene: Scene) {
        *self.scene.lock().unwrap_or_else(PoisonError::into_inner) = Some(scene);
        self.post(WM_SCENE);
    }

    fn post(&self, message: u32) {
        // SAFETY: a janela vive até `WM_STOP`, enviado só em `drop`.
        let sent = unsafe {
            let window = HWND(self.window as *mut _);
            PostMessageW(Some(window), message, WPARAM(0), LPARAM(0))
        };
        if let Err(error) = sent {
            tracing::warn!(%error, "o painel flutuante não respondeu");
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.post(WM_STOP);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Medidas de uma cena, em pixels da tela.
#[derive(Default, PartialEq)]
struct Metrics {
    name_width: i32,
    /// Largura de cada coluna de valores.
    columns: Vec<i32>,
    row: i32,
    padding: i32,
    gap: i32,
}

impl Metrics {
    fn size(&self, lines: usize) -> (i32, i32) {
        let columns: i32 = self.columns.iter().map(|width| self.gap + width).sum();
        let width = self.name_width + columns + self.padding * 2;
        let height = self.row * i32::try_from(lines).unwrap_or(1) + self.padding * 2;
        (width, height)
    }
}

struct State {
    shared: Shared,
    scene: Option<Scene>,
    fonts: Option<Fonts>,
    metrics: Metrics,
}

struct Fonts {
    /// Altura com que foram criadas.
    height: i32,
    name: HFONT,
    value: HFONT,
}

impl Fonts {
    fn new(height: i32) -> Self {
        let create = |face: PCWSTR| {
            // SAFETY: o nome é uma constante terminada em zero. Uma fonte
            // desconhecida é trocada pelo sistema por outra parecida.
            unsafe {
                CreateFontW(
                    -height,
                    0,
                    0,
                    0,
                    FW_MEDIUM.0.cast_signed(),
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    ANTIALIASED_QUALITY,
                    0,
                    face,
                )
            }
        };
        Self {
            height,
            name: create(w!("IBM Plex Sans Medm")),
            value: create(w!("JetBrains Mono Medium")),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        // SAFETY: nenhum contexto de desenho continua com elas selecionadas.
        unsafe {
            let _ = DeleteObject(self.name.into());
            let _ = DeleteObject(self.value.into());
        }
    }
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn create(shared: Shared) -> Field<HWND> {
    // SAFETY: a classe usa um procedimento válido por todo o programa, e os
    // arquivos de fonte são estáticos.
    unsafe {
        FONTS.call_once(|| {
            for font in [assets::PLEX_MEDIUM, assets::JETBRAINS_MEDIUM] {
                let mut added = 0_u32;
                let length = u32::try_from(font.len()).unwrap_or(0);
                AddFontMemResourceEx(font.as_ptr().cast(), length, None, &raw mut added);
            }
        });
        let module = GetModuleHandleW(None).map_err(|e| collector_error(&e))?;
        let instance = HINSTANCE::from(module);
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        };
        // Falha se o painel já foi aberto antes, e a classe continua valendo.
        RegisterClassW(&class);
        STATE.set(Some(State {
            shared,
            scene: None,
            fonts: None,
            metrics: Metrics::default(),
        }));
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            CLASS,
            w!("Painel do Hardware Monitor"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance),
            None,
        )
        .map_err(|e| collector_error(&e))
    }
}

fn with_state<R>(run: impl FnOnce(&mut State) -> R) -> Option<R> {
    // Mudar a janela pode entregar outra mensagem com o estado em uso.
    STATE.with(|state| Some(run(state.try_borrow_mut().ok()?.as_mut()?)))
}

extern "system" fn procedure(window: HWND, message: u32, first: WPARAM, second: LPARAM) -> LRESULT {
    match message {
        WM_SCENE | WM_DISPLAYCHANGE => {
            update(window);
            LRESULT(0)
        }
        WM_PAINT => {
            paint(window);
            LRESULT(0)
        }
        WM_STOP => {
            // SAFETY: a janela pertence a esta thread.
            unsafe {
                let _ = DestroyWindow(window);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            STATE.set(None);
            // SAFETY: encerra só o laço desta thread.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: repassa os mesmos parâmetros recebidos.
        _ => unsafe { DefWindowProcW(window, message, first, second) },
    }
}

/// Mede o conteúdo novo e ajusta o tamanho e o lugar da janela.
fn update(window: HWND) {
    let placed = with_state(|state| {
        let next = state.shared.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(next) = next.clone() {
            // As colunas só crescem enquanto o formato é o mesmo, para o painel
            // não mudar de tamanho a cada leitura.
            let same = state.scene.as_ref().is_some_and(|scene| {
                let cells = |s: &Scene| s.lines.iter().map(|l| l.cells.len()).collect::<Vec<_>>();
                let shape = |s: &Scene| (s.text_size, cells(s));
                shape(scene) == shape(&next)
            });
            if !same {
                state.metrics = Metrics::default();
            }
            state.scene = Some(next);
        }
        drop(next);
        let scene = state.scene.as_ref()?;
        // SAFETY: a janela pertence a esta thread.
        let scale = unsafe { GetDpiForWindow(window) }.max(96) as f32 / 96.0;
        let height = (f32::from(scene.text_size) * scale).round() as i32;
        if state.fonts.as_ref().is_none_or(|f| f.height != height) {
            state.fonts = Some(Fonts::new(height));
            state.metrics = Metrics::default();
        }
        let fonts = state.fonts.as_ref()?;
        state.metrics = measure(window, scene, fonts, scale, &state.metrics);
        let size = state.metrics.size(scene.lines.len());
        Some((size, place(scene, size, scale), scene.opacity))
    });
    let Some(Some(((width, height), at, opacity))) = placed else {
        return;
    };
    // SAFETY: a janela pertence a esta thread.
    unsafe {
        let alpha = (u32::from(opacity.min(100)) * 255 / 100) as u8;
        let _ = SetLayeredWindowAttributes(window, COLORREF(0), alpha, LWA_ALPHA);
        let _ = InvalidateRect(Some(window), None, false);
        // Repetido a cada mudança, porque outra janela pode ter passado à frente.
        let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
        let _ = SetWindowPos(window, Some(HWND_TOPMOST), at.x, at.y, width, height, flags);
    }
}

fn measure(window: HWND, scene: &Scene, fonts: &Fonts, scale: f32, before: &Metrics) -> Metrics {
    // SAFETY: o contexto é devolvido no fim, com a fonte original.
    unsafe {
        let screen = GetDC(Some(window));
        let width = |font: HFONT, text: &str| {
            let old = SelectObject(screen, font.into());
            let mut size = SIZE::default();
            let _ = GetTextExtentPoint32W(screen, &HSTRING::from(text), &mut size);
            SelectObject(screen, old);
            size.cx
        };
        let names = scene.lines.iter().map(|line| width(fonts.name, &line.name));
        let mut columns = before.columns.clone();
        for line in &scene.lines {
            for (index, cell) in line.cells.iter().enumerate() {
                let width = width(fonts.value, &cell.text);
                match columns.get_mut(index) {
                    Some(column) => *column = width.max(*column),
                    None => columns.push(width),
                }
            }
        }
        let metrics = Metrics {
            name_width: names.max().unwrap_or(0).max(before.name_width),
            columns,
            row: fonts.height * 3 / 2,
            padding: (PADDING * scale) as i32,
            gap: fonts.height,
        };
        ReleaseDC(Some(window), screen);
        metrics
    }
}

/// Canto escolhido da tela principal, sem cobrir a barra de tarefas.
fn place(scene: &Scene, (width, height): (i32, i32), scale: f32) -> POINT {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: a estrutura declara o próprio tamanho.
    unsafe {
        let primary = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let _ = GetMonitorInfoW(primary, &mut info);
    }
    let (area, margin) = (info.rcWork, (MARGIN * scale) as i32);
    POINT {
        x: if scene.corner.is_left() {
            area.left + margin
        } else {
            area.right - margin - width
        },
        y: if scene.corner.is_top() {
            area.top + margin
        } else {
            area.bottom - margin - height
        },
    }
}

fn paint(window: HWND) {
    let mut info = PAINTSTRUCT::default();
    // SAFETY: `BeginPaint` e `EndPaint` formam um par, e tudo o que é criado
    // entre eles é liberado antes do fim, já fora do contexto de desenho.
    unsafe {
        let screen = BeginPaint(window, &mut info);
        with_state(|state| {
            let (Some(scene), Some(fonts)) = (&state.scene, &state.fonts) else {
                return;
            };
            let (width, height) = state.metrics.size(scene.lines.len());
            // Desenha fora da tela primeiro, para não piscar.
            let canvas = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let old = SelectObject(canvas, bitmap.into());
            draw(canvas, scene, fonts, &state.metrics, (width, height));
            let _ = BitBlt(screen, 0, 0, width, height, Some(canvas), 0, 0, SRCCOPY);
            SelectObject(canvas, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(canvas);
        });
        let _ = EndPaint(window, &info);
    }
}

fn draw(canvas: HDC, scene: &Scene, fonts: &Fonts, metrics: &Metrics, size: (i32, i32)) {
    let (width, height) = size;
    let fill = |color, right| {
        let area = RECT {
            left: 0,
            top: 0,
            right,
            bottom: height,
        };
        // SAFETY: o pincel é liberado logo depois do único uso.
        unsafe {
            let brush = CreateSolidBrush(color);
            FillRect(canvas, &area, brush);
            let _ = DeleteObject(brush.into());
        }
    };
    fill(BACKGROUND, width);
    fill(ACCENT, (metrics.padding / 4).max(2));
    let write = |font: HFONT, color, text: &str, x: i32, y: i32, column: Option<i32>| {
        let text = HSTRING::from(text);
        // SAFETY: o contexto e a fonte valem durante a chamada, e a fonte
        // original volta no fim.
        unsafe {
            let old = SelectObject(canvas, font.into());
            SetBkMode(canvas, TRANSPARENT);
            SetTextColor(canvas, color);
            let mut size = SIZE::default();
            let _ = GetTextExtentPoint32W(canvas, &text, &mut size);
            let x = column.map_or(x, |column| x + column - size.cx);
            let _ = TextOutW(canvas, x, y + (metrics.row - size.cy) / 2, &text);
            SelectObject(canvas, old);
        }
    };
    let mut y = metrics.padding;
    for line in &scene.lines {
        write(fonts.name, NAME, &line.name, metrics.padding, y, None);
        let mut x = metrics.padding + metrics.name_width;
        for (cell, column) in line.cells.iter().zip(&metrics.columns) {
            x += metrics.gap;
            write(
                fonts.value,
                color(cell.tone),
                &cell.text,
                x,
                y,
                Some(*column),
            );
            x += column;
        }
        y += metrics.row;
    }
}
