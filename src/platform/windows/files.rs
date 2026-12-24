//! Listagem de pastas e escolha de uma pasta pelo usuário.

use std::{
    ffi::OsString,
    mem::offset_of,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};

use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, ERROR_NO_MORE_FILES},
        Storage::FileSystem::{
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_BOTH_DIR_INFO, FILE_LIST_DIRECTORY,
            FileIdBothDirectoryInfo, GetFileInformationByHandleEx,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
        UI::{
            Shell::{
                FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
                SIGDN_FILESYSPATH,
            },
            WindowsAndMessaging::GetForegroundWindow,
        },
    },
    core::{HRESULT, w},
};

use super::{collector_error, device_io::Handle, read};
use crate::core::{
    disk_usage::{Entry, EntryKind},
    hardware::Field,
};

/// Marca, no tipo de um ponto de nova análise, os que apontam para outro nome
/// (junções e links simbólicos). Os demais, como os do OneDrive, têm conteúdo.
const NAME_SURROGATE: u32 = 0x2000_0000;

/// Lista a pasta com tamanho ocupado e identificador de cada arquivo, que o
/// Windows devolve junto com os nomes. Abrir cada arquivo seria muito mais lento.
pub fn list_dir(path: &Path) -> Field<Vec<Entry>> {
    let folder = Handle::open_with(
        &extended(path),
        FILE_LIST_DIRECTORY.0,
        FILE_FLAG_BACKUP_SEMANTICS,
    )?;
    // Alinhado para o cabeçalho de 8 bytes de cada item.
    let mut buffer = vec![0u64; 8 * 1024];
    let mut entries = Vec::new();
    loop {
        // SAFETY: a pasta está aberta e o tamanho informado é o do buffer.
        let result = unsafe {
            GetFileInformationByHandleEx(
                folder.raw(),
                FileIdBothDirectoryInfo,
                buffer.as_mut_ptr().cast(),
                size_of_val(buffer.as_slice()) as u32,
            )
        };
        match result {
            Ok(()) => {}
            Err(e) if e.code() == HRESULT::from_win32(ERROR_NO_MORE_FILES.0) => break,
            Err(e) => return Err(collector_error(&e)),
        }
        // SAFETY: qualquer padrão de bits é válido para `u8`.
        let bytes = unsafe {
            std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), size_of_val(buffer.as_slice()))
        };
        parse(bytes, &mut entries);
    }
    Ok(entries)
}

/// Percorre os itens encadeados do buffer.
fn parse(bytes: &[u8], entries: &mut Vec<Entry>) {
    let mut offset = 0;
    while let Some(item) = bytes.get(offset..) {
        // SAFETY: a estrutura só tem números, e `read` confere o tamanho. O
        // buffer termina com folga maior que o nome mínimo da estrutura.
        let Some(info) = (unsafe { read::<FILE_ID_BOTH_DIR_INFO>(item) }) else {
            return;
        };
        let start = offset_of!(FILE_ID_BOTH_DIR_INFO, FileName);
        let Some(name) = item.get(start..start + info.FileNameLength as usize) else {
            return;
        };
        let (units, _) = name.as_chunks::<2>();
        let units: Vec<u16> = units.iter().map(|c| u16::from_le_bytes(*c)).collect();
        let name = OsString::from_wide(&units);
        if name != "." && name != ".." {
            entries.push(entry(name, &info));
        }
        if info.NextEntryOffset == 0 {
            return;
        }
        offset += info.NextEntryOffset as usize;
    }
}

fn entry(name: OsString, info: &FILE_ID_BOTH_DIR_INFO) -> Entry {
    let has = |flag: u32| info.FileAttributes & flag != 0;
    // Em um ponto de nova análise, este campo traz o tipo dele.
    let is_link = has(FILE_ATTRIBUTE_REPARSE_POINT.0) && info.EaSize & NAME_SURROGATE != 0;
    let kind = if is_link || has(FILE_ATTRIBUTE_RECALL_ON_OPEN.0) {
        EntryKind::Skipped
    } else if has(FILE_ATTRIBUTE_DIRECTORY.0) {
        EntryKind::Folder
    } else {
        EntryKind::File
    };
    Entry {
        name,
        kind,
        allocated: info.AllocationSize.max(0).cast_unsigned(),
        // Sistemas de arquivos sem identificador devolvem 0 ou -1.
        id: (!matches!(info.FileId, 0 | -1)).then_some(info.FileId.cast_unsigned()),
    }
}

/// Forma que aceita caminhos com mais de 260 caracteres.
fn extended(path: &Path) -> String {
    let path = path.to_string_lossy();
    if path.starts_with(r"\\?\") {
        path.into_owned()
    } else if let Some(share) = path.strip_prefix(r"\\") {
        format!(r"\\?\UNC\{share}")
    } else {
        format!(r"\\?\{path}")
    }
}

/// Encerra o COM da thread quando a janela fecha.
struct Com;

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: só existe depois de `CoInitializeEx` ter dado certo.
        unsafe { CoUninitialize() };
    }
}

pub fn pick_folder() -> Field<Option<PathBuf>> {
    show_dialog().map_err(|e| collector_error(&e))
}

fn show_dialog() -> windows::core::Result<Option<PathBuf>> {
    // SAFETY: a janela é criada, usada e liberada nesta mesma thread, com o COM
    // inicializado; o texto devolvido é copiado antes de ser liberado.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _com = Com;
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let options = dialog.GetOptions()?;
        dialog.SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
        dialog.SetTitle(w!("Escolha a pasta a analisar"))?;
        match dialog.Show(Some(GetForegroundWindow())) {
            Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(None),
            result => result?,
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = OsString::from_wide(name.as_wide());
        CoTaskMemFree(Some(name.as_ptr().cast()));
        Ok(Some(path.into()))
    }
}
