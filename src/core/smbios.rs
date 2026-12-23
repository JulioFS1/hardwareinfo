//! Percorre as estruturas de uma tabela SMBIOS.
//!
//! A tabela vem do firmware e pode estar malformada; todo acesso é verificado.

/// Tipo SMBIOS 17: um slot de memória, ocupado ou não.
pub const MEMORY_DEVICE: u8 = 17;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Structure<'a> {
    pub kind: u8,
    /// Área formatada, incluindo o cabeçalho de quatro bytes.
    pub data: &'a [u8],
}

impl Structure<'_> {
    pub fn word(&self, offset: usize) -> Option<u16> {
        let bytes = self.data.get(offset..offset + 2)?;
        Some(u16::from_le_bytes([bytes[0], bytes[1]]))
    }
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

    /// Slots de memória ocupados e totais, segundo o firmware.
    pub fn memory_slots(&self) -> (usize, usize) {
        let slots = self.structures().filter(|s| s.kind == MEMORY_DEVICE);
        slots.fold((0, 0), |(used, total), slot| {
            // Deslocamento 0x0C: tamanho do módulo; zero indica slot vazio.
            let occupied = slot.word(0x0C).is_some_and(|size| size != 0);
            (used + usize::from(occupied), total + 1)
        })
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
        let strings = &self.rest[length..];
        let end = strings.windows(2).position(|pair| pair == [0, 0]);
        self.rest = end.map_or(&[], |end| &strings[end + 2..]);
        Some(Structure { kind, data })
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

    fn memory_device(size: u16) -> Vec<u8> {
        let mut s = vec![MEMORY_DEVICE, 0x15, 0, 0];
        s.resize(0x15, 0);
        s[0x0C..0x0E].copy_from_slice(&size.to_le_bytes());
        s.extend(b"DIMM_A1\0\0");
        s
    }

    #[test]
    fn counts_occupied_and_empty_slots() {
        let mut table = vec![0, 5, 0, 0, 9, 0, 0];
        table.extend(memory_device(16384));
        table.extend(memory_device(0));
        table.extend([127, 4, 0, 0, 0, 0]);
        let bytes = raw(&table);
        let smbios = RawSmbios::parse(&bytes).unwrap();
        assert_eq!((smbios.major, smbios.minor), (3, 4));
        assert_eq!(smbios.structures().count(), 3);
        assert_eq!(smbios.memory_slots(), (1, 2));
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
        }
    }
}
