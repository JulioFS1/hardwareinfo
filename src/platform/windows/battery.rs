//! Fonte de energia e baterias.

use windows::Win32::{
    Devices::DeviceAndDriverInstallation::{
        CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
        CM_Get_Device_Interface_ListW, CR_SUCCESS,
    },
    Foundation::{GENERIC_READ, GENERIC_WRITE},
    System::Power::{
        BATTERY_CHARGING, BATTERY_INFORMATION, BATTERY_POWER_ON_LINE, BATTERY_QUERY_INFORMATION,
        BATTERY_QUERY_INFORMATION_LEVEL, BATTERY_STATUS, BATTERY_UNKNOWN_CAPACITY,
        BATTERY_UNKNOWN_RATE, BATTERY_UNKNOWN_VOLTAGE, BATTERY_WAIT_STATUS, BatteryInformation,
        BatteryTemperature, GUID_DEVICE_BATTERY, GetSystemPowerStatus,
        IOCTL_BATTERY_QUERY_INFORMATION, IOCTL_BATTERY_QUERY_STATUS, IOCTL_BATTERY_QUERY_TAG,
        SYSTEM_POWER_STATUS,
    },
};

use super::{collector_error, device_io::Handle, read};
use crate::core::{
    error::CollectorError,
    hardware::{Field, provided},
    telemetry::{Battery, PowerState},
};

/// Se o computador tem uma bateria, sem consultar o driver dela.
pub fn is_portable() -> bool {
    const NO_BATTERY: u8 = 128;
    const UNKNOWN: u8 = 255;
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: ponteiro válido para a estrutura de saída.
    let answered = unsafe { GetSystemPowerStatus(&mut status) }.is_ok();
    // Na dúvida, vale o cuidado de um notebook.
    !answered || status.BatteryFlag == UNKNOWN || status.BatteryFlag & NO_BATTERY == 0
}

pub fn power_state() -> Field<PowerState> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: ponteiro válido para a estrutura de saída.
    unsafe { GetSystemPowerStatus(&mut status) }.map_err(|e| collector_error(&e))?;
    Ok(PowerState {
        on_ac: match status.ACLineStatus {
            0 => Ok(false),
            1 => Ok(true),
            _ => provided(None),
        },
        batteries: interfaces()
            .map(|paths| paths.iter().filter_map(|path| battery(path)).collect()),
    })
}

fn interfaces() -> Field<Vec<String>> {
    let error = |code: u32| CollectorError::Query(format!("código CONFIGRET {code}"));
    let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
    let mut length = 0;
    // SAFETY: ponteiros válidos; o buffer tem o tamanho que a API pediu.
    let buffer = unsafe {
        let class = &GUID_DEVICE_BATTERY;
        let code = CM_Get_Device_Interface_List_SizeW(&mut length, class, None, flags);
        if code != CR_SUCCESS {
            return Err(error(code.0));
        }
        let mut buffer = vec![0u16; length as usize];
        let code = CM_Get_Device_Interface_ListW(class, None, &mut buffer, flags);
        if code != CR_SUCCESS {
            return Err(error(code.0));
        }
        buffer
    };
    let paths = buffer.split(|c| *c == 0).filter(|path| !path.is_empty());
    Ok(paths.map(String::from_utf16_lossy).collect())
}

fn words(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn query(device: &Handle, tag: u32, level: BATTERY_QUERY_INFORMATION_LEVEL) -> Field<Vec<u8>> {
    const _: () = assert!(size_of::<BATTERY_QUERY_INFORMATION>() == 12);
    let input = words(&[tag, level.0.cast_unsigned(), 0]);
    device.control(IOCTL_BATTERY_QUERY_INFORMATION, &input)
}

/// `None` para um compartimento sem bateria.
fn battery(path: &str) -> Option<Battery> {
    /// As capacidades vêm em unidade própria do fabricante, e não em energia.
    const RELATIVE: u32 = 0x4000_0000;
    let device = Handle::open(path, GENERIC_READ.0 | GENERIC_WRITE.0).ok()?;
    let tag = device.control(IOCTL_BATTERY_QUERY_TAG, &words(&[0])).ok()?;
    let tag = u32::from_le_bytes(tag.get(..4)?.try_into().ok()?);
    if tag == 0 {
        return None;
    }
    let info = query(&device, tag, BatteryInformation);
    // SAFETY: estrutura preenchida pelo Windows para esta consulta.
    let info = info.and_then(|b| provided(unsafe { read::<BATTERY_INFORMATION>(&b) }));
    // Tempo de espera e demais condições zeradas: responde na hora.
    let mut wait = words(&[tag]);
    wait.resize(size_of::<BATTERY_WAIT_STATUS>(), 0);
    let status = device.control(IOCTL_BATTERY_QUERY_STATUS, &wait);
    // SAFETY: estrutura preenchida pelo Windows para este código.
    let status = status.and_then(|b| provided(unsafe { read::<BATTERY_STATUS>(&b) }));

    let absolute = info
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|i| provided((i.Capabilities & RELATIVE == 0).then_some(())));
    let energy = |milliwatt_hours: Field<u32>| {
        let value = milliwatt_hours?;
        absolute.clone()?;
        let known = value != 0 && value != BATTERY_UNKNOWN_CAPACITY;
        provided(known.then(|| f64::from(value) / 1000.0))
    };
    let of_info =
        |get: fn(&BATTERY_INFORMATION) -> u32| info.as_ref().map(get).map_err(Clone::clone);
    let capacity = status.as_ref().map(|s| s.Capacity).map_err(Clone::clone);
    let full = of_info(|i| i.FullChargedCapacity);
    let charge = capacity.clone().and_then(|capacity| {
        let full = full.clone()?;
        let known = capacity != BATTERY_UNKNOWN_CAPACITY && full != 0;
        let percent = f64::from(capacity) / f64::from(full.max(1)) * 100.0;
        provided(known.then(|| percent.min(100.0)))
    });
    let state = status.as_ref().map_or("Desconhecido", |s| {
        if s.PowerState & BATTERY_CHARGING != 0 {
            "Carregando"
        } else if s.PowerState & BATTERY_POWER_ON_LINE != 0 {
            "Na tomada, sem carregar"
        } else {
            "Descarregando"
        }
    });
    let temperature = query(&device, tag, BatteryTemperature).and_then(|bytes| {
        let tenths = bytes.get(..4).and_then(|b| b.try_into().ok());
        let tenths = tenths.map(u32::from_le_bytes).filter(|t| *t > 0);
        // Décimos de kelvin.
        provided(tenths.map(|t| f64::from(t) / 10.0 - 273.15))
    });
    Some(Battery {
        charge,
        remaining: energy(capacity),
        full: energy(full),
        design: energy(of_info(|i| i.DesignedCapacity)),
        rate: status.as_ref().map_err(Clone::clone).and_then(|s| {
            absolute.clone()?;
            let known = s.Rate.cast_unsigned() != BATTERY_UNKNOWN_RATE;
            provided(known.then(|| f64::from(s.Rate) / 1000.0))
        }),
        volts: status.as_ref().map_err(Clone::clone).and_then(|s| {
            let known = s.Voltage != 0 && s.Voltage != BATTERY_UNKNOWN_VOLTAGE;
            provided(known.then(|| f64::from(s.Voltage) / 1000.0))
        }),
        // Zero é o que os fabricantes informam quando não contam ciclos.
        cycles: of_info(|i| i.CycleCount).and_then(|c| provided((c > 0).then_some(c))),
        celsius: temperature,
        state,
    })
}
