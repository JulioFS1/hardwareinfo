//! Firmware: tabelas SMBIOS e ACPI, modo de inicialização, TPM e chipset.

use windows::Win32::{
    Devices::{
        DeviceAndDriverInstallation::CM_GETIDLIST_FILTER_ENUMERATOR,
        Properties::{DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_HardwareIds},
    },
    System::{
        SystemInformation::{
            ACPI, EnumSystemFirmwareTables, FIRMWARE_TYPE, FirmwareTypeBios, FirmwareTypeUefi,
            GetFirmwareType, GetSystemFirmwareTable, RSMB,
        },
        TpmBaseServices::{TPM_DEVICE_INFO, Tbsi_GetDeviceInfo},
    },
};

use super::{collector_error, devnode, registry};
use crate::{
    core::{
        compat::ProbeResult,
        error::CollectorError,
        hardware::{Field, PciId, chipset_name, provided},
        smbios::RawSmbios,
    },
    platform::FirmwareState,
};

pub fn smbios() -> Field<Vec<u8>> {
    // SAFETY: a primeira chamada só pede o tamanho; a segunda escreve no
    // máximo `buffer.len()` bytes.
    let table = unsafe {
        let size = GetSystemFirmwareTable(RSMB, 0, None) as usize;
        let mut buffer = vec![0u8; size];
        let written = if size == 0 {
            0
        } else {
            GetSystemFirmwareTable(RSMB, 0, Some(&mut buffer)) as usize
        };
        (written != 0 && written <= size).then(|| {
            buffer.truncate(written);
            buffer
        })
    };
    table.ok_or_else(|| {
        CollectorError::Unsupported("o firmware não forneceu a tabela SMBIOS".into())
    })
}

pub fn smbios_probe() -> ProbeResult {
    let raw = match smbios() {
        Ok(raw) => raw,
        Err(error) => return ProbeResult::unsupported(error.to_string()),
    };
    let Some(smbios) = RawSmbios::parse(&raw) else {
        return ProbeResult::error("tabela SMBIOS malformada");
    };
    let count = smbios.structures().count();
    let slots = smbios.memory_slots();
    let used = slots.iter().filter(|s| s.module.is_some()).count();
    let summary = format!(
        "versão {}.{}, {count} estruturas",
        smbios.major, smbios.minor
    );
    if slots.is_empty() {
        ProbeResult::partial(format!("{summary}, sem dados dos slots de memória"))
    } else {
        let total = slots.len();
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
        written.min(size) / 4
    };
    if tables == 0 {
        ProbeResult::unsupported("nenhuma tabela ACPI acessível")
    } else {
        ProbeResult::ok(format!("{tables} tabelas acessíveis"))
    }
}

pub fn firmware_state() -> FirmwareState {
    FirmwareState {
        mode: boot_mode(),
        secure_boot: secure_boot(),
        tpm: tpm(),
        chipset: chipset(),
    }
}

fn boot_mode() -> Field<&'static str> {
    let mut kind = FIRMWARE_TYPE::default();
    // SAFETY: ponteiro de saída válido.
    unsafe { GetFirmwareType(&mut kind) }.map_err(|e| collector_error(&e))?;
    #[allow(non_upper_case_globals, reason = "constantes da API do Windows")]
    match kind {
        FirmwareTypeUefi => Ok("UEFI"),
        FirmwareTypeBios => Ok("Legacy (BIOS)"),
        _ => provided(None),
    }
}

/// A chave só existe em sistemas iniciados por UEFI.
fn secure_boot() -> Field<bool> {
    let key = r"SYSTEM\CurrentControlSet\Control\SecureBoot\State";
    provided(registry::dword(key, "UEFISecureBootEnabled")?).map(|v| v != 0)
}

fn tpm() -> Field<&'static str> {
    const SUCCESS: u32 = 0;
    const NOT_FOUND: u32 = 0x8028_400F;
    let mut info = TPM_DEVICE_INFO::default();
    // SAFETY: estrutura de saída válida, com o tamanho informado.
    let code =
        unsafe { Tbsi_GetDeviceInfo(size_of::<TPM_DEVICE_INFO>() as u32, (&raw mut info).cast()) };
    match (code, info.tpmVersion) {
        (SUCCESS, 1) => Ok("1.2"),
        (SUCCESS, 2) => Ok("2.0"),
        (SUCCESS, _) => provided(None),
        (NOT_FOUND, _) => Ok("Ausente ou desativado na BIOS"),
        _ => Err(CollectorError::Query(format!("código TBS 0x{code:08X}"))),
    }
}

/// O chipset é identificado pela ponte ISA/LPC do barramento PCI. Fora da
/// tabela, vale o nome que o driver instalado dá a ela.
fn chipset() -> Field<String> {
    /// Classe PCI 06h (ponte), subclasse 01h (ISA).
    const ISA_BRIDGE: &str = "CC_0601";
    let devices = devnode::present("PCI", CM_GETIDLIST_FILTER_ENUMERATOR)?;
    let bridge = devices.iter().find(|(_, node)| {
        let ids = node.texts(&DEVPKEY_Device_HardwareIds);
        ids.iter().any(|id| id.contains(ISA_BRIDGE))
    });
    provided(bridge.and_then(|(instance, node)| {
        let known = PciId::parse(instance).and_then(|id| chipset_name(id.vendor, id.device));
        known
            .map(str::to_owned)
            .or_else(|| node.text(&DEVPKEY_Device_DeviceDesc))
    }))
}
