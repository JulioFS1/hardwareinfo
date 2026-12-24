//! Sensores das placas de vídeo.
//!
//! O uso por motor vem dos contadores do Windows, para qualquer fabricante. Os
//! demais sensores vêm da NVML nas placas NVIDIA e, nas outras, do que o driver
//! repassa ao Windows.

use nvml_wrapper::{
    Device, Nvml,
    bitmasks::device::ThrottleReasons,
    enum_wrappers::device::{Clock, TemperatureSensor, TemperatureThreshold},
    enums::device::SampleValue,
    error::NvmlError,
    structs::device::FieldId,
};
use windows::{
    Wdk::Graphics::Direct3D::{
        D3DKMT_ADAPTER_PERFDATA, D3DKMT_CLOSEADAPTER, D3DKMT_OPENADAPTERFROMLUID,
        D3DKMT_QUERYADAPTERINFO, D3DKMTCloseAdapter, D3DKMTOpenAdapterFromLuid,
        D3DKMTQueryAdapterInfo, KMTQAITYPE_ADAPTERPERFDATA,
    },
    Win32::Foundation::LUID,
    core::w,
};

use super::{
    collector_error,
    gpu::{NVIDIA, adapters, nvml_error, open_nvml, pci_address, physical},
    perf::Counters,
};
use crate::core::{
    error::CollectorError,
    hardware::{Field, PciId, provided},
    telemetry::{EngineUsage, Fan, GpuReadings, instance_luid},
};

struct Gpu {
    id: PciId,
    address: Option<String>,
    /// Adaptadores do Windows que correspondem a esta placa.
    luids: Field<Vec<u64>>,
    dedicated: Field<u64>,
}

pub struct GpuSensors {
    gpus: Field<Vec<Gpu>>,
    nvml: Option<Result<Nvml, NvmlError>>,
    counters: Field<Counters>,
}

const ENGINES: usize = 0;
const DEDICATED: usize = 1;
const SHARED: usize = 2;

impl GpuSensors {
    pub fn open() -> Self {
        let gpus = list();
        let found = gpus.as_deref().unwrap_or_default();
        let nvidia = found.iter().any(|gpu| gpu.id.vendor == NVIDIA);
        let counters = Counters::open(&[
            w!(r"\GPU Engine(*)\Utilization Percentage"),
            w!(r"\GPU Adapter Memory(*)\Dedicated Usage"),
            w!(r"\GPU Adapter Memory(*)\Shared Usage"),
        ]);
        if let Ok(counters) = &counters {
            let _ = counters.collect();
        }
        Self {
            nvml: nvidia.then(open_nvml),
            gpus,
            counters,
        }
    }

    /// Uma leitura por placa, na mesma ordem do inventário.
    pub fn read(&self) -> Field<Vec<GpuReadings>> {
        let gpus = self.gpus.as_ref().map_err(Clone::clone)?;
        let counters = self.counters.as_ref().map_err(Clone::clone);
        let counters = counters.and_then(|c| c.collect().map(|()| c));
        let values = [ENGINES, DEDICATED, SHARED]
            .map(|i| counters.clone().and_then(|counters| counters.values(i)));
        Ok(gpus.iter().map(|gpu| self.read_one(gpu, &values)).collect())
    }

    fn read_one(&self, gpu: &Gpu, values: &[Field<Vec<(String, f64)>>; 3]) -> GpuReadings {
        let luids = gpu.luids.as_ref().map_err(Clone::clone);
        let column = |i: usize| values[i].as_ref().map_err(Clone::clone);
        let engines = luids.clone().and_then(|luids| {
            let instances = column(ENGINES)?;
            Ok(EngineUsage::from_instances(instances, luids))
        });
        let memory = |i| {
            let luids = luids.clone()?;
            let matching = column(i)?
                .iter()
                .filter(|(name, _)| instance_luid(name).is_some_and(|l| luids.contains(&l)));
            // Adaptadores repetidos da mesma placa não somam memória.
            let bytes = matching.map(|(_, bytes)| *bytes as u64).max();
            provided(bytes)
        };
        let common = GpuReadings {
            usage: engines.clone().map(|e| e.busiest),
            engines,
            vram_used: memory(DEDICATED),
            vram_total: gpu.dedicated.clone(),
            shared_used: memory(SHARED),
            ..unavailable(&CollectorError::Unsupported(
                "o driver desta placa não repassa este dado ao Windows".into(),
            ))
        };
        match &self.nvml {
            Some(nvml) if gpu.id.vendor == NVIDIA => {
                let device = nvml.as_ref().map_err(nvml_error).and_then(|nvml| {
                    nvml.device_by_pci_bus_id(provided(gpu.address.as_deref())?)
                        .map_err(|e| nvml_error(&e))
                });
                match device {
                    Ok(device) => with_nvml(&device, common),
                    Err(error) => GpuReadings {
                        usage: common.usage,
                        engines: common.engines,
                        vram_used: common.vram_used,
                        vram_total: common.vram_total,
                        shared_used: common.shared_used,
                        ..unavailable(&error)
                    },
                }
            }
            _ => with_driver_data(luids.map(Vec::as_slice), common),
        }
    }
}

fn unavailable(error: &CollectorError) -> GpuReadings {
    fn missing<T>(error: &CollectorError) -> Field<T> {
        Err(error.clone())
    }
    GpuReadings {
        usage: missing(error),
        engines: missing(error),
        vram_used: missing(error),
        vram_total: missing(error),
        shared_used: missing(error),
        core_mhz: missing(error),
        memory_mhz: missing(error),
        celsius: missing(error),
        memory_celsius: missing(error),
        slowdown_celsius: missing(error),
        shutdown_celsius: missing(error),
        watts: missing(error),
        limit_watts: missing(error),
        power_load: missing(error),
        performance_state: missing(error),
        limited_by: missing(error),
        fans: missing(error),
    }
}

fn list() -> Field<Vec<Gpu>> {
    let devices = physical()?;
    let adapters = adapters().map_err(|e| collector_error(&e));
    let ids: Vec<PciId> = devices.iter().map(|(id, _)| *id).collect();
    Ok(devices
        .into_iter()
        .map(|(id, node)| {
            let same_model =
                |other: &&PciId| (other.vendor, other.device) == (id.vendor, id.device);
            let matching = adapters.as_ref().map_err(Clone::clone).map(|list| {
                let matches = |vendor: u32, device: u32| {
                    vendor == u32::from(id.vendor) && device == u32::from(id.device)
                };
                let same = list.iter().filter(|d| matches(d.VendorId, d.DeviceId));
                same.collect::<Vec<_>>()
            });
            let dedicated = matching
                .clone()
                .and_then(|list| provided(list.first().map(|d| d.DedicatedVideoMemory as u64)));
            // O Windows não diz qual adaptador é de qual placa, e atribuir ao
            // acaso trocaria as leituras entre elas.
            let luids = if ids.iter().filter(same_model).count() > 1 {
                Err(CollectorError::Unsupported(
                    "há placas idênticas, e o Windows não diz a qual delas a leitura pertence"
                        .into(),
                ))
            } else {
                matching.map(|list| list.iter().map(|d| luid_value(d.AdapterLuid)).collect())
            };
            Gpu {
                id,
                address: pci_address(&node),
                luids,
                dedicated,
            }
        })
        .collect())
}

fn luid_value(luid: LUID) -> u64 {
    u64::from(luid.HighPart.cast_unsigned()) << 32 | u64::from(luid.LowPart)
}

fn with_nvml(gpu: &Device, common: GpuReadings) -> GpuReadings {
    fn field<T>(result: Result<T, NvmlError>) -> Field<T> {
        result.map_err(|e| nvml_error(&e))
    }
    let watts = |milliwatts: Result<u32, NvmlError>| {
        field(milliwatts).map(|milliwatts| f64::from(milliwatts) / 1000.0)
    };
    let power = watts(gpu.power_usage());
    let limit = watts(gpu.enforced_power_limit());
    let memory = field(gpu.memory_info());
    GpuReadings {
        usage: field(gpu.utilization_rates()).map(|u| f64::from(u.gpu)),
        vram_used: memory.as_ref().map(|m| m.used).map_err(Clone::clone),
        vram_total: memory.map(|m| m.total),
        core_mhz: field(gpu.clock_info(Clock::Graphics)).map(f64::from),
        memory_mhz: field(gpu.clock_info(Clock::Memory)).map(f64::from),
        celsius: field(gpu.temperature(TemperatureSensor::Gpu)).map(f64::from),
        memory_celsius: memory_celsius(gpu),
        slowdown_celsius: field(gpu.temperature_threshold(TemperatureThreshold::Slowdown))
            .map(f64::from),
        shutdown_celsius: field(gpu.temperature_threshold(TemperatureThreshold::Shutdown))
            .map(f64::from),
        power_load: power.clone().and_then(|power| {
            let limit = limit.clone()?;
            provided((limit > 0.0).then_some(power / limit * 100.0))
        }),
        watts: power,
        limit_watts: limit,
        performance_state: field(gpu.performance_state()).map(|state| format!("P{}", state.as_c())),
        limited_by: field(gpu.current_throttle_reasons()).map(describe_limits),
        fans: field(gpu.num_fans()).map(|count| {
            let fan = |index| Fan {
                percent: field(gpu.fan_speed(index)).map(f64::from),
                rpm: field(gpu.fan_speed_rpm(index)).map(f64::from),
            };
            (0..count).map(fan).collect()
        }),
        ..common
    }
}

/// Só placas profissionais e algumas com memória HBM informam este sensor.
fn memory_celsius(gpu: &Device) -> Field<f64> {
    /// `NVML_FI_DEV_MEMORY_TEMP`.
    const MEMORY_TEMPERATURE: FieldId = FieldId(82);
    let error = |e: NvmlError| nvml_error(&e);
    let values = gpu.field_values_for(&[MEMORY_TEMPERATURE]).map_err(error)?;
    let sample = provided(values.into_iter().next())?.map_err(error)?;
    let celsius = match sample.value.map_err(error)? {
        SampleValue::U32(value) => f64::from(value),
        SampleValue::U64(value) => value as f64,
        _ => 0.0,
    };
    // Uma placa ligada nunca está a 0 °C: é um campo não preenchido.
    if celsius > 0.0 {
        Ok(celsius)
    } else {
        Err(nvml_error(&NvmlError::NotSupported))
    }
}

fn describe_limits(reasons: ThrottleReasons) -> String {
    use ThrottleReasons as R;
    let names = [
        (
            R::SW_POWER_CAP | R::HW_POWER_BRAKE_SLOWDOWN,
            "Limite de energia",
        ),
        (
            R::SW_THERMAL_SLOWDOWN | R::HW_THERMAL_SLOWDOWN,
            "Temperatura",
        ),
        (R::HW_SLOWDOWN, "Proteção da placa"),
        (
            R::APPLICATIONS_CLOCKS_SETTING | R::DISPLAY_CLOCK_SETTING,
            "Configuração de clock",
        ),
        (R::SYNC_BOOST, "Sincronia entre placas"),
        (R::GPU_IDLE, "Ociosa"),
    ];
    let active = names.iter().filter(|(mask, _)| reasons.intersects(*mask));
    let active: Vec<&str> = active.map(|(_, name)| *name).collect();
    if active.is_empty() {
        "Nada".into()
    } else {
        active.join(", ")
    }
}

/// Dados que o driver entrega ao Windows, os mesmos do Gerenciador de Tarefas.
/// Zero significa que o driver não preencheu o campo.
fn with_driver_data(luids: Field<&[u64]>, common: GpuReadings) -> GpuReadings {
    let data = luids.and_then(|luids| {
        let found = luids.iter().find_map(|luid| driver_data(*luid));
        provided(found)
    });
    let Ok(data) = data else {
        return common;
    };
    let filled = |value: u32| provided((value > 0).then_some(f64::from(value)));
    GpuReadings {
        memory_mhz: provided(
            (data.MemoryFrequency > 0).then_some(data.MemoryFrequency as f64 / 1e6),
        ),
        celsius: filled(data.Temperature).map(|tenths| tenths / 10.0),
        power_load: filled(data.Power).map(|tenths| tenths / 10.0),
        fans: filled(data.FanRPM).map(|rpm| {
            vec![Fan {
                percent: Err(CollectorError::Unsupported(
                    "o driver só informa a rotação".into(),
                )),
                rpm: Ok(rpm),
            }]
        }),
        ..common
    }
}

fn driver_data(luid: u64) -> Option<D3DKMT_ADAPTER_PERFDATA> {
    let mut open = D3DKMT_OPENADAPTERFROMLUID {
        AdapterLuid: LUID {
            HighPart: ((luid >> 32) as u32).cast_signed(),
            LowPart: luid as u32,
        },
        hAdapter: 0,
    };
    let mut data = D3DKMT_ADAPTER_PERFDATA::default();
    // SAFETY: estruturas válidas, com o tamanho informado; o adaptador é
    // fechado sempre que foi aberto.
    let status = unsafe {
        if D3DKMTOpenAdapterFromLuid(&mut open).is_err() {
            return None;
        }
        let mut query = D3DKMT_QUERYADAPTERINFO {
            hAdapter: open.hAdapter,
            Type: KMTQAITYPE_ADAPTERPERFDATA,
            pPrivateDriverData: (&raw mut data).cast(),
            PrivateDriverDataSize: size_of::<D3DKMT_ADAPTER_PERFDATA>() as u32,
        };
        let status = D3DKMTQueryAdapterInfo(&mut query);
        let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
            hAdapter: open.hAdapter,
        });
        status
    };
    status.is_ok().then_some(data)
}
