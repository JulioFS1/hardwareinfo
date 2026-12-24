//! Dispositivos e processos deste computador.

use std::{process::Command, time::Duration};

use hardware_monitor::{
    core::devices::{Category, Device, Inventory, Operation, State},
    monitoring::device_control,
    platform::{self, Applied},
};

/// Lista do Windows. Nas outras plataformas, a coleta ainda não existe.
fn inventory() -> Option<Inventory> {
    let devices = platform::devices();
    assert_eq!(devices.is_ok(), cfg!(windows));
    devices.ok().map(Inventory::new)
}

#[test]
fn the_tree_has_names_drivers_and_one_way_up() {
    let Some(inventory) = inventory() else {
        return;
    };
    let devices = inventory.devices();
    let count = |test: &dyn Fn(&Device) -> bool| devices.iter().filter(|d| test(d)).count();
    println!("{}", inventory.summary());
    assert!(count(&|d| d.name.is_some()) * 10 > devices.len() * 9);
    assert!(count(&|d| d.driver.version.is_some()) > 0);
    assert!(count(&|d| d.category() == Category::Processor) > 0);
    // Todo dispositivo presente chega à raiz pelos pais.
    for device in devices.iter().filter(|d| d.present) {
        let mut steps = 0;
        let mut current = device;
        while let Some(parent) = inventory.parent(current) {
            current = parent;
            steps += 1;
            assert!(steps < 100, "a árvore tem um ciclo");
        }
        assert!(current.parent.is_none(), "{:?}", device.class);
    }
}

#[test]
fn the_system_disk_is_protected() {
    let Some(inventory) = inventory() else {
        return;
    };
    let disks = inventory.devices().iter();
    let disks: Vec<_> = disks
        .filter(|d| d.present && d.category() == Category::Disk)
        .collect();
    for disk in disks {
        let mut next = Some(disk);
        while let Some(device) = next {
            assert!(inventory.check(device, Operation::Disable).is_err());
            next = inventory.parent(device);
        }
    }
}

/// Altera o computador por alguns segundos, por isso só roda no Actions:
/// `cargo test --test devices -- --ignored`, como administrador.
#[test]
#[ignore = "desativa um dispositivo de verdade"]
fn a_device_is_disabled_and_enabled_again() {
    assert!(platform::is_elevated());
    let Some(before) = inventory() else {
        return;
    };
    // A rede fica de fora: o próprio Actions depende dela.
    let mut candidates = before.devices().iter().filter(|device| {
        device.category() != Category::Network
            && device.state() == State::Working
            && before.check(device, Operation::Disable).is_ok()
    });
    let device = candidates.next().expect("nenhum dispositivo desativável");
    println!("{:?} em {}", device.class, device.bus());
    for (operation, expected) in [
        (Operation::DisableUntilRestart, State::Disabled),
        (Operation::Enable, State::Working),
        (Operation::Disable, State::Disabled),
        (Operation::Enable, State::Working),
    ] {
        let result = device_control::apply(&device.id, operation);
        assert_eq!(result, Ok(Applied::Done), "{operation:?}");
        std::thread::sleep(Duration::from_secs(1));
        let state = inventory().and_then(|i| i.get(&device.id).map(Device::state));
        assert_eq!(state, Some(expected), "{operation:?}");
    }
}

#[test]
fn only_the_exact_process_is_terminated() {
    let processes = platform::running_processes();
    assert_eq!(processes.is_ok(), cfg!(windows));
    let Ok(processes) = processes else {
        return;
    };
    assert!(processes.iter().any(|p| p.id == std::process::id()));
    // `ping` espera sem usar a entrada do teste.
    let mut child = Command::new("ping")
        .args(["-n", "60", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let processes = platform::running_processes().unwrap();
    let process = processes.iter().find(|p| p.id == child.id()).unwrap();
    // O mesmo número em outro momento é outro processo.
    let mut other = process.clone();
    other.created += 1;
    assert!(!platform::is_running(&other));
    platform::terminate(&other).unwrap();
    assert!(platform::is_running(process));

    platform::terminate(process).unwrap();
    child.wait().unwrap();
    assert!(!platform::is_running(process));
}
