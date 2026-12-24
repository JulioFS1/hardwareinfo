//! Contadores de desempenho (PDH): clock e consumo da CPU, discos e GPU.

use windows::{
    Win32::System::Performance::{
        PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT, PDH_FMT_COUNTERVALUE_ITEM_W,
        PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW,
        PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
    },
    core::{PCWSTR, w},
};

use crate::core::{
    compat::ProbeResult,
    error::CollectorError,
    hardware::{Field, provided},
    telemetry::{CpuReadings, DriveActivity, ThermalZone},
};

struct Query(PDH_HQUERY);

// SAFETY: a PDH aceita o uso de uma consulta por qualquer thread, desde que uma
// de cada vez, o que a posse exclusiva garante.
unsafe impl Send for Query {}

impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: o identificador veio de `PdhOpenQueryW` e só é fechado aqui.
        unsafe { PdhCloseQuery(self.0) };
    }
}

struct Counter(PDH_HCOUNTER);

// SAFETY: mesmo motivo de `Query`; os dois vivem juntos em `Counters`.
unsafe impl Send for Counter {}

fn check(code: u32) -> Result<(), u32> {
    if code == 0 { Ok(()) } else { Err(code) }
}

fn pdh_error(code: u32) -> CollectorError {
    /// Contador, objeto ou instância inexistente, ou coleta sem dados.
    const ABSENT: [u32; 5] = [
        0xC000_0BB8,
        0xC000_0BB9,
        0x8000_07D0,
        0x8000_07D1,
        0x8000_07D5,
    ];
    if ABSENT.contains(&code) {
        CollectorError::Unsupported("contador não existe neste Windows".into())
    } else {
        CollectorError::Query(format!("código PDH 0x{code:08X}"))
    }
}

/// Conjunto de contadores coletados no mesmo instante.
pub struct Counters {
    // Os contadores pertencem à consulta e são liberados com ela.
    counters: Vec<Result<Counter, u32>>,
    query: Query,
}

impl Counters {
    /// Um contador inexistente só afeta as leituras dele.
    pub fn open(paths: &[PCWSTR]) -> Field<Self> {
        let mut handle = PDH_HQUERY::default();
        // SAFETY: ponteiro de saída válido.
        check(unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut handle) }).map_err(pdh_error)?;
        let query = Query(handle);
        let add = |path: &PCWSTR| {
            let mut counter = PDH_HCOUNTER::default();
            // SAFETY: a consulta está aberta e `path` é uma literal.
            check(unsafe { PdhAddEnglishCounterW(query.0, *path, 0, &mut counter) })?;
            Ok(Counter(counter))
        };
        let counters: Vec<_> = paths.iter().map(add).collect();
        if let Some(code) = counters
            .iter()
            .all(Result::is_err)
            .then(|| counters.iter().find_map(|c| c.as_ref().err().copied()))
            .flatten()
        {
            return Err(pdh_error(code));
        }
        Ok(Self { counters, query })
    }

    /// Taxas só existem a partir da segunda coleta.
    pub fn collect(&self) -> Field<()> {
        // SAFETY: a consulta está aberta.
        check(unsafe { PdhCollectQueryData(self.query.0) }).map_err(pdh_error)
    }

    /// Nome e valor de cada instância válida do contador.
    pub fn values(&self, index: usize) -> Field<Vec<(String, f64)>> {
        // Sem isto, a PDH limita percentuais a 100, o que esconderia o turbo.
        const NO_CAP: u32 = 0x8000;
        const FORMAT: PDH_FMT = PDH_FMT(PDH_FMT_DOUBLE.0 | NO_CAP);
        const ITEM: usize = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let counter = provided(self.counters.get(index))?;
        let counter = counter.as_ref().map_err(|code| pdh_error(*code))?.0;
        let (mut size, mut count) = (0, 0);
        // SAFETY: a primeira chamada só pede o tamanho.
        let code =
            unsafe { PdhGetFormattedCounterArrayW(counter, FORMAT, &mut size, &mut count, None) };
        if code != PDH_MORE_DATA {
            check(code).map_err(pdh_error)?;
            return Ok(Vec::new());
        }
        let length = (size as usize).div_ceil(ITEM);
        let mut items = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); length];
        // SAFETY: o buffer tem ao menos `size` bytes, alinhados para o item.
        check(unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                FORMAT,
                &mut size,
                &mut count,
                Some(items.as_mut_ptr()),
            )
        })
        .map_err(pdh_error)?;
        let valid = [PDH_CSTATUS_VALID_DATA, PDH_CSTATUS_NEW_DATA];
        let items = items.iter().take(count as usize);
        Ok(items
            .filter(|item| valid.contains(&item.FmtValue.CStatus))
            .filter_map(|item| {
                // SAFETY: o nome aponta para dentro do buffer, ainda vivo, e o
                // formato pedido preenche `doubleValue`.
                let (name, value) = unsafe {
                    let value = item.FmtValue.Anonymous.doubleValue;
                    (item.szName.to_string().ok()?, value)
                };
                value.is_finite().then_some((name, value))
            })
            .collect())
    }
}

pub struct CpuSensors {
    clocks: Field<Counters>,
    energy: Field<Counters>,
    limits: Field<Counters>,
}

impl CpuSensors {
    pub fn open() -> Self {
        let sensors = Self {
            clocks: Counters::open(&[
                w!(r"\Processor Information(*)\% Processor Performance"),
                w!(r"\Processor Information(*)\Processor Frequency"),
            ]),
            energy: Counters::open(&[w!(r"\Energy Meter(*)\Power")]),
            limits: Counters::open(&[w!(r"\Processor Information(_Total)\% Performance Limit")]),
        };
        for counters in [&sensors.clocks, &sensors.energy, &sensors.limits]
            .into_iter()
            .flatten()
        {
            // Uma falha aqui se repete, e é informada, na primeira leitura.
            let _ = counters.collect();
        }
        sensors
    }

    pub fn read(&self) -> CpuReadings {
        let meters = self.meters();
        let meters = meters.as_ref().map_err(Clone::clone);
        let watts = |domain| {
            meters
                .clone()
                .and_then(|meters| domain_watts(meters, domain))
        };
        CpuReadings {
            clocks: self.clocks(),
            package_watts: watts("_PKG"),
            cores_watts: watts("_PP0"),
            dram_watts: watts("_DRAM"),
            performance_limit: self.performance_limit(),
        }
    }

    /// Clock nominal de cada thread vezes o desempenho relativo medido pelo
    /// processador, que passa de 100 % em turbo.
    fn clocks(&self) -> Field<Vec<f64>> {
        let counters = self.clocks.as_ref().map_err(Clone::clone)?;
        counters.collect()?;
        let performance = counters.values(0)?;
        let nominal = counters.values(1)?;
        // Só o primeiro grupo, o mesmo coberto pela leitura de utilização.
        let find = |list: &[(String, f64)], thread: usize| {
            let name = format!("0,{thread}");
            list.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
        };
        let clock = |thread| Some(find(&performance, thread)? / 100.0 * find(&nominal, thread)?);
        let clocks: Vec<f64> = (0..).map_while(clock).collect();
        provided((clocks.iter().any(|mhz| *mhz > 0.0)).then_some(clocks))
    }

    fn performance_limit(&self) -> Field<f64> {
        let counters = self.limits.as_ref().map_err(Clone::clone)?;
        counters.collect()?;
        let values = counters.values(0)?;
        // Zero seria um processador parado: o contador existe, mas não mede.
        provided(values.first().map(|(_, v)| *v).filter(|v| *v > 0.0))
    }

    /// Medidores de energia que o próprio Windows expõe em alguns
    /// processadores, em miliwatts.
    fn meters(&self) -> Field<Vec<(String, f64)>> {
        let counters = self.energy.as_ref().map_err(|_| no_meter())?;
        counters.collect().map_err(|_| no_meter())?;
        counters.values(0)
    }
}

fn no_meter() -> CollectorError {
    let detail = "este Windows não expõe o medidor de energia do processador";
    CollectorError::Unsupported(detail.into())
}

/// Consumo de um domínio, somando os processadores do computador.
fn domain_watts(meters: &[(String, f64)], domain: &str) -> Field<f64> {
    let packages = meters
        .iter()
        .filter(|(name, _)| name.starts_with("RAPL_Package") && name.ends_with(domain));
    let watts: Vec<f64> = packages
        .map(|(_, milliwatts)| milliwatts / 1000.0)
        .collect();
    let total: f64 = watts.iter().sum();
    if total > 0.0 {
        return Ok(total);
    }
    if watts.is_empty() {
        return Err(no_meter());
    }
    // Algo ligado nunca consome zero: o medidor existe, mas não mede.
    let detail = "o processador tem este medidor, mas ele não registra consumo";
    Err(CollectorError::Unsupported(detail.into()))
}

/// Zonas térmicas do firmware. Ao contrário do WMI, os contadores não exigem
/// elevação.
pub struct ThermalSensors(Field<Counters>);

impl ThermalSensors {
    pub fn open() -> Self {
        Self(Counters::open(&[
            w!(r"\Thermal Zone Information(*)\High Precision Temperature"),
            w!(r"\Thermal Zone Information(*)\Temperature"),
        ]))
    }

    pub fn read(&self) -> Field<Vec<ThermalZone>> {
        let counters = self.0.as_ref().map_err(Clone::clone)?;
        counters.collect()?;
        // Décimos de kelvin e, em versões antigas do Windows, kelvin inteiro.
        let precise = counters.values(0).unwrap_or_default();
        let (values, scale) = if precise.is_empty() {
            (counters.values(1)?, 1.0)
        } else {
            (precise, 10.0)
        };
        let zones = values.into_iter().filter(|(name, _)| name != "_Total");
        Ok(zones
            .map(|(name, value)| ThermalZone {
                name: name.trim_start_matches(r"\_TZ.").to_owned(),
                // Zero kelvin é um campo que o firmware não preencheu.
                celsius: provided((value > 0.0).then_some(value / scale - 273.15)),
            })
            .collect())
    }
}

/// São zonas do firmware, que podem ser fixas e não são o pacote da CPU.
pub fn thermal_zones() -> ProbeResult {
    match ThermalSensors::open().read() {
        Ok(zones) if zones.is_empty() => {
            ProbeResult::unsupported("a placa-mãe não declara zonas térmicas")
        }
        Ok(zones) => {
            let describe = |zone: &ThermalZone| match &zone.celsius {
                Ok(celsius) => format!("{}: {celsius:.0} °C", zone.name),
                Err(error) => format!("{}: {error}", zone.name),
            };
            let zones: Vec<String> = zones.iter().map(describe).collect();
            ProbeResult::partial(format!(
                "{}; não equivale à temperatura da CPU",
                zones.join(", ")
            ))
        }
        Err(CollectorError::Unsupported(_)) => {
            ProbeResult::unsupported("o equipamento não oferece esta consulta")
        }
        Err(error) => ProbeResult::error(error.to_string()),
    }
}

pub struct DriveSensors(Field<Counters>);

impl DriveSensors {
    pub fn open() -> Self {
        let counters = Counters::open(&[
            w!(r"\PhysicalDisk(*)\Disk Read Bytes/sec"),
            w!(r"\PhysicalDisk(*)\Disk Write Bytes/sec"),
            w!(r"\PhysicalDisk(*)\% Idle Time"),
        ]);
        if let Ok(counters) = &counters {
            let _ = counters.collect();
        }
        Self(counters)
    }

    pub fn read(&self) -> Field<Vec<DriveActivity>> {
        let counters = self.0.as_ref().map_err(Clone::clone)?;
        counters.collect()?;
        let columns = [0, 1, 2].map(|i| counters.values(i));
        // As instâncias têm a forma "0 C: D:"; "_Total" não tem número.
        let number = |name: &str| name.split(' ').next()?.parse::<u32>().ok();
        let find = |column: usize, index: u32| {
            let list = columns[column].as_ref().map_err(Clone::clone)?;
            let found = list.iter().find(|(name, _)| number(name) == Some(index));
            provided(found.map(|(_, value)| *value))
        };
        let mut indexes: Vec<u32> = columns
            .iter()
            .flatten()
            .flatten()
            .filter_map(|(name, _)| number(name))
            .collect();
        indexes.sort_unstable();
        indexes.dedup();
        Ok(indexes
            .into_iter()
            .map(|index| DriveActivity {
                index,
                read: find(0, index),
                write: find(1, index),
                active: find(2, index).map(|idle| (100.0 - idle).clamp(0.0, 100.0)),
            })
            .collect())
    }
}

fn probe(path: PCWSTR, ok: &str) -> ProbeResult {
    match Counters::open(&[path]).and_then(|counters| counters.collect()) {
        Ok(()) => ProbeResult::ok(ok),
        Err(CollectorError::Unsupported(detail)) => ProbeResult::unsupported(detail),
        Err(error) => ProbeResult::error(error.to_string()),
    }
}

pub fn cpu_counters() -> ProbeResult {
    probe(
        w!(r"\Processor Information(_Total)\% Processor Performance"),
        "clock efetivo disponível",
    )
}

/// Lista os medidores, porque os nomes variam conforme o processador.
pub fn energy_meter() -> ProbeResult {
    let names = Counters::open(&[w!(r"\Energy Meter(*)\Power")]).and_then(|counters| {
        counters.collect()?;
        // A potência é uma taxa: a primeira coleta serve só de referência.
        std::thread::sleep(std::time::Duration::from_millis(250));
        counters.collect()?;
        counters.values(0)
    });
    match names {
        Ok(meters) if !meters.is_empty() => {
            let names: Vec<String> = meters.into_iter().map(|(name, _)| name).collect();
            ProbeResult::ok(names.join(", "))
        }
        Ok(_) | Err(CollectorError::Unsupported(_)) => {
            ProbeResult::unsupported("nenhum medidor de energia exposto pelo Windows")
        }
        Err(error) => ProbeResult::error(error.to_string()),
    }
}

pub fn gpu_counters() -> ProbeResult {
    probe(
        w!(r"\GPU Engine(*)\Utilization Percentage"),
        "uso por motor disponível",
    )
}
