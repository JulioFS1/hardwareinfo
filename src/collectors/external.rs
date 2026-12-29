//! Sensores que só um driver de kernel lê: pelo PawnIO, com um auxiliar que roda
//! como administrador, ou pelo LibreHardwareMonitor. Desligado por padrão.

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use super::{Collector, CollectorInfo, SampleResult, batch::Batch, cpu::is_intel};
use crate::{
    core::{
        cpu_sensor::CpuSample,
        error::CollectorError,
        external::{self, Kind, Part, Readings, Sensor},
        hardware::Field,
        metrics::{DeviceId, Origin, Source, Unit, metric},
    },
    monitoring::cpu_helper::CpuHelper,
    platform::{self, local_http},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SensorSource {
    #[default]
    Off,
    PawnIo,
    LibreHardwareMonitor,
}

/// O que a pessoa escolheu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SensorRequest {
    pub source: SensorSource,
    /// Porta do servidor do LibreHardwareMonitor.
    pub port: u16,
    /// Muda a cada vez que o aplicativo pode pedir a autorização de
    /// administrador. Zero enquanto a janela não apareceu.
    pub attempt: u32,
}

/// Escolha atual, lida pelo coletor a cada coleta.
#[derive(Clone, Default)]
pub struct SensorLink(Arc<Mutex<SensorRequest>>);

impl SensorLink {
    pub fn set(&self, request: SensorRequest) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = request;
    }

    fn get(&self) -> SensorRequest {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Início do identificador dos sensores que não têm um lugar próprio.
pub const PREFIX: &str = "external-";

/// Nome do componente dos sensores da placa-mãe.
pub const BOARD_PART: &str = "Placa-mãe";

/// Espera depois de uma falha, enquanto o LibreHardwareMonitor estiver fechado.
const RETRY: Duration = Duration::from_secs(10);

pub struct ExternalCollector {
    link: SensorLink,
    failed: Option<Failure>,
    helper: Option<Attempt>,
}

struct Failure {
    port: u16,
    at: Instant,
    error: CollectorError,
}

/// Resultado de um pedido de autorização. Só se repete se a pessoa pedir.
struct Attempt {
    number: u32,
    helper: Field<CpuHelper>,
}

impl ExternalCollector {
    pub fn new(link: SensorLink) -> Self {
        Self {
            link,
            failed: None,
            helper: None,
        }
    }

    fn read_program(&mut self, port: u16) -> Field<Readings> {
        if let Some(failure) = &self.failed
            && failure.port == port
            && failure.at.elapsed() < RETRY
        {
            return Err(failure.error.clone());
        }
        let result = fetch(port);
        self.failed = result.as_ref().err().map(|error| Failure {
            port,
            at: Instant::now(),
            error: error.clone(),
        });
        result
    }

    fn read_driver(&mut self, number: u32) -> Field<Readings> {
        if number == 0 {
            let detail = "a autorização de administrador é pedida quando a janela aparece";
            return Err(CollectorError::Temporary(detail.into()));
        }
        let current = self.helper.take().filter(|a| a.number == number);
        let attempt = self.helper.insert(current.unwrap_or_else(|| Attempt {
            number,
            helper: start_helper(),
        }));
        let helper = attempt.helper.as_mut().map_err(|error| error.clone())?;
        match helper.read() {
            Ok(sample) => sample.map(processor),
            Err(error) => {
                tracing::warn!(%error, "o auxiliar de sensores parou");
                let error = CollectorError::Temporary("a leitura pelo PawnIO parou".into());
                attempt.helper = Err(error.clone());
                Err(error)
            }
        }
    }
}

impl Collector for ExternalCollector {
    fn info(&self) -> CollectorInfo {
        let interval = Duration::from_secs(2);
        CollectorInfo::every("external", "Sensores internos", interval)
    }

    fn sample(&mut self) -> SampleResult {
        let request = self.link.get();
        if request.source != SensorSource::PawnIo {
            // Encerra o auxiliar.
            self.helper = None;
        }
        // A falta da fonte é um estado da leitura, e não uma falha da coleta.
        let samples = match request.source {
            SensorSource::Off => missing(Source::OperatingSystem, &needs_driver()),
            SensorSource::PawnIo => match self.read_driver(request.attempt) {
                Ok(readings) => samples(readings, Source::PawnIo, &only_processor()),
                Err(error) => missing(Source::PawnIo, &error),
            },
            SensorSource::LibreHardwareMonitor => match self.read_program(request.port) {
                Ok(readings) => samples(readings, Source::LibreHardwareMonitor, &not_listed()),
                Err(error) => missing(Source::LibreHardwareMonitor, &error),
            },
        };
        Ok(samples.finish())
    }
}

/// Confere o que dá para saber antes de incomodar a pessoa com o pedido.
fn start_helper() -> Field<CpuHelper> {
    if !is_intel() {
        let detail = "a leitura pelo PawnIO só atende a processadores Intel; em um AMD, use o LibreHardwareMonitor";
        return Err(CollectorError::Unsupported(detail.into()));
    }
    if platform::pawnio_version().is_none() {
        let detail = "o PawnIO não está instalado; baixe em pawnio.eu";
        return Err(CollectorError::DriverUnavailable(detail.into()));
    }
    CpuHelper::start()
}

fn processor(sample: CpuSample) -> Readings {
    let sensor = |id: String, kind, name: String, value| Sensor {
        id,
        part: Part::Cpu,
        kind,
        name,
        value,
    };
    let (temperature, voltage) = (Kind::Temperature, Kind::Voltage);
    let package = sensor("package".into(), temperature, String::new(), sample.package);
    let cores = sample.cores.into_iter().enumerate();
    let cores = cores.map(|(index, core)| {
        let kind = match core.performance {
            Some(true) => " (P)",
            Some(false) => " (E)",
            None => "",
        };
        let name = format!("núcleo {}{kind}", index + 1);
        sensor(format!("core-{index}"), temperature, name, core.celsius)
    });
    Readings {
        cpu_temperature: Some(package),
        cpu_limit: sample.limit,
        cpu_voltage: sample
            .volts
            .map(|volts| sensor("voltage".into(), voltage, String::new(), Some(volts))),
        others: cores.collect(),
    }
}

fn only_processor() -> CollectorError {
    let detail =
        "o PawnIO é usado só para o processador; a placa-mãe pode ser lida do LibreHardwareMonitor";
    CollectorError::Unsupported(detail.into())
}

fn not_listed() -> CollectorError {
    let detail =
        "o LibreHardwareMonitor não mostra este sensor; ele precisa ser aberto como administrador";
    CollectorError::Temporary(detail.into())
}

fn fetch(port: u16) -> Field<Readings> {
    let json = local_http::get(port, "data.json").map_err(|error| match error {
        CollectorError::Temporary(_) => CollectorError::Temporary(format!(
            "o LibreHardwareMonitor não respondeu na porta {port}; confira se ele está aberto e com o servidor web ligado"
        )),
        error => error,
    })?;
    external::parse(&json).ok_or_else(|| {
        let text = format!("a porta {port} responde, mas não é o LibreHardwareMonitor");
        CollectorError::Query(text)
    })
}

fn needs_driver() -> CollectorError {
    let detail = "o Windows só dá acesso a este sensor por driver de kernel. Em Configurações, é possível ligar a leitura";
    CollectorError::Unsupported(detail.into())
}

fn missing(source: Source, error: &CollectorError) -> Batch {
    let mut out = Batch::new(DeviceId::CPU, source);
    let absent = || Err::<f64, _>(error.clone());
    out.from(source, Origin::Measured)
        .number(metric::CPU_TEMPERATURE, Unit::Celsius, absent())
        .number(metric::CPU_VOLTAGE, Unit::Volt, absent())
        .device(DeviceId::BOARD);
    for metric in SUMMARIES.map(|(_, metric)| metric) {
        out.text::<&str>(metric, Err(error.clone()));
    }
    out
}

/// Linha que explica a falta de todos os sensores de um tipo.
const SUMMARIES: [(Kind, crate::core::metrics::Metric); 3] = [
    (Kind::Temperature, metric::BOARD_TEMPERATURES),
    (Kind::Voltage, metric::BOARD_VOLTAGES),
    (Kind::Fan, metric::BOARD_FANS),
];

/// `absent` explica os sensores que não vieram.
fn samples(readings: Readings, source: Source, absent: &CollectorError) -> Batch {
    let main = |sensor: Option<Sensor>| value(&sensor.ok_or_else(|| absent.clone())?);
    let mut out = Batch::new(DeviceId::CPU, source);
    out.from(source, Origin::Measured)
        .number(
            metric::CPU_TEMPERATURE,
            Unit::Celsius,
            main(readings.cpu_temperature),
        )
        .number(metric::CPU_VOLTAGE, Unit::Volt, main(readings.cpu_voltage));
    if let Some(limit) = readings.cpu_limit {
        out.number(metric::CPU_TEMPERATURE_LIMIT, Unit::Celsius, Ok(limit));
    }
    out.device(DeviceId::BOARD);
    for (kind, metric) in SUMMARIES {
        let is_kind = |s: &Sensor| s.part == Part::Board && s.kind == kind;
        if !readings.others.iter().any(is_kind) {
            out.text::<&str>(metric, Err(absent.clone()));
        }
    }
    for sensor in &readings.others {
        let part = match sensor.part {
            Part::Cpu => "Processador",
            Part::Board => BOARD_PART,
            Part::Gpu => "Placa de vídeo",
        };
        let (metric, unit) = match sensor.kind {
            Kind::Temperature => (metric::EXTERNAL_TEMPERATURE, Unit::Celsius),
            Kind::Voltage => (metric::EXTERNAL_VOLTAGE, Unit::Volt),
            Kind::Fan => (metric::FAN_RPM, Unit::Rpm),
        };
        out.device(DeviceId::numbered(PREFIX, &sensor.id))
            .text(metric::EXTERNAL_PART, Ok(part))
            .text(metric::EXTERNAL_NAME, Ok(&sensor.name))
            .number(metric, unit, value(sensor));
    }
    out
}

/// Uma entrada sem sensor devolve um extremo da escala, como −55 ou 127 °C.
fn value(sensor: &Sensor) -> Field<f64> {
    let value = sensor.value.ok_or(CollectorError::NotReported)?;
    let is_possible = match sensor.kind {
        Kind::Temperature => value > -40.0 && value < 126.0,
        Kind::Voltage => value.abs() < 100.0,
        Kind::Fan => (0.0..100_000.0).contains(&value),
    };
    if is_possible {
        Ok(value)
    } else {
        Err(CollectorError::Absent(
            "valor impossível, comum em uma entrada sem sensor".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::metrics::{MetricSample, SampleStatus};

    fn sensor(part: Part, kind: Kind, value: Option<f64>) -> Sensor {
        Sensor {
            id: "a-1".into(),
            part,
            kind,
            name: "Teste".into(),
            value,
        }
    }

    fn find(
        samples: &[MetricSample],
        wanted: crate::core::metrics::Metric,
    ) -> Option<&MetricSample> {
        samples.iter().find(|s| s.metric == wanted)
    }

    #[test]
    fn turned_off_explains_and_never_connects() {
        let mut collector = ExternalCollector::new(SensorLink::default());
        let samples = collector.sample().unwrap_or_default();
        assert_eq!(samples.len(), 5);
        assert!(
            samples
                .iter()
                .all(|s| s.status() == SampleStatus::Unsupported)
        );
    }

    #[test]
    fn a_closed_program_is_temporary() {
        // A porta 1 não tem servidor em um computador comum.
        let link = SensorLink::default();
        link.set(SensorRequest {
            source: SensorSource::LibreHardwareMonitor,
            port: 1,
            attempt: 0,
        });
        let mut collector = ExternalCollector::new(link);
        let samples = collector.sample().unwrap_or_default();
        let status = find(&samples, metric::CPU_TEMPERATURE).map(MetricSample::status);
        assert_eq!(status, Some(SampleStatus::TemporarilyUnavailable));
    }

    #[test]
    fn impossible_values_are_not_shown() {
        let readings = Readings {
            cpu_temperature: Some(sensor(Part::Cpu, Kind::Temperature, Some(52.0))),
            cpu_limit: None,
            cpu_voltage: None,
            others: vec![sensor(Part::Board, Kind::Temperature, Some(127.0))],
        };
        let samples = samples(readings, Source::LibreHardwareMonitor, &not_listed()).finish();
        let number = |metric| find(&samples, metric).and_then(MetricSample::number);
        assert_eq!(number(metric::CPU_TEMPERATURE), Some(52.0));
        assert_eq!(number(metric::CPU_VOLTAGE), None);
        let absent = find(&samples, metric::EXTERNAL_TEMPERATURE).map(MetricSample::status);
        assert_eq!(absent, Some(SampleStatus::SensorNotPresent));
        // Só faltam explicações para os tipos que não vieram.
        assert!(find(&samples, metric::BOARD_TEMPERATURES).is_none());
        assert!(find(&samples, metric::BOARD_FANS).is_some());
    }

    #[test]
    fn nothing_is_asked_before_the_window_appears() {
        let link = SensorLink::default();
        link.set(SensorRequest {
            source: SensorSource::PawnIo,
            ..Default::default()
        });
        let mut collector = ExternalCollector::new(link);
        let samples = collector.sample().unwrap_or_default();
        let status = find(&samples, metric::CPU_TEMPERATURE).map(MetricSample::status);
        assert_eq!(status, Some(SampleStatus::TemporarilyUnavailable));
        assert!(collector.helper.is_none());
    }

    #[test]
    fn the_processor_sample_names_each_core() {
        let core = |performance, celsius| crate::core::cpu_sensor::Core {
            performance: Some(performance),
            celsius,
        };
        let readings = processor(CpuSample {
            limit: Some(100.0),
            package: Some(61.0),
            volts: None,
            cores: vec![core(true, Some(60.0)), core(false, None)],
        });
        let samples = samples(readings, Source::PawnIo, &only_processor()).finish();
        let number = |metric| find(&samples, metric).and_then(MetricSample::number);
        assert_eq!(number(metric::CPU_TEMPERATURE), Some(61.0));
        assert_eq!(number(metric::CPU_TEMPERATURE_LIMIT), Some(100.0));
        let names = samples.iter().filter(|s| s.metric == metric::EXTERNAL_NAME);
        assert_eq!(names.count(), 2);
        let readings = samples
            .iter()
            .filter(|s| s.metric == metric::EXTERNAL_TEMPERATURE);
        let readings: Vec<_> = readings.map(MetricSample::number).collect();
        assert_eq!(readings, [Some(60.0), None]);
    }
}
