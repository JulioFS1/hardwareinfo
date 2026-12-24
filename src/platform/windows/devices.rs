//! Inventário de dispositivos, aviso de mudanças e operações sobre eles.

use std::collections::HashSet;

use windows::Win32::{
    Devices::{
        DeviceAndDriverInstallation::{
            CM_DEVCAP_REMOVABLE, CM_DEVCAP_SURPRISEREMOVALOK, CM_DEVCAP_UNIQUEID,
            CM_DISABLE_PERSIST, CM_DISABLE_UI_NOT_OK, CM_Disable_DevNode, CM_Enable_DevNode,
            CM_GETIDLIST_FILTER_PRESENT, CM_NOTIFY_ACTION, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER,
            CM_NOTIFY_FILTER_FLAG_ALL_DEVICE_INSTANCES, CM_NOTIFY_FILTER_TYPE_DEVICEINSTANCE,
            CM_Register_Notification, CM_Request_Device_EjectW, CM_Unregister_Notification,
            CONFIGRET, CR_ACCESS_DENIED, CR_NEED_RESTART, CR_REMOVE_VETOED, CR_SUCCESS,
            HCMNOTIFICATION, PNP_VETO_TYPE,
        },
        Properties::{
            DEVPKEY_Device_BusReportedDeviceDesc, DEVPKEY_Device_Capabilities,
            DEVPKEY_Device_Class, DEVPKEY_Device_CompatibleIds, DEVPKEY_Device_DeviceDesc,
            DEVPKEY_Device_DriverDate, DEVPKEY_Device_DriverInfPath, DEVPKEY_Device_DriverProvider,
            DEVPKEY_Device_DriverVersion, DEVPKEY_Device_EnumeratorName,
            DEVPKEY_Device_HardwareIds, DEVPKEY_Device_InstallDate, DEVPKEY_Device_LastArrivalDate,
            DEVPKEY_Device_LastRemovalDate, DEVPKEY_Device_LocationInfo,
            DEVPKEY_Device_LocationPaths, DEVPKEY_Device_Manufacturer, DEVPKEY_Device_Parent,
            DEVPKEY_Device_Service, DEVPKEY_NAME,
        },
    },
    Foundation::DEVPROPKEY,
};

use super::{
    devnode::{self, DevNode},
    wide_to_string,
};
use crate::{
    core::{
        compat::ProbeResult,
        devices::{Device, Driver, Inventory},
        error::CollectorError,
        hardware::Field,
    },
    platform::Applied,
};

/// Último pai de um dispositivo ausente. Falta na biblioteca `windows`.
#[allow(non_upper_case_globals, reason = "nome usado pelo SDK do Windows")]
const DEVPKEY_Device_LastKnownParent: DEVPROPKEY = DEVPROPKEY {
    fmtid: windows::core::GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29),
    pid: 10,
};

/// Dispositivos presentes e os que já estiveram neste computador.
pub fn devices() -> Field<Vec<Device>> {
    let list = |flags| {
        let failed = |code| CollectorError::Query(format!("código CONFIGRET {code}"));
        devnode::list(None, flags).map_err(failed)
    };
    let present: HashSet<String> = list(CM_GETIDLIST_FILTER_PRESENT)?.into_iter().collect();
    if present.is_empty() {
        let detail = "o Windows não listou nenhum dispositivo";
        return Err(CollectorError::Query(detail.into()));
    }
    let all = list(0)?.into_iter();
    Ok(all
        .filter_map(|id| {
            let node = DevNode::open_any(&id)?;
            let is_present = present.contains(&id);
            Some(describe(id, &node, is_present))
        })
        .collect())
}

fn describe(id: String, node: &DevNode, present: bool) -> Device {
    let capabilities = node.number(&DEVPKEY_Device_Capabilities).unwrap_or(0);
    let description = node.text(&DEVPKEY_Device_DeviceDesc);
    let parent = node.text(&DEVPKEY_Device_Parent);
    let from_id = || id.split('\\').next().unwrap_or_default().to_owned();
    Device {
        parent: parent.or_else(|| node.text(&DEVPKEY_Device_LastKnownParent)),
        name: node.text(&DEVPKEY_NAME).or_else(|| description.clone()),
        model: node
            .text(&DEVPKEY_Device_BusReportedDeviceDesc)
            .or(description),
        manufacturer: node.text(&DEVPKEY_Device_Manufacturer),
        class: node.text(&DEVPKEY_Device_Class),
        enumerator: node
            .text(&DEVPKEY_Device_EnumeratorName)
            .unwrap_or_else(from_id),
        hardware_ids: node.texts(&DEVPKEY_Device_HardwareIds),
        compatible_ids: node.texts(&DEVPKEY_Device_CompatibleIds),
        location: node.text(&DEVPKEY_Device_LocationInfo),
        location_path: node.texts(&DEVPKEY_Device_LocationPaths).into_iter().next(),
        present,
        status: present.then(|| node.status()).flatten(),
        removable: capabilities & CM_DEVCAP_REMOVABLE.0 != 0,
        surprise_removal_ok: capabilities & CM_DEVCAP_SURPRISEREMOVALOK.0 != 0,
        unique_id: capabilities & CM_DEVCAP_UNIQUEID.0 != 0,
        power_state: present.then(|| node.power_state()).flatten(),
        driver: Driver {
            provider: node.text(&DEVPKEY_Device_DriverProvider),
            version: node.text(&DEVPKEY_Device_DriverVersion),
            date: node.date(&DEVPKEY_Device_DriverDate),
            inf: node.text(&DEVPKEY_Device_DriverInfPath),
            service: node.text(&DEVPKEY_Device_Service),
        },
        installed: node.date(&DEVPKEY_Device_InstallDate),
        last_arrival: node.date(&DEVPKEY_Device_LastArrivalDate),
        last_removal: node.date(&DEVPKEY_Device_LastRemovalDate),
        id,
    }
}

/// Só quantidades: nomes e identificadores ficam fora do diagnóstico.
pub fn probe() -> ProbeResult {
    let started = std::time::Instant::now();
    let summary = match devices() {
        Ok(devices) => Inventory::new(devices).summary(),
        Err(error) => return ProbeResult::error(error.to_string()),
    };
    let elapsed = started.elapsed().as_millis();
    let detail = format!("{summary}; leitura em {elapsed} ms");
    match DeviceWatch::open(Box::new(|| {})) {
        Ok(_) => ProbeResult::ok(detail),
        Err(error) => ProbeResult::partial(format!("{detail}; sem aviso de conexão: {error}")),
    }
}

type OnChange = Box<dyn Fn() + Send + Sync>;

/// Aviso do Windows quando um dispositivo entra, sai ou reinicia.
pub struct DeviceWatch {
    registration: HCMNOTIFICATION,
    /// Usada pelo Windows até o registro ser desfeito. O ponteiro para
    /// `OnChange` precisa de um endereço fixo.
    context: *mut OnChange,
}

impl DeviceWatch {
    pub fn open(on_change: OnChange) -> Field<Self> {
        let filter = CM_NOTIFY_FILTER {
            cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
            Flags: CM_NOTIFY_FILTER_FLAG_ALL_DEVICE_INSTANCES,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINSTANCE,
            ..Default::default()
        };
        let context = Box::into_raw(Box::new(on_change));
        let mut watch = Self {
            registration: HCMNOTIFICATION::default(),
            context,
        };
        // SAFETY: `context` só é liberado depois de o registro ser desfeito.
        let code = unsafe {
            CM_Register_Notification(
                &filter,
                Some(context.cast_const().cast()),
                Some(notified),
                &mut watch.registration,
            )
        };
        if code != CR_SUCCESS {
            watch.registration = HCMNOTIFICATION::default();
            return Err(configuration_error(code));
        }
        Ok(watch)
    }
}

impl Drop for DeviceWatch {
    fn drop(&mut self) {
        // SAFETY: desfazer o registro espera as chamadas em andamento, então
        // ninguém mais usa `context` quando ele é liberado.
        unsafe {
            if !self.registration.is_invalid() {
                CM_Unregister_Notification(self.registration);
            }
            drop(Box::from_raw(self.context));
        }
    }
}

/// SAFETY: chamada pelo Windows com o `context` do registro.
unsafe extern "system" fn notified(
    _: HCMNOTIFICATION,
    context: *const core::ffi::c_void,
    _: CM_NOTIFY_ACTION,
    _: *const CM_NOTIFY_EVENT_DATA,
    _: u32,
) -> u32 {
    // SAFETY: `DeviceWatch` mantém o valor vivo enquanto há registro.
    let on_change = unsafe { &*context.cast::<OnChange>() };
    on_change();
    0
}

fn configuration_error(code: CONFIGRET) -> CollectorError {
    let detail = format!("código CONFIGRET {}", code.0);
    if code == CR_ACCESS_DENIED {
        CollectorError::PermissionDenied(detail)
    } else {
        CollectorError::Query(detail)
    }
}

fn applied(code: CONFIGRET) -> Field<Applied> {
    match code {
        CR_SUCCESS => Ok(Applied::Done),
        CR_NEED_RESTART => Ok(Applied::NeedsRestart),
        code => Err(configuration_error(code)),
    }
}

fn node(id: &str) -> Field<DevNode> {
    let missing = || CollectorError::Temporary("o dispositivo não está mais conectado".into());
    DevNode::open(id).ok_or_else(missing)
}

/// Exige administrador. Sem `persist`, vale até o computador reiniciar.
pub fn disable_device(id: &str, persist: bool) -> Field<Applied> {
    let persist = if persist { CM_DISABLE_PERSIST } else { 0 };
    // SAFETY: a função só recebe números.
    applied(unsafe { CM_Disable_DevNode(node(id)?.handle(), CM_DISABLE_UI_NOT_OK | persist) })
}

/// Exige administrador.
pub fn enable_device(id: &str) -> Field<Applied> {
    // SAFETY: a função só recebe números.
    applied(unsafe { CM_Enable_DevNode(node(id)?.handle(), 0) })
}

pub fn eject_device(id: &str) -> Field<Applied> {
    let node = node(id)?;
    let (mut veto, mut name) = (PNP_VETO_TYPE::default(), [0u16; 260]);
    // SAFETY: os ponteiros valem durante a chamada e o tamanho vai com o buffer.
    let code =
        unsafe { CM_Request_Device_EjectW(node.handle(), Some(&mut veto), Some(&mut name), 0) };
    // Quando se pede o motivo, a recusa também pode vir como sucesso.
    if code == CR_REMOVE_VETOED || (code == CR_SUCCESS && veto.0 != 0) {
        let blame = wide_to_string(&name);
        tracing::warn!(motivo = veto.0, "remoção segura recusada pelo Windows");
        return Err(CollectorError::Temporary(refusal(veto, &blame)));
    }
    applied(code)
}

/// Motivo da recusa. `blame` pode ser um programa, um driver ou um dispositivo.
fn refusal(veto: PNP_VETO_TYPE, blame: &str) -> String {
    let reason = match veto.0 {
        2 | 5 | 6 => "há arquivos ou programas usando o dispositivo",
        3 => "um aplicativo não permitiu",
        4 => "um serviço do Windows não permitiu",
        7 | 11 => "o driver não permitiu",
        10 => "o dispositivo não pode ser parado",
        12 => "a sua conta não tem permissão",
        _ => "o Windows recusou",
    };
    // Um identificador de dispositivo não ajuda e pode trazer número de série.
    if blame.is_empty() || blame.contains('\\') {
        reason.into()
    } else {
        format!("{reason} ({blame})")
    }
}
