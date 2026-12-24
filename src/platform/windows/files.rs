//! Listagem de pastas e escolha de pastas e arquivos pelo usuário.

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
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
            FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_BOTH_DIR_INFO, FILE_LIST_DIRECTORY,
            FileIdBothDirectoryInfo, GetCompressedFileSizeW, GetFileInformationByHandleEx,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
        UI::{
            Shell::{
                Common::COMDLG_FILTERSPEC, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog,
                FileSaveDialog, IFileDialog, SIGDN_FILESYSPATH,
            },
            WindowsAndMessaging::GetForegroundWindow,
        },
    },
    core::{HRESULT, HSTRING, PCWSTR, w},
};

use super::{collector_error, device_io::Handle, read};
use crate::core::{
    disk_usage::{Entry, EntryKind},
    hardware::Field,
    program_history::from_filetime,
};

/// Marca, no tipo de um ponto de nova análise, os que apontam para outro nome
/// (junções e links simbólicos). Os demais, como os do OneDrive, têm conteúdo.
const NAME_SURROGATE: u32 = 0x2000_0000;

/// Um arquivo menor que isto pode caber no próprio índice do volume, sem ocupar
/// espaço à parte.
const RESIDENT_LIMIT: i64 = 1024;

/// Lista a pasta com tamanho ocupado e identificador de cada arquivo, que o
/// Windows devolve junto com os nomes. Abrir cada arquivo seria muito mais lento.
pub fn list_dir(path: &Path) -> Field<Vec<Entry>> {
    let path = extended(path);
    let folder = Handle::open_with(&path, FILE_LIST_DIRECTORY.0, FILE_FLAG_BACKUP_SEMANTICS)?;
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
        parse(&path, bytes, &mut entries);
    }
    Ok(entries)
}

/// Percorre os itens encadeados do buffer.
fn parse(folder: &str, bytes: &[u8], entries: &mut Vec<Entry>) {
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
            entries.push(entry(folder, name, &info));
        }
        if info.NextEntryOffset == 0 {
            return;
        }
        offset += info.NextEntryOffset as usize;
    }
}

fn entry(folder: &str, name: OsString, info: &FILE_ID_BOTH_DIR_INFO) -> Entry {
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
    let in_cloud = has(FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0) || has(FILE_ATTRIBUTE_OFFLINE.0);
    let listed = info.AllocationSize.max(0).cast_unsigned();
    let is_hidden = listed == 0 && info.EndOfFile > RESIDENT_LIMIT && !in_cloud;
    let allocated = if kind == EntryKind::File && is_hidden {
        compressed_size(&Path::new(folder).join(&name)).unwrap_or(0)
    } else {
        listed
    };
    Entry {
        name,
        kind,
        allocated,
        // Sistemas de arquivos sem identificador devolvem 0 ou -1.
        id: (!matches!(info.FileId, 0 | -1)).then_some(info.FileId.cast_unsigned()),
        created: from_filetime(info.CreationTime),
        modified: from_filetime(info.LastWriteTime),
    }
}

/// Tamanho em disco de um arquivo que o Windows comprimiu (CompactOS). A listagem
/// da pasta mostra esses arquivos como se não ocupassem espaço.
fn compressed_size(path: &Path) -> Option<u64> {
    const INVALID_FILE_SIZE: u32 = u32::MAX;
    let path = HSTRING::from(path.as_os_str());
    let mut high = 0;
    // SAFETY: o caminho e a saída vivem durante a chamada.
    let low = unsafe { GetCompressedFileSizeW(&path, Some(&mut high)) };
    // Um arquivo desse tamanho exato é improvável; na dúvida, fica de fora.
    (low != INVALID_FILE_SIZE).then(|| u64::from(high) << 32 | u64::from(low))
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

/// Uso do COM na thread atual, encerrado quando sai de escopo.
pub struct Com(());

impl Com {
    pub fn start() -> windows::core::Result<Self> {
        // SAFETY: cada início bem-sucedido é desfeito uma vez, em `drop`.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
        Ok(Self(()))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: só existe depois de `CoInitializeEx` ter dado certo.
        unsafe { CoUninitialize() };
    }
}

/// Janela do sistema para escolher uma pasta ou um arquivo.
#[derive(Clone, Copy)]
enum Dialog<'a> {
    Folder,
    /// Extensão aceita.
    Open(&'a str),
    /// Nome sugerido e extensão.
    Save(&'a str, &'a str),
}

pub fn pick_folder() -> Field<Option<PathBuf>> {
    show_dialog(Dialog::Folder).map_err(|e| collector_error(&e))
}

pub fn open_file(extension: &str) -> Field<Option<PathBuf>> {
    show_dialog(Dialog::Open(extension)).map_err(|e| collector_error(&e))
}

pub fn save_file(name: &str, extension: &str) -> Field<Option<PathBuf>> {
    show_dialog(Dialog::Save(name, extension)).map_err(|e| collector_error(&e))
}

fn show_dialog(kind: Dialog<'_>) -> windows::core::Result<Option<PathBuf>> {
    let _com = Com::start()?;
    // SAFETY: a janela é criada, usada e liberada nesta mesma thread, com o COM
    // inicializado; os textos vivem até ela fechar, e o devolvido é copiado
    // antes de ser liberado.
    unsafe {
        let class = match kind {
            Dialog::Save(..) => &FileSaveDialog,
            _ => &FileOpenDialog,
        };
        let dialog: IFileDialog = CoCreateInstance(class, None, CLSCTX_INPROC_SERVER)?;
        let mut options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM;
        if let Dialog::Folder = kind {
            options |= FOS_PICKFOLDERS;
        }
        dialog.SetOptions(options)?;
        let (Dialog::Open(extension) | Dialog::Save(_, extension)) = kind else {
            dialog.SetTitle(w!("Escolha a pasta a analisar"))?;
            return result(&dialog);
        };
        let label = HSTRING::from(format!("Arquivo {}", extension.to_uppercase()));
        let pattern = HSTRING::from(format!("*.{extension}"));
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
            pszName: PCWSTR(label.as_ptr()),
            pszSpec: PCWSTR(pattern.as_ptr()),
        }])?;
        dialog.SetDefaultExtension(&HSTRING::from(extension))?;
        if let Dialog::Save(name, _) = kind {
            dialog.SetFileName(&HSTRING::from(name))?;
        }
        result(&dialog)
    }
}

/// Mostra a janela e devolve o caminho escolhido.
///
/// SAFETY: chamar na thread que criou a janela, com o COM inicializado.
unsafe fn result(dialog: &IFileDialog) -> windows::core::Result<Option<PathBuf>> {
    // SAFETY: garantido por quem chama; o texto é copiado antes de ser liberado.
    unsafe {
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
