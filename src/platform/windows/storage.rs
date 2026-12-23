//! Discos físicos e volumes, consultados sem elevação.
//!
//! Abrir o disco com acesso zero permite só pedir propriedades: não é possível
//! ler nem gravar dados por este identificador.

use std::ffi::CStr;

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        Storage::FileSystem::{
            BusTypeAta, BusTypeNvme, BusTypeRAID, BusTypeSata, BusTypeSd, BusTypeSpaces,
            BusTypeUsb, CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
            GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
            OPEN_EXISTING, STORAGE_BUS_TYPE,
        },
        System::{
            IO::DeviceIoControl,
            Ioctl::{
                DEVICE_SEEK_PENALTY_DESCRIPTOR, DISK_GEOMETRY_EX, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
                IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_PREDICT_FAILURE,
                IOCTL_STORAGE_QUERY_PROPERTY, NVMeDataTypeLogPage, PropertyStandardQuery,
                ProtocolTypeNvme, STORAGE_DEVICE_DESCRIPTOR, STORAGE_DEVICE_NUMBER,
                STORAGE_PREDICT_FAILURE, STORAGE_PROPERTY_ID, STORAGE_PROPERTY_QUERY,
                STORAGE_PROTOCOL_DATA_DESCRIPTOR, STORAGE_PROTOCOL_SPECIFIC_DATA,
                STORAGE_TEMPERATURE_DATA_DESCRIPTOR, StorageDeviceProperty,
                StorageDeviceProtocolSpecificProperty, StorageDeviceSeekPenaltyProperty,
                StorageDeviceTemperatureProperty,
            },
        },
    },
    core::HSTRING,
};

use super::{collector_error, read, wide_to_string};
use crate::core::{
    compat::ProbeResult,
    drive_health::Health,
    error::CollectorError,
    hardware::{DriveInfo, Field, VolumeInfo, provided},
};

/// Números de disco verificados. O Windows os atribui a partir de zero, com
/// possíveis lacunas depois de remoções.
const MAX_DRIVES: u32 = 32;

/// Disco ou volume aberto só para consulta de propriedades.
struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: o identificador é válido e só é fechado aqui.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

impl Handle {
    fn open(path: &str) -> Option<Self> {
        let path = HSTRING::from(path);
        // SAFETY: `path` vive durante a chamada; acesso zero.
        unsafe {
            CreateFileW(
                &path,
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
        }
        .ok()
        .map(Self)
    }

    /// Envia `input` e devolve só os bytes preenchidos pelo driver.
    fn control(&self, code: u32, input: &[u8]) -> Field<Vec<u8>> {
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

    fn property(&self, property: STORAGE_PROPERTY_ID) -> Field<Vec<u8>> {
        self.control(IOCTL_STORAGE_QUERY_PROPERTY, &property_query(property, &[]))
    }
}

/// Monta uma `STORAGE_PROPERTY_QUERY` seguida dos parâmetros adicionais.
fn property_query(property: STORAGE_PROPERTY_ID, parameters: &[u32]) -> Vec<u8> {
    let head = [
        property.0.cast_unsigned(),
        PropertyStandardQuery.0.cast_unsigned(),
    ];
    let words = head.iter().chain(parameters);
    let mut query: Vec<u8> = words.flat_map(|w| w.to_le_bytes()).collect();
    query.resize(query.len().max(size_of::<STORAGE_PROPERTY_QUERY>()), 0);
    query
}

fn open_drives() -> Vec<(u32, Handle)> {
    (0..MAX_DRIVES)
        .filter_map(|i| Some((i, Handle::open(&format!(r"\\.\PhysicalDrive{i}"))?)))
        .collect()
}

fn bus_name(bus: STORAGE_BUS_TYPE) -> &'static str {
    #[allow(non_upper_case_globals, reason = "constantes da API do Windows")]
    match bus {
        BusTypeNvme => "NVMe",
        BusTypeSata | BusTypeAta => "SATA",
        BusTypeUsb => "USB",
        BusTypeRAID => "RAID",
        BusTypeSpaces => "Espaços de Armazenamento",
        BusTypeSd => "SD",
        _ => "Outro",
    }
}

struct Identity {
    model: Field<String>,
    vendor: Field<String>,
    firmware: Field<String>,
    serial: Field<String>,
    bus: STORAGE_BUS_TYPE,
    removable: bool,
}

fn identify(drive: &Handle) -> Field<Identity> {
    let buffer = drive.property(StorageDeviceProperty)?;
    // SAFETY: estrutura preenchida pelo Windows para esta propriedade.
    let d = provided(unsafe { read::<STORAGE_DEVICE_DESCRIPTOR>(&buffer) })?;
    let text = |offset: u32| {
        let bytes = buffer.get(offset as usize..).filter(|_| offset != 0);
        let text = bytes.and_then(|b| CStr::from_bytes_until_nul(b).ok());
        let text = text.map(|t| t.to_string_lossy().trim().to_owned());
        provided(text.filter(|t| !t.is_empty()))
    };
    Ok(Identity {
        model: text(d.ProductIdOffset),
        // Discos SATA e NVMe trazem o barramento, e não a marca, neste campo.
        vendor: text(d.VendorIdOffset).and_then(|v| {
            let generic = ["ATA", "NVMe"].contains(&v.as_str());
            provided((!generic).then_some(v))
        }),
        firmware: text(d.ProductRevisionOffset),
        serial: text(d.SerialNumberOffset),
        bus: d.BusType,
        removable: d.RemovableMedia,
    })
}

pub fn drives() -> Field<Vec<DriveInfo>> {
    let volumes = volumes();
    let opened = open_drives();
    if opened.is_empty() {
        let detail = "nenhum disco físico acessível";
        return Err(CollectorError::Query(detail.into()));
    }
    Ok(opened
        .iter()
        .map(|(index, drive)| {
            let volumes = volumes.iter().filter(|(disk, _)| disk == index);
            let volumes = volumes.map(|(_, volume)| volume.clone()).collect();
            let identity = identify(drive);
            let bus = identity.as_ref().ok().map(|i| i.bus);
            let (removable, texts) = match identity {
                Ok(i) => (i.removable, [i.model, i.vendor, i.firmware, i.serial]),
                Err(e) => (false, std::array::from_fn(|_| Err(e.clone()))),
            };
            let [model, vendor, firmware, serial] = texts;
            DriveInfo {
                index: *index,
                model,
                vendor,
                firmware,
                serial,
                bus: bus.map_or("Desconhecido", bus_name),
                removable: removable || bus == Some(BusTypeUsb),
                rotational: rotational(drive),
                bytes: capacity(drive),
                health: health(drive, bus),
                volumes,
            }
        })
        .collect())
}

fn rotational(drive: &Handle) -> Field<bool> {
    let buffer = drive.property(StorageDeviceSeekPenaltyProperty)?;
    // Lido por deslocamento: um booleano inválido em Rust seria indefinido.
    const OFFSET: usize = std::mem::offset_of!(DEVICE_SEEK_PENALTY_DESCRIPTOR, IncursSeekPenalty);
    provided(buffer.get(OFFSET).map(|b| *b != 0))
}

fn capacity(drive: &Handle) -> Field<u64> {
    let buffer = drive.control(IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, &[])?;
    // SAFETY: estrutura preenchida pelo Windows para este código.
    let geometry = unsafe { read::<DISK_GEOMETRY_EX>(&buffer) };
    provided(
        geometry
            .and_then(|g| u64::try_from(g.DiskSize).ok())
            .filter(|b| *b > 0),
    )
}

fn health(drive: &Handle, bus: Option<STORAGE_BUS_TYPE>) -> Field<Health> {
    match bus {
        Some(bus) if bus == BusTypeNvme => nvme_health(drive),
        Some(bus) if bus == BusTypeSata || bus == BusTypeAta => ata_health(drive),
        _ => Err(CollectorError::Unsupported(
            "este barramento não repassa os indicadores do disco".into(),
        )),
    }
}

fn nvme_health(drive: &Handle) -> Field<Health> {
    const SMART_LOG: u32 = 2;
    const LOG_SIZE: u32 = 512;
    const SPECIFIC: usize = size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>();
    // Campos de STORAGE_PROTOCOL_SPECIFIC_DATA, na ordem, seguidos do espaço
    // para a resposta.
    let mut parameters = vec![0u32; (SPECIFIC + LOG_SIZE as usize) / 4];
    parameters[0] = ProtocolTypeNvme.0.cast_unsigned();
    parameters[1] = NVMeDataTypeLogPage.0.cast_unsigned();
    parameters[2] = SMART_LOG;
    parameters[4] = SPECIFIC as u32;
    parameters[5] = LOG_SIZE;
    let query = property_query(StorageDeviceProtocolSpecificProperty, &parameters);
    let buffer = drive.control(IOCTL_STORAGE_QUERY_PROPERTY, &query)?;
    // SAFETY: estrutura preenchida pelo Windows para esta propriedade.
    let head = provided(unsafe { read::<STORAGE_PROTOCOL_DATA_DESCRIPTOR>(&buffer) })?;
    let base = std::mem::offset_of!(STORAGE_PROTOCOL_DATA_DESCRIPTOR, ProtocolSpecificData);
    let start = base.saturating_add(head.ProtocolSpecificData.ProtocolDataOffset as usize);
    provided(buffer.get(start..).and_then(Health::from_nvme_log))
}

fn ata_health(drive: &Handle) -> Field<Health> {
    let buffer = drive.control(IOCTL_STORAGE_PREDICT_FAILURE, &[])?;
    // SAFETY: estrutura preenchida pelo Windows para este código.
    let data = provided(unsafe { read::<STORAGE_PREDICT_FAILURE>(&buffer) })?;
    let health = Health::from_ata(data.PredictFailure != 0, &data.VendorSpecific);
    // Sem atributos, só um alerta de falha é informação útil.
    provided((health.failing || health.has_attributes()).then_some(health))
}

/// Volumes com letra, cada um com o número do disco em que está.
fn volumes() -> Vec<(u32, VolumeInfo)> {
    const REMOVABLE: u32 = 2;
    const FIXED: u32 = 3;
    // SAFETY: chamada sem parâmetros.
    let mask = unsafe { GetLogicalDrives() };
    ('A'..='Z')
        .enumerate()
        .filter(|(bit, _)| mask & (1 << bit) != 0)
        .filter_map(|(_, letter)| {
            let root = HSTRING::from(format!(r"{letter}:\"));
            // SAFETY: `root` vive durante a chamada.
            let kind = unsafe { GetDriveTypeW(&root) };
            // Unidades de rede e ópticas não pertencem a um disco local.
            [REMOVABLE, FIXED].contains(&kind).then_some(())?;
            let volume = Handle::open(&format!(r"\\.\{letter}:"))?;
            let buffer = volume.control(IOCTL_STORAGE_GET_DEVICE_NUMBER, &[]).ok()?;
            // SAFETY: estrutura preenchida pelo Windows para este código.
            let number = unsafe { read::<STORAGE_DEVICE_NUMBER>(&buffer) }?;
            Some((number.DeviceNumber, volume_info(letter, &root)?))
        })
        .collect()
}

fn volume_info(letter: char, root: &HSTRING) -> Option<VolumeInfo> {
    let (mut label, mut file_system) = ([0u16; 261], [0u16; 261]);
    let (mut total, mut free) = (0, 0);
    // SAFETY: ponteiros e buffers válidos durante as chamadas.
    unsafe {
        GetDiskFreeSpaceExW(root, None, Some(&mut total), Some(&mut free)).ok()?;
        // Um volume sem formatação conhecida ainda aparece, sem estes textos.
        let _ = GetVolumeInformationW(
            root,
            Some(&mut label),
            None,
            None,
            None,
            Some(&mut file_system),
        );
    }
    Some(VolumeInfo {
        letter,
        label: wide_to_string(&label),
        file_system: wide_to_string(&file_system),
        total,
        free,
    })
}

pub fn identity() -> ProbeResult {
    let drives = open_drives();
    if drives.is_empty() {
        return ProbeResult::unsupported("nenhum disco físico acessível");
    }
    let describe = |(_, drive): &(u32, Handle)| {
        let identity = identify(drive).ok()?;
        Some(format!(
            "{} ({})",
            identity.model.ok()?,
            bus_name(identity.bus)
        ))
    };
    let found: Vec<String> = drives.iter().filter_map(describe).collect();
    if found.len() == drives.len() {
        ProbeResult::ok(found.join("; "))
    } else {
        ProbeResult::partial(format!(
            "{} de {} discos identificados",
            found.len(),
            drives.len()
        ))
    }
}

fn read_temperature(drive: &Handle) -> Option<i16> {
    let buffer = drive.property(StorageDeviceTemperatureProperty).ok()?;
    // SAFETY: estrutura preenchida pelo Windows para esta propriedade.
    let data = unsafe { read::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>(&buffer) }?;
    // Alguns controladores respondem com zero ou mínimo quando não há sensor.
    let celsius = data.TemperatureInfo[0].Temperature;
    (data.InfoCount > 0 && celsius != 0 && celsius != i16::MIN).then_some(celsius)
}

pub fn temperature() -> ProbeResult {
    let drives = open_drives();
    let readings: Vec<String> = drives
        .iter()
        .filter_map(|(_, drive)| read_temperature(drive))
        .map(|celsius| format!("{celsius} °C"))
        .collect();
    if readings.is_empty() {
        ProbeResult::unsupported("nenhum disco informou temperatura")
    } else if readings.len() < drives.len() {
        let detail = readings.join(", ");
        ProbeResult::partial(format!(
            "{} de {} discos: {detail}",
            readings.len(),
            drives.len()
        ))
    } else {
        ProbeResult::ok(readings.join(", "))
    }
}
