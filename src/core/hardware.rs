//! Tipos devolvidos pela plataforma e tabelas de nomes de hardware.
//!
//! Cada campo que pode falhar sozinho é um [`Field`], para que a ausência de
//! um dado não esconda os outros.

use super::error::CollectorError;

pub type Field<T> = Result<T, CollectorError>;

/// Campo que a fonte respondeu, mas deixou em branco.
pub fn provided<T>(value: Option<T>) -> Field<T> {
    value.ok_or(CollectorError::NotReported)
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CpuTopology {
    /// Núcleos de desempenho e de eficiência; `None` se são todos iguais.
    pub hybrid: Option<(usize, usize)>,
    /// Totais somados de todos os núcleos, em bytes.
    pub l1_data: u64,
    pub l1_instruction: u64,
    pub l2: u64,
    pub l3: u64,
}

#[derive(Debug, Clone)]
pub struct GpuInfo {
    pub name: Field<String>,
    pub vendor_id: u16,
    pub device_id: u16,
    /// Fabricante da placa e modelo dela, nesta ordem.
    pub subsystem: Option<(u16, u16)>,
    pub revision: Option<u8>,
    pub driver_version: Field<String>,
    pub driver_date: Field<String>,
    pub location: Field<String>,
    pub link_current: Field<PcieLink>,
    pub link_max: Field<PcieLink>,
    pub dedicated_bytes: Field<u64>,
    pub shared_bytes: Field<u64>,
    /// Dados que só o driver do fabricante informa.
    pub vendor: Field<GpuVendorInfo>,
}

#[derive(Debug, Clone)]
pub struct GpuVendorInfo {
    pub architecture: Field<String>,
    pub vbios: Field<String>,
    pub cores: Field<u32>,
    pub memory_bus_bits: Field<u32>,
    pub max_core_mhz: Field<u32>,
    pub max_memory_mhz: Field<u32>,
    pub resizable_bar: Field<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcieLink {
    pub generation: u32,
    pub lanes: u32,
}

impl std::fmt::Display for PcieLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PCIe {}.0 x{}", self.generation, self.lanes)
    }
}

#[derive(Debug, Clone)]
pub struct DriveInfo {
    /// Número do disco no sistema.
    pub index: u32,
    pub model: Field<String>,
    pub vendor: Field<String>,
    pub firmware: Field<String>,
    pub serial: Field<String>,
    pub bus: &'static str,
    pub removable: bool,
    /// `true` para HDD.
    pub rotational: Field<bool>,
    pub bytes: Field<u64>,
    pub health: Field<super::drive_health::Health>,
    /// Temperaturas de atenção e crítica definidas pelo fabricante.
    pub temperature_limits: Field<(Option<f64>, Option<f64>)>,
    pub volumes: Vec<VolumeInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeInfo {
    pub letter: char,
    pub label: String,
    pub file_system: String,
    pub total: u64,
    pub free: u64,
}

/// Códigos do SMBIOS, tipo 17, deslocamento 0x12.
pub fn memory_generation(code: u8) -> Option<&'static str> {
    Some(match code {
        0x12 => "DDR",
        0x13 => "DDR2",
        0x18 => "DDR3",
        0x1A => "DDR4",
        0x1B => "LPDDR",
        0x1C => "LPDDR2",
        0x1D => "LPDDR3",
        0x1E => "LPDDR4",
        0x20 => "HBM",
        0x21 => "HBM2",
        0x22 => "DDR5",
        0x23 => "LPDDR5",
        _ => return None,
    })
}

/// Códigos do SMBIOS, tipo 17, deslocamento 0x0E.
pub fn memory_form_factor(code: u8) -> Option<&'static str> {
    Some(match code {
        0x09 => "DIMM",
        0x0B => "Soldada (row of chips)",
        0x0D => "SODIMM",
        0x0F => "FB-DIMM",
        0x10 => "Die",
        _ => return None,
    })
}

/// Códigos do SMBIOS, tipo 4, deslocamento 0x19. Só os mais comuns; nos
/// demais, vale o texto que a placa-mãe informa.
pub fn cpu_socket(code: u8) -> Option<&'static str> {
    Some(match code {
        0x1D => "LGA1156",
        0x24 => "LGA1155",
        0x26 => "LGA2011",
        0x2B => "LGA2011-3",
        0x2D => "LGA1150",
        0x31 => "AM4",
        0x32 => "LGA1151",
        0x39 => "LGA2066",
        0x3E => "LGA1200",
        0x40 => "LGA1700",
        _ => return None,
    })
}

/// Nome interno do projeto, pela assinatura CPUID. Processadores fora da
/// tabela ficam sem codinome em vez de receber um palpite.
pub fn cpu_codename(vendor: &str, family: u8, model: u8) -> Option<&'static str> {
    Some(match (vendor, family, model) {
        ("GenuineIntel", 6, 0x4E | 0x5E) => "Skylake",
        ("GenuineIntel", 6, 0x8E | 0x9E) => "Kaby Lake / Coffee Lake",
        ("GenuineIntel", 6, 0xA5 | 0xA6) => "Comet Lake",
        ("GenuineIntel", 6, 0x7E) => "Ice Lake",
        ("GenuineIntel", 6, 0x8C | 0x8D) => "Tiger Lake",
        ("GenuineIntel", 6, 0xA7) => "Rocket Lake",
        ("GenuineIntel", 6, 0x97 | 0x9A) => "Alder Lake",
        ("GenuineIntel", 6, 0xB7 | 0xBA | 0xBF) => "Raptor Lake",
        ("GenuineIntel", 6, 0xAA) => "Meteor Lake",
        ("GenuineIntel", 6, 0xC6) => "Arrow Lake",
        ("AuthenticAMD", 0x17, 0x01) => "Summit Ridge",
        ("AuthenticAMD", 0x17, 0x08) => "Pinnacle Ridge",
        ("AuthenticAMD", 0x17, 0x71) => "Matisse",
        ("AuthenticAMD", 0x17, 0x60) => "Renoir",
        ("AuthenticAMD", 0x19, 0x21) => "Vermeer",
        ("AuthenticAMD", 0x19, 0x50) => "Cezanne",
        ("AuthenticAMD", 0x19, 0x61) => "Raphael",
        ("AuthenticAMD", 0x19, 0x74 | 0x75) => "Phoenix",
        ("AuthenticAMD", 0x1A, 0x44) => "Granite Ridge",
        _ => return None,
    })
}

/// Nome comercial do chipset Intel, pelo identificador PCI da ponte LPC. A AMD
/// usa o mesmo identificador em todos, então não há como distingui-los assim.
pub fn chipset_name(vendor: u16, device: u16) -> Option<&'static str> {
    const INTEL: u16 = 0x8086;
    Some(match (vendor, device) {
        (INTEL, 0x0685) => "Intel Z490",
        (INTEL, 0x4385) => "Intel Z590",
        (INTEL, 0x4386) => "Intel H570",
        (INTEL, 0x4387) => "Intel B560",
        (INTEL, 0x4388) => "Intel H510",
        (INTEL, 0x7A84) => "Intel Z690",
        (INTEL, 0x7A85) => "Intel H670",
        (INTEL, 0x7A86) => "Intel B660",
        (INTEL, 0x7A87) => "Intel H610",
        (INTEL, 0x7A04) => "Intel Z790",
        (INTEL, 0x7A05) => "Intel H770",
        (INTEL, 0x7A06) => "Intel B760",
        _ => return None,
    })
}

/// Fabricantes de chips e de placas de vídeo, pelo identificador PCI.
pub fn pci_vendor(id: u16) -> Option<&'static str> {
    Some(match id {
        0x1002 | 0x1022 => "AMD",
        0x1043 => "ASUS",
        0x107D => "Leadtek",
        0x10B0 => "Gainward",
        0x10DE => "NVIDIA",
        0x1414 => "Microsoft",
        0x1458 => "Gigabyte",
        0x1462 => "MSI",
        0x148C => "PowerColor",
        0x1569 => "Palit",
        0x1682 => "XFX",
        0x1849 => "ASRock",
        0x196E => "PNY",
        0x19DA => "Zotac",
        0x1B4C => "KFA2 / Galax",
        0x1DA2 => "Sapphire",
        0x3842 => "EVGA",
        0x7377 => "Colorful",
        0x8086 => "Intel",
        _ => return None,
    })
}

/// Identificador `PCI\VEN_10DE&DEV_2206&SUBSYS_38911462&REV_A1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PciId {
    pub vendor: u16,
    pub device: u16,
    /// Fabricante e modelo da placa.
    pub subsystem: Option<(u16, u16)>,
    pub revision: Option<u8>,
}

impl PciId {
    pub fn parse(hardware_id: &str) -> Option<Self> {
        let upper = hardware_id.to_ascii_uppercase();
        let fields = upper.strip_prefix(r"PCI\")?.split(['&', '\\']);
        let find = |name: &str| fields.clone().find_map(|f| f.strip_prefix(name));
        let hex = |text: &str| u16::from_str_radix(text, 16).ok();
        let subsystem = find("SUBSYS_").and_then(|s| {
            let (model, vendor) = s.split_at_checked(4)?;
            Some((hex(vendor)?, hex(model)?))
        });
        Some(Self {
            vendor: hex(find("VEN_")?)?,
            device: hex(find("DEV_")?)?,
            subsystem,
            revision: find("REV_").and_then(|r| u8::from_str_radix(r, 16).ok()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pci_hardware_ids() {
        let id = PciId::parse(r"PCI\VEN_10DE&DEV_2206&SUBSYS_38911462&REV_A1\4&1F&0&0008");
        let expected = PciId {
            vendor: 0x10DE,
            device: 0x2206,
            subsystem: Some((0x1462, 0x3891)),
            revision: Some(0xA1),
        };
        assert_eq!(id, Some(expected));
        assert_eq!(
            PciId::parse(r"PCI\VEN_8086&DEV_7A06").unwrap().subsystem,
            None
        );
        assert_eq!(PciId::parse(r"ROOT\DISPLAY\0000"), None);
        assert_eq!(PciId::parse(r"PCI\VEN_XYZ&DEV_1"), None);
    }
}
