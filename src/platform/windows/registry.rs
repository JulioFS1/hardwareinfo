//! Leitura pontual do Registro, só em `HKEY_LOCAL_MACHINE`.

use windows::{
    Win32::System::Registry::{HKEY_LOCAL_MACHINE, REG_VALUE_TYPE, RRF_RT_ANY, RegGetValueW},
    core::HSTRING,
};

use crate::core::hardware::{Field, provided};

fn read(key: &str, name: &str) -> Field<Vec<u8>> {
    let mut buffer = vec![0u8; 256];
    let mut size = buffer.len() as u32;
    let mut kind = REG_VALUE_TYPE::default();
    // SAFETY: `size` informa a capacidade do buffer; os textos vivem durante a
    // chamada.
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(key),
            &HSTRING::from(name),
            RRF_RT_ANY,
            Some(&mut kind),
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    result
        .ok()
        .map_err(|error| super::collector_error(&error))?;
    buffer.truncate(size as usize);
    Ok(buffer)
}

/// Texto gravado pelo Windows em UTF-16, com um zero no fim.
pub fn text(key: &str, name: &str) -> Field<String> {
    let bytes = read(key, name)?;
    let units = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b));
    let units: Vec<u16> = units.take_while(|unit| *unit != 0).collect();
    let text = String::from_utf16_lossy(&units);
    provided((!text.is_empty()).then_some(text))
}

pub fn dword(key: &str, name: &str) -> Field<Option<u32>> {
    let bytes = read(key, name)?;
    let bytes = bytes.get(..4).and_then(|b| b.try_into().ok());
    Ok(bytes.map(u32::from_le_bytes))
}

pub fn binary(key: &str, name: &str) -> Field<Vec<u8>> {
    read(key, name)
}
