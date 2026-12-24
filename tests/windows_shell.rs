//! Início com o Windows, bandeja e instância única, no sistema de verdade.
#![cfg(windows)]

use std::process::Command;

use hardware_monitor::platform::{self, Autostart, Tray};

#[test]
#[ignore = "muda o Registro do usuário"]
fn starting_with_windows_can_be_turned_on_and_off() {
    let before = platform::autostart();
    let command = r#""C:\pasta com espaço\app.exe" --minimizado"#;
    platform::set_autostart(Some(command)).unwrap();
    let on = Autostart::On {
        command: command.into(),
    };
    assert_eq!(platform::autostart(), on);
    platform::set_autostart(None).unwrap();
    assert_eq!(platform::autostart(), Autostart::Off);
    // Desligar o que já está desligado não é um erro.
    platform::set_autostart(None).unwrap();
    if let Autostart::On { command } = before {
        platform::set_autostart(Some(&command)).unwrap();
    }
}

#[test]
#[ignore = "mostra um ícone e um aviso"]
fn the_tray_icon_can_be_created_twice_and_removed() {
    for _ in 0..2 {
        match Tray::start(|| {}) {
            Ok(tray) => {
                tray.set_tip("x".repeat(500));
                tray.notify("Teste".into(), "Aviso de teste".into(), true);
                drop(tray);
                println!("ícone criado e removido");
            }
            // Uma sessão sem barra de tarefas não aceita ícones.
            Err(error) => println!("sem bandeja nesta sessão: {error}"),
        }
    }
}

#[test]
#[ignore = "abre outro processo"]
fn a_second_copy_gives_up_while_the_first_is_open() {
    let instance = platform::single_instance();
    assert!(instance.is_some());
    let program = env!("CARGO_BIN_EXE_hardware-monitor");
    let status = Command::new(program).status().unwrap();
    assert!(status.success());
}
