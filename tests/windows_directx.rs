//! Depois de uma abertura que não terminou, a janela abre com DirectX.
#![cfg(windows)]

use std::{
    fs,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use hardware_monitor::app;

#[test]
#[ignore = "abre a janela do aplicativo"]
fn the_window_opens_with_directx_after_a_failed_opening() {
    let folder = app::data_dir().unwrap();
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("abertura.txt");
    fs::write(&path, "tentando opengl").unwrap();

    let program = env!("CARGO_BIN_EXE_hardware-monitor");
    let mut window = Command::new(program).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(120);
    let mut last = String::new();
    while last != "directx" && Instant::now() < deadline {
        thread::sleep(Duration::from_secs(1));
        last = fs::read_to_string(&path).unwrap_or_default();
    }
    let _ = window.kill();
    let _ = window.wait();
    let _ = fs::remove_file(&path);
    assert_eq!(last, "directx");
}
