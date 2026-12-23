//! Tabelas de firmware: SMBIOS e ACPI.

use windows::Win32::System::SystemInformation::{
    ACPI, EnumSystemFirmwareTables, GetSystemFirmwareTable, RSMB,
};

use crate::core::{compat::ProbeResult, smbios::RawSmbios};

fn raw_smbios() -> Option<Vec<u8>> {
    // SAFETY: a primeira chamada só pede o tamanho; a segunda escreve no
    // máximo `buffer.len()` bytes.
    unsafe {
        let size = GetSystemFirmwareTable(RSMB, 0, None) as usize;
        if size == 0 {
            return None;
        }
        let mut buffer = vec![0u8; size];
        let written = GetSystemFirmwareTable(RSMB, 0, Some(&mut buffer)) as usize;
        (written != 0 && written <= size).then(|| {
            buffer.truncate(written);
            buffer
        })
    }
}

pub fn smbios() -> ProbeResult {
    let Some(raw) = raw_smbios() else {
        return ProbeResult::unsupported("o firmware não forneceu a tabela SMBIOS");
    };
    let Some(smbios) = RawSmbios::parse(&raw) else {
        return ProbeResult::error("tabela SMBIOS malformada");
    };
    let count = smbios.structures().count();
    let (used, total) = smbios.memory_slots();
    let summary = format!(
        "versão {}.{}, {count} estruturas",
        smbios.major, smbios.minor
    );
    if total == 0 {
        ProbeResult::partial(format!("{summary}, sem dados dos slots de memória"))
    } else {
        ProbeResult::ok(format!(
            "{summary}, {used} de {total} slots de memória ocupados"
        ))
    }
}

pub fn acpi() -> ProbeResult {
    // SAFETY: mesmo protocolo de duas chamadas usado no SMBIOS.
    let tables = unsafe {
        let size = EnumSystemFirmwareTables(ACPI, None) as usize;
        let mut buffer = vec![0u8; size];
        let written = if size == 0 {
            0
        } else {
            EnumSystemFirmwareTables(ACPI, Some(&mut buffer)) as usize
        };
        buffer.truncate(written);
        buffer.len() / 4
    };
    if tables == 0 {
        ProbeResult::unsupported("nenhuma tabela ACPI acessível")
    } else {
        ProbeResult::ok(format!("{tables} tabelas acessíveis"))
    }
}
