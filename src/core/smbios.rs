//! Percorre as estruturas de uma tabela SMBIOS.
//!
//! A tabela vem do firmware e pode estar malformada; todo acesso é verificado.

use super::hardware;

/// Tipos de estrutura usados pelo aplicativo.
pub mod kind {
    pub const BIOS: u8 = 0;
    pub const SYSTEM: u8 = 1;
    pub const BOARD: u8 = 2;
    pub const PROCESSOR: u8 = 4;
    pub const SLOT: u8 = 9;
    pub const MEMORY_ARRAY: u8 = 16;
    /// Um slot de memória, ocupado ou não.
    pub const MEMORY_DEVICE: u8 = 17;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Structure<'a> {
    pub kind: u8,
    /// Área formatada, incluindo o cabeçalho de quatro bytes.
    pub data: &'a [u8],
    strings: &'a [u8],
}

impl Structure<'_> {
    pub fn byte(&self, offset: usize) -> Option<u8> {
        self.data.get(offset).copied()
    }

    pub fn word(&self, offset: usize) -> Option<u16> {
        let bytes = self.data.get(offset..offset + 2)?;
        Some(u16::from_le_bytes(bytes.try_into().ok()?))
    }

    pub fn dword(&self, offset: usize) -> Option<u32> {
        let bytes = self.data.get(offset..offset + 4)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    }

    /// Texto cujo número (a partir de 1) está em `offset`. Marcadores que os
    /// fabricantes deixam sem preencher contam como ausentes.
    pub fn text(&self, offset: usize) -> Option<String> {
        let index = usize::from(self.byte(offset)?).checked_sub(1)?;
        let bytes = self.strings.split(|b| *b == 0).nth(index)?;
        let text = String::from_utf8_lossy(bytes).trim().to_owned();
        (!is_placeholder(&text)).then_some(text)
    }
}

fn is_placeholder(text: &str) -> bool {
    const PLACEHOLDERS: [&str; 12] = [
        "",
        "to be filled by o.e.m.",
        "default string",
        "system manufacturer",
        "system product name",
        "system version",
        "not specified",
        "not provided",
        "unknown",
        "none",
        "n/a",
        "x.x",
    ];
    PLACEHOLDERS.contains(&text.to_lowercase().as_str())
}

/// Um slot de memória e, se ocupado, o módulo instalado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemorySlot {
    pub locator: Option<String>,
    pub bank: Option<String>,
    pub module: Option<MemoryModule>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryModule {
    pub bytes: u64,
    pub generation: Option<&'static str>,
    pub form_factor: Option<&'static str>,
    pub manufacturer: Option<String>,
    pub part_number: Option<String>,
    pub serial: Option<String>,
    /// Velocidade nominal, em MT/s.
    pub rated_speed: Option<u32>,
    /// Velocidade em uso, em MT/s.
    pub configured_speed: Option<u32>,
    pub configured_millivolts: Option<u16>,
    pub ranks: Option<u8>,
    pub registered: Option<bool>,
}

impl MemorySlot {
    fn decode(s: &Structure<'_>) -> Self {
        Self {
            locator: s.text(0x10),
            bank: s.text(0x11),
            module: memory_size(s).map(|bytes| MemoryModule {
                bytes,
                generation: s.byte(0x12).and_then(hardware::memory_generation),
                form_factor: s.byte(0x0E).and_then(hardware::memory_form_factor),
                manufacturer: s.text(0x17),
                part_number: s.text(0x1A),
                serial: s.text(0x18),
                rated_speed: speed(s, 0x15, 0x54),
                configured_speed: speed(s, 0x20, 0x58),
                configured_millivolts: s.word(0x26).filter(|mv| *mv != 0),
                ranks: s.byte(0x1B).map(|a| a & 0x0F).filter(|r| *r != 0),
                registered: s.word(0x13).and_then(registered),
            }),
        }
    }
}

/// Capacidade em bytes, ou `None` para slot vazio ou tamanho desconhecido.
fn memory_size(s: &Structure<'_>) -> Option<u64> {
    const KIB: u64 = 1024;
    match s.word(0x0C)? {
        0 | 0xFFFF => None,
        // Valor grande demais para o campo: usa o tamanho estendido, em MiB.
        0x7FFF => Some(u64::from(s.dword(0x1C)? & 0x7FFF_FFFF) * KIB * KIB),
        size if size & 0x8000 != 0 => Some(u64::from(size & 0x7FFF) * KIB),
        size => Some(u64::from(size) * KIB * KIB),
    }
}

fn speed(s: &Structure<'_>, offset: usize, extended: usize) -> Option<u32> {
    match s.word(offset)? {
        0 => None,
        0xFFFF => s.dword(extended).filter(|v| *v != 0),
        value => Some(value.into()),
    }
}

fn registered(detail: u16) -> Option<bool> {
    match (detail & (1 << 13) != 0, detail & (1 << 14) != 0) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    }
}

/// Um slot de expansão da placa-mãe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpansionSlot {
    pub name: String,
    pub in_use: Option<bool>,
}

/// Dados brutos devolvidos por `GetSystemFirmwareTable('RSMB')`.
#[derive(Debug, Clone, Copy)]
pub struct RawSmbios<'a> {
    pub major: u8,
    pub minor: u8,
    pub table: &'a [u8],
}

impl<'a> RawSmbios<'a> {
    /// Layout: método (1), versão maior (1), menor (1), revisão DMI (1),
    /// tamanho (4, little endian) e, em seguida, a tabela.
    pub fn parse(raw: &'a [u8]) -> Option<Self> {
        let header = raw.get(..8)?;
        let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        let table = raw.get(8..8usize.checked_add(length)?)?;
        Some(Self {
            major: header[1],
            minor: header[2],
            table,
        })
    }

    pub fn structures(&self) -> Structures<'a> {
        Structures { rest: self.table }
    }

    pub fn first(&self, kind: u8) -> Option<Structure<'a>> {
        self.structures().find(|s| s.kind == kind)
    }

    fn all(&self, kind: u8) -> impl Iterator<Item = Structure<'a>> {
        self.structures().filter(move |s| s.kind == kind)
    }

    pub fn memory_slots(&self) -> Vec<MemorySlot> {
        self.all(kind::MEMORY_DEVICE)
            .map(|s| MemorySlot::decode(&s))
            .collect()
    }

    /// Se a memória do sistema usa correção de erros.
    pub fn memory_ecc(&self) -> Option<bool> {
        const SYSTEM_MEMORY: u8 = 3;
        let mut arrays = self.all(kind::MEMORY_ARRAY);
        let array = arrays.find(|s| s.byte(0x05) == Some(SYSTEM_MEMORY))?;
        match array.byte(0x06)? {
            3 => Some(false),
            5 | 6 => Some(true),
            _ => None,
        }
    }

    pub fn expansion_slots(&self) -> Vec<ExpansionSlot> {
        self.all(kind::SLOT)
            .filter_map(|s| {
                Some(ExpansionSlot {
                    name: s.text(0x04)?,
                    in_use: match s.byte(0x07)? {
                        3 => Some(false),
                        4 => Some(true),
                        _ => None,
                    },
                })
            })
            .collect()
    }
}

pub struct Structures<'a> {
    rest: &'a [u8],
}

impl<'a> Iterator for Structures<'a> {
    type Item = Structure<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        const END_OF_TABLE: u8 = 127;
        let kind = *self.rest.first()?;
        let length = usize::from(*self.rest.get(1)?);
        if length < 4 || kind == END_OF_TABLE {
            self.rest = &[];
            return None;
        }
        let data = self.rest.get(..length)?;
        // Depois da área formatada vêm as strings, encerradas por dois zeros.
        let tail = &self.rest[length..];
        let end = tail.windows(2).position(|pair| pair == [0, 0]);
        let strings = &tail[..end.unwrap_or(tail.len())];
        self.rest = end.map_or(&[], |end| &tail[end + 2..]);
        Some(Structure {
            kind,
            data,
            strings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(table: &[u8]) -> Vec<u8> {
        let mut raw = vec![0, 3, 4, 0];
        raw.extend((table.len() as u32).to_le_bytes());
        raw.extend(table);
        raw
    }

    /// Estrutura do tipo 17 com 0x5C bytes, como na versão 3.3 em diante.
    fn memory_device(edit: impl FnOnce(&mut [u8])) -> Vec<u8> {
        let mut s = vec![0; 0x5C];
        s[0] = kind::MEMORY_DEVICE;
        s[1] = 0x5C;
        s[0x10] = 1;
        edit(&mut s);
        s.extend(b"DIMM_A2\0Kingston\0KF556C36-16\0Default string\0\0");
        s
    }

    fn put(s: &mut [u8], offset: usize, value: u16) {
        s[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn slots(devices: &[Vec<u8>]) -> Vec<MemorySlot> {
        let bytes = raw(&devices.concat());
        RawSmbios::parse(&bytes).unwrap().memory_slots()
    }

    #[test]
    fn decodes_a_ddr5_module_and_an_empty_slot() {
        let module = memory_device(|s| {
            put(s, 0x0C, 16384);
            s[0x0E] = 0x09;
            s[0x12] = 0x22;
            put(s, 0x13, 1 << 14);
            put(s, 0x15, 5600);
            s[0x17] = 2;
            s[0x18] = 4;
            s[0x1A] = 3;
            s[0x1B] = 1;
            put(s, 0x20, 4800);
            put(s, 0x26, 1100);
        });
        let found = slots(&[module, memory_device(|_| {})]);
        assert_eq!(found[0].locator.as_deref(), Some("DIMM_A2"));
        assert_eq!(
            found[0].module,
            Some(MemoryModule {
                bytes: 16 << 30,
                generation: Some("DDR5"),
                form_factor: Some("DIMM"),
                manufacturer: Some("Kingston".into()),
                part_number: Some("KF556C36-16".into()),
                serial: None, // "Default string" não é um número de série
                rated_speed: Some(5600),
                configured_speed: Some(4800),
                configured_millivolts: Some(1100),
                ranks: Some(1),
                registered: Some(false),
            })
        );
        assert_eq!(found[1].module, None);
    }

    #[test]
    fn large_modules_use_the_extended_fields() {
        let module = memory_device(|s| {
            put(s, 0x0C, 0x7FFF);
            s[0x1C..0x20].copy_from_slice(&65536u32.to_le_bytes());
            put(s, 0x15, 0xFFFF);
            s[0x54..0x58].copy_from_slice(&70000u32.to_le_bytes());
        });
        let module = slots(&[module])[0].module.clone().unwrap();
        assert_eq!(module.bytes, 64 << 30);
        assert_eq!(module.rated_speed, Some(70000));
        assert_eq!(module.configured_speed, None);
    }

    #[test]
    fn old_short_structures_simply_lack_the_newer_fields() {
        let mut device = vec![kind::MEMORY_DEVICE, 0x15, 0, 0];
        device.resize(0x15, 0);
        put(&mut device, 0x0C, 2048);
        device.extend([0, 0]);
        let module = slots(&[device])[0].module.clone().unwrap();
        assert_eq!(module.bytes, 2 << 30);
        assert_eq!(module.configured_speed, None);
    }

    #[test]
    fn walks_every_structure_until_the_end_marker() {
        let mut table = vec![0, 5, 0, 0, 9, 0, 0];
        table.extend(memory_device(|_| {}));
        table.extend([127, 4, 0, 0, 0, 0]);
        table.extend(memory_device(|_| {}));
        let bytes = raw(&table);
        let smbios = RawSmbios::parse(&bytes).unwrap();
        assert_eq!((smbios.major, smbios.minor), (3, 4));
        assert_eq!(smbios.structures().count(), 2);
    }

    #[test]
    fn malformed_tables_do_not_panic_or_loop() {
        assert!(RawSmbios::parse(&[0, 3]).is_none());
        // Tamanho declarado maior que os dados.
        assert!(RawSmbios::parse(&[0, 3, 0, 0, 255, 0, 0, 0, 1]).is_none());
        for table in [
            &[17, 0, 0, 0][..],      // comprimento inválido
            &[17, 200, 0, 0, 1][..], // estrutura truncada
            &[1, 4, 0, 0, b'x'][..], // strings sem terminador
            &[1][..],
        ] {
            let bytes = raw(table);
            assert!(RawSmbios::parse(&bytes).unwrap().structures().count() <= 1);
            RawSmbios::parse(&bytes).unwrap().memory_slots();
        }
    }
}
