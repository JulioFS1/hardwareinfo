//! Dispositivos e suas propriedades (Configuration Manager).

use windows::{
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::{
                CM_DEVNODE_STATUS_FLAGS, CM_GETIDLIST_FILTER_PRESENT, CM_Get_DevNode_PropertyW,
                CM_Get_DevNode_Status, CM_Get_Device_ID_List_SizeW, CM_Get_Device_ID_ListW,
                CM_LOCATE_DEVNODE_FLAGS, CM_LOCATE_DEVNODE_NORMAL, CM_LOCATE_DEVNODE_PHANTOM,
                CM_Locate_DevNodeW, CM_PROB, CR_SUCCESS, DN_DEVICE_DISCONNECTED, DN_DISABLEABLE,
                DN_HAS_PROBLEM,
            },
            Properties::{
                DEVPKEY_Device_PowerData, DEVPROP_TYPE_BINARY, DEVPROP_TYPE_FILETIME,
                DEVPROP_TYPE_STRING, DEVPROP_TYPE_STRING_LIST, DEVPROP_TYPE_UINT32, DEVPROPTYPE,
            },
        },
        Foundation::DEVPROPKEY,
    },
    core::{HSTRING, PCWSTR},
};

use super::wide_to_string;
use crate::core::{devices::NodeStatus, error::CollectorError, hardware::Field};

pub struct DevNode(u32);

/// Identificadores de instância aceitos por `flags` e `filter`. O erro é o
/// código CONFIGRET.
pub fn list(filter: Option<&str>, flags: u32) -> Result<Vec<String>, u32> {
    let filter = filter.map(HSTRING::from);
    let filter = filter
        .as_ref()
        .map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr()));
    // SAFETY: `filter` vive durante as chamadas e o buffer tem o tamanho que a
    // própria API pediu.
    let buffer = unsafe {
        let mut length = 0;
        let code = CM_Get_Device_ID_List_SizeW(&mut length, filter, flags);
        if code != CR_SUCCESS {
            return Err(code.0);
        }
        let mut buffer = vec![0u16; length as usize];
        let code = CM_Get_Device_ID_ListW(filter, &mut buffer, flags);
        if code != CR_SUCCESS {
            return Err(code.0);
        }
        buffer
    };
    // Lista de textos terminados em zero, encerrada por um texto vazio.
    let ids = buffer.split(|c| *c == 0).filter(|id| !id.is_empty());
    Ok(ids.map(String::from_utf16_lossy).collect())
}

/// Dispositivos presentes aceitos por um filtro, com seus identificadores.
pub fn present(filter: &str, flag: u32) -> Field<Vec<(String, DevNode)>> {
    let ids = list(Some(filter), flag | CM_GETIDLIST_FILTER_PRESENT)
        .map_err(|code| CollectorError::Query(format!("código CONFIGRET {code}")))?;
    Ok(ids
        .into_iter()
        .filter_map(|id| DevNode::open(&id).map(|node| (id, node)))
        .collect())
}

impl DevNode {
    /// Só encontra dispositivos presentes.
    pub fn open(id: &str) -> Option<Self> {
        Self::locate(id, CM_LOCATE_DEVNODE_NORMAL)
    }

    /// Encontra também os que já saíram do computador.
    pub fn open_any(id: &str) -> Option<Self> {
        Self::locate(id, CM_LOCATE_DEVNODE_PHANTOM)
    }

    /// Identificador do nó, para as funções `CM_*`.
    pub fn handle(&self) -> u32 {
        self.0
    }

    fn locate(id: &str, flags: CM_LOCATE_DEVNODE_FLAGS) -> Option<Self> {
        let id = HSTRING::from(id);
        let mut node = 0;
        // SAFETY: ponteiros válidos durante a chamada.
        let code = unsafe { CM_Locate_DevNodeW(&mut node, PCWSTR(id.as_ptr()), flags) };
        (code == CR_SUCCESS).then_some(Self(node))
    }

    /// Situação de um dispositivo presente.
    pub fn status(&self) -> Option<NodeStatus> {
        let (mut flags, mut problem) = (CM_DEVNODE_STATUS_FLAGS::default(), CM_PROB::default());
        // SAFETY: ponteiros válidos durante a chamada.
        let code = unsafe { CM_Get_DevNode_Status(&mut flags, &mut problem, self.0, 0) };
        let has = |flag: CM_DEVNODE_STATUS_FLAGS| flags.0 & flag.0 != 0;
        (code == CR_SUCCESS).then(|| NodeStatus {
            problem: has(DN_HAS_PROBLEM).then_some(problem.0),
            disconnected: has(DN_DEVICE_DISCONNECTED),
            can_disable: has(DN_DISABLEABLE),
        })
    }

    fn read(&self, key: &DEVPROPKEY, expected: DEVPROPTYPE) -> Option<Vec<u8>> {
        let mut buffer = vec![0u8; 4096];
        let mut size = buffer.len() as u32;
        let mut kind = DEVPROPTYPE::default();
        // SAFETY: `size` informa a capacidade real do buffer.
        let code = unsafe {
            CM_Get_DevNode_PropertyW(
                self.0,
                key,
                &mut kind,
                Some(buffer.as_mut_ptr()),
                &mut size,
                0,
            )
        };
        if code != CR_SUCCESS || kind != expected {
            return None;
        }
        buffer.truncate(size as usize);
        Some(buffer)
    }

    pub fn text(&self, key: &DEVPROPKEY) -> Option<String> {
        let bytes = self.read(key, DEVPROP_TYPE_STRING)?;
        Some(wide_to_string(&words(&bytes))).filter(|t| !t.is_empty())
    }

    pub fn texts(&self, key: &DEVPROPKEY) -> Vec<String> {
        let bytes = self.read(key, DEVPROP_TYPE_STRING_LIST);
        let words = words(&bytes.unwrap_or_default());
        let items = words.split(|c| *c == 0).filter(|t| !t.is_empty());
        items.map(String::from_utf16_lossy).collect()
    }

    pub fn number(&self, key: &DEVPROPKEY) -> Option<u32> {
        let bytes = self.read(key, DEVPROP_TYPE_UINT32)?;
        Some(u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?))
    }

    /// Estado de energia mais recente, segundo os dados de energia do nó.
    pub fn power_state(&self) -> Option<u32> {
        // `CM_POWER_DATA` começa pelo próprio tamanho e pelo estado atual.
        let bytes = self.read(&DEVPKEY_Device_PowerData, DEVPROP_TYPE_BINARY)?;
        Some(u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?))
    }

    /// Data de um FILETIME, no formato dia/mês/ano.
    pub fn date(&self, key: &DEVPROPKEY) -> Option<String> {
        /// Segundos entre 1601, origem do FILETIME, e 1970.
        const EPOCH_OFFSET: i64 = 11_644_473_600;
        let bytes = self.read(key, DEVPROP_TYPE_FILETIME)?;
        let ticks = i64::from_le_bytes(bytes.get(..8)?.try_into().ok()?);
        let time = chrono::DateTime::from_timestamp(ticks / 10_000_000 - EPOCH_OFFSET, 0)?;
        Some(time.format("%d/%m/%Y").to_string())
    }
}

fn words(bytes: &[u8]) -> Vec<u16> {
    let pairs = bytes.as_chunks::<2>().0.iter();
    pairs.map(|b| u16::from_le_bytes(*b)).collect()
}
