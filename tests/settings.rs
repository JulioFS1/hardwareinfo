use std::{fs, path::PathBuf};

use hardware_monitor::{
    app::settings::{Settings, ThemeChoice, load, save},
    collectors::SensorSource,
};

fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    dir
}

#[test]
fn settings_survive_a_round_trip() {
    let path = folder("ida-e-volta").join("config.json");
    let mut settings = Settings {
        theme: ThemeChoice::Dark,
        scale: 1.25,
        ..Settings::default()
    };
    settings.intervals.insert("cpu".into(), 5);
    save(&path, &settings).unwrap();
    assert_eq!(load(&path), settings);
}

#[test]
fn missing_partial_and_out_of_range_files_are_accepted() {
    let dir = folder("parcial");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.json");
    assert_eq!(load(&path), Settings::default());
    fs::write(&path, r#"{"scale": 40, "intervals": {"cpu": 0}}"#).unwrap();
    let settings = load(&path);
    assert_eq!(settings.scale, 1.5);
    assert_eq!(settings.intervals["cpu"], 1);
    assert_eq!(settings.theme, ThemeChoice::Light);
}

#[test]
fn a_corrupt_file_is_kept_aside() {
    let dir = folder("corrompido");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.json");
    fs::write(&path, "{ isto não é json").unwrap();
    assert_eq!(load(&path), Settings::default());
    assert!(!path.exists());
    assert!(dir.join("config.invalido.json").exists());
}

#[test]
fn the_choice_of_version_0_9_is_kept() {
    let dir = folder("versao-0-9");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.json");
    fs::write(&path, r#"{"external": {"on": true, "port": 9000}}"#).unwrap();
    let settings = load(&path);
    assert_eq!(settings.external.source, SensorSource::LibreHardwareMonitor);
    assert_eq!(settings.external.port, 9000);
    save(&path, &settings).unwrap();
    assert_eq!(load(&path), settings);
}
