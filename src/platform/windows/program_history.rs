//! Registros de instalação e de execução de programas, só para leitura.

use std::collections::HashMap;

use windows::{
    Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    },
    core::GUID,
};
use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE};

use super::processes;
use crate::core::program_history::{
    History, Install, Timestamp, from_filetime, rot13, user_assist_time,
};

const UNINSTALL: [(&Key, &str); 3] = [
    (
        LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    ),
    (
        LOCAL_MACHINE,
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ),
    (
        CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
    ),
];

/// Programas abertos pelo Explorer e pelo menu Iniciar.
const USER_ASSIST: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist\{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}\Count";

/// Execuções dos últimos dias, abertas de qualquer forma. O Windows pode exigir
/// administrador para ler.
const ACTIVITY: &str = r"SYSTEM\CurrentControlSet\Services\bam\State\UserSettings";

/// Uma fonte ausente ou negada só deixa de contribuir.
pub fn program_history() -> History {
    let mut runs = user_assist().unwrap_or_else(|error| {
        tracing::info!(%error, "sem o registro de execuções do Explorer");
        Vec::new()
    });
    match activity() {
        Ok(found) => runs.extend(found),
        Err(error) => tracing::info!(%error, "sem o registro de atividade em segundo plano"),
    }
    History {
        installs: installs(),
        runs,
    }
}

fn installs() -> Vec<Install> {
    let mut found = Vec::new();
    for (root, path) in UNINSTALL {
        let Ok(list) = root.open(path) else {
            continue;
        };
        let Ok(names) = list.keys() else {
            continue;
        };
        found.extend(names.filter_map(|name| {
            let program = list.open(&name).ok()?;
            let text = |name| program.get_string(name).ok();
            let folder = text("InstallLocation")?;
            Install::parse(&text("DisplayName")?, &folder, &text("InstallDate")?)
        }));
    }
    found
}

fn user_assist() -> windows_registry::Result<Vec<(String, Timestamp)>> {
    let mut folders = HashMap::new();
    let records = CURRENT_USER.open(USER_ASSIST)?;
    let found = records.values()?.filter_map(|(name, data)| {
        let path = expand(&rot13(&name), &mut folders)?;
        Some((path, user_assist_time(&data)?))
    });
    Ok(found.collect())
}

/// Troca o identificador de uma pasta conhecida, no início, pelo caminho dela.
fn expand(name: &str, folders: &mut HashMap<String, Option<String>>) -> Option<String> {
    let Some((id, rest)) = name.strip_prefix('{').and_then(|n| n.split_once('}')) else {
        return Some(name.to_owned());
    };
    let folder = folders
        .entry(id.to_owned())
        .or_insert_with(|| known_folder(id));
    Some(format!("{}{rest}", folder.as_ref()?))
}

fn known_folder(id: &str) -> Option<String> {
    let id = GUID::try_from(id).ok()?;
    // SAFETY: o texto devolvido é copiado antes de ser liberado, uma vez.
    unsafe {
        let path = SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.as_ptr().cast()));
        text
    }
}

fn activity() -> windows_registry::Result<Vec<(String, Timestamp)>> {
    let drives = processes::drives();
    let users = LOCAL_MACHINE.open(ACTIVITY)?;
    let mut found = Vec::new();
    for user in users.keys()? {
        let Ok(records) = users.open(&user) else {
            continue;
        };
        found.extend(records.values()?.filter_map(|(name, data)| {
            let path = processes::drive_path(&drives, &name)?;
            let ticks = data.get(..8)?.try_into().ok()?;
            Some((path, from_filetime(i64::from_le_bytes(ticks))?))
        }));
    }
    Ok(found)
}
