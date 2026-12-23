//! Discos físicos, consultados sem elevação.
//!
//! Abrir o disco com acesso zero permite só pedir propriedades: não é possível
//! ler nem gravar dados por este identificador.

use std::ffi::{CStr, c_void};

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        Storage::FileSystem::{
            BusTypeAta, BusTypeNvme, BusTypeRAID, BusTypeSata, BusTypeUsb, CreateFileW,
            FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
            STORAGE_BUS_TYPE,
        },
        System::{
            IO::DeviceIoControl,
            Ioctl::{
                IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR,
                STORAGE_PROPERTY_ID, STORAGE_PROPERTY_QUERY, STORAGE_TEMPERATURE_DATA_DESCRIPTOR,
                StorageDeviceProperty, StorageDeviceTemperatureProperty,
            },
        },
    },
    core::HSTRING,
};

use crate::core::compat::ProbeResult;

/// Números de disco verificados. O Windows os atribui a partir de zero, com
/// possíveis lacunas depois de remoções.
const MAX_DRIVES: u32 = 32;

struct Drive(HANDLE);

impl Drop for Drive {
    fn drop(&mut self) {
        // SAFETY: o identificador é válido e só é fechado aqui.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

impl Drive {
    fn open(index: u32) -> Option<Self> {
        let path = HSTRING::from(format!(r"\\.\PhysicalDrive{index}"));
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

    /// Consulta uma propriedade e devolve só os bytes preenchidos.
    fn query(&self, property: STORAGE_PROPERTY_ID) -> windows::core::Result<Vec<u8>> {
        let query = STORAGE_PROPERTY_QUERY {
            PropertyId: property,
            QueryType: PropertyStandardQuery,
            AdditionalParameters: [0],
        };
        let mut buffer = vec![0u8; 1024];
        let mut returned = 0;
        // SAFETY: entrada e saída são válidas, com os tamanhos corretos.
        unsafe {
            DeviceIoControl(
                self.0,
                IOCTL_STORAGE_QUERY_PROPERTY,
                Some((&raw const query).cast::<c_void>()),
                size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                Some(buffer.as_mut_ptr().cast()),
                buffer.len() as u32,
                Some(&mut returned),
                None,
            )?;
        }
        buffer.truncate(returned as usize);
        Ok(buffer)
    }
}

/// Lê uma estrutura do início do buffer, se ele a contiver inteira.
///
/// SAFETY: `T` deve aceitar qualquer padrão de bits vindo do Windows.
unsafe fn read<T: Copy>(buffer: &[u8]) -> Option<T> {
    (buffer.len() >= size_of::<T>())
        .then(|| unsafe { buffer.as_ptr().cast::<T>().read_unaligned() })
}

fn drives() -> Vec<Drive> {
    (0..MAX_DRIVES).filter_map(Drive::open).collect()
}

fn bus_name(bus: STORAGE_BUS_TYPE) -> &'static str {
    #[allow(non_upper_case_globals, reason = "constantes da API do Windows")]
    match bus {
        BusTypeNvme => "NVMe",
        BusTypeSata | BusTypeAta => "SATA",
        BusTypeUsb => "USB",
        BusTypeRAID => "RAID",
        _ => "outro barramento",
    }
}

fn describe(drive: &Drive) -> Option<String> {
    let buffer = drive.query(StorageDeviceProperty).ok()?;
    // SAFETY: estrutura preenchida pelo Windows para esta propriedade.
    let descriptor = unsafe { read::<STORAGE_DEVICE_DESCRIPTOR>(&buffer) }?;
    let offset = descriptor.ProductIdOffset as usize;
    let model = (offset != 0)
        .then(|| buffer.get(offset..))
        .flatten()
        .and_then(|bytes| CStr::from_bytes_until_nul(bytes).ok())
        .map(|text| text.to_string_lossy().trim().to_owned())
        .filter(|text| !text.is_empty())?;
    Some(format!("{model} ({})", bus_name(descriptor.BusType)))
}

pub fn identity() -> ProbeResult {
    let drives = drives();
    if drives.is_empty() {
        return ProbeResult::unsupported("nenhum disco físico acessível");
    }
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

fn read_temperature(drive: &Drive) -> Option<i16> {
    let buffer = drive.query(StorageDeviceTemperatureProperty).ok()?;
    // SAFETY: estrutura preenchida pelo Windows para esta propriedade.
    let data = unsafe { read::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>(&buffer) }?;
    // Alguns controladores respondem com zero ou mínimo quando não há sensor.
    let celsius = data.TemperatureInfo[0].Temperature;
    (data.InfoCount > 0 && celsius != 0 && celsius != i16::MIN).then_some(celsius)
}

pub fn temperature() -> ProbeResult {
    let drives = drives();
    let readings: Vec<String> = drives
        .iter()
        .filter_map(read_temperature)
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
