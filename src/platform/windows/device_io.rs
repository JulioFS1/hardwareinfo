//! Consultas a dispositivos por `DeviceIoControl`.

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        Storage::FileSystem::{
            CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
            FILE_SHARE_WRITE, OPEN_EXISTING,
        },
        System::IO::DeviceIoControl,
    },
    core::HSTRING,
};

use super::collector_error;
use crate::core::hardware::Field;

pub struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: o identificador é válido e só é fechado aqui.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

impl Handle {
    /// Abre um dispositivo. Com `access` zero só é possível pedir propriedades.
    pub fn open(path: &str, access: u32) -> Field<Self> {
        Self::open_with(path, access, FILE_FLAGS_AND_ATTRIBUTES(0))
    }

    pub fn open_with(path: &str, access: u32, flags: FILE_FLAGS_AND_ATTRIBUTES) -> Field<Self> {
        let path = HSTRING::from(path);
        // SAFETY: `path` vive durante a chamada.
        unsafe {
            CreateFileW(
                &path,
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                flags,
                None,
            )
        }
        .map(Self)
        .map_err(|e| collector_error(&e))
    }

    pub fn raw(&self) -> HANDLE {
        self.0
    }

    /// Envia `input` e devolve só os bytes preenchidos pelo driver.
    pub fn control(&self, code: u32, input: &[u8]) -> Field<Vec<u8>> {
        let mut buffer = vec![0u8; 1024];
        let mut returned = 0;
        // SAFETY: entrada e saída são válidas, com os tamanhos corretos.
        unsafe {
            DeviceIoControl(
                self.0,
                code,
                (!input.is_empty()).then_some(input.as_ptr().cast()),
                input.len() as u32,
                Some(buffer.as_mut_ptr().cast()),
                buffer.len() as u32,
                Some(&mut returned),
                None,
            )
        }
        .map_err(|e| collector_error(&e))?;
        buffer.truncate(returned as usize);
        Ok(buffer)
    }
}
