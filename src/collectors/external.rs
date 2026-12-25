//! Sensores que só um driver de kernel lê, pelo LibreHardwareMonitor. Desligado
//! por padrão; o aplicativo só consulta o que o programa publica neste
//! computador.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU16, Ordering},
    },
    time::{Duration, Instant},
};

use super::{Collector, CollectorInfo, SampleResult, batch::Batch};
use crate::{
    core::{
        error::CollectorError,
        external::{self, Kind, Part, Readings, Sensor},
        hardware::Field,
        metrics::{DeviceId, Origin, Source, Unit, metric},
    },
    platform::local_http,
};

/// Porta do servidor do LibreHardwareMonitor. Zero desliga a leitura.
pub type ExternalPort = Arc<AtomicU16>;

/// Início do identificador dos sensores que não têm um lugar próprio.
pub const PREFIX: &str = "external-";

/// Nome do componente dos sensores da placa-mãe.
pub const BOARD_PART: &str = "Placa-mãe";

/// Espera depois de uma falha, enquanto o programa estiver fechado.
const RETRY: Duration = Duration::from_secs(10);

pub struct ExternalCollector {
    port: ExternalPort,
    failed: Option<Failure>,
}

struct Failure {
    port: u16,
    at: Instant,
    error: CollectorError,
}

impl ExternalCollector {
    pub fn new(port: ExternalPort) -> Self {
        Self { port, failed: None }
    }

    fn read(&mut self, port: u16) -> Field<Readings> {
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
}

impl Collector for ExternalCollector {
    fn info(&self) -> CollectorInfo {
        let interval = Duration::from_secs(2);
        CollectorInfo::every("external", "LibreHardwareMonitor", interval)
    }

    fn sample(&mut self) -> SampleResult {
        // A falta do programa é um estado da leitura, e não uma falha da coleta.
        let samples = match self.port.load(Ordering::Relaxed) {
            0 => missing(Source::OperatingSystem, &needs_driver()),
            port => match self.read(port) {
                Ok(readings) => samples(readings),
                Err(error) => missing(Source::LibreHardwareMonitor, &error),
            },
        };
        Ok(samples.finish())
    }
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
    let detail = "o Windows só dá acesso a este sensor por driver de kernel. Em Configurações, é possível ler do LibreHardwareMonitor";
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

fn samples(readings: Readings) -> Batch {
    let source = Source::LibreHardwareMonitor;
    let absent = || {
        let detail = "o LibreHardwareMonitor não mostra este sensor; ele precisa ser aberto como administrador";
        CollectorError::Temporary(detail.into())
    };
    let main = |sensor: Option<Sensor>| value(&sensor.ok_or_else(absent)?);
    let mut out = Batch::new(DeviceId::CPU, source);
    out.from(source, Origin::Measured)
        .number(
            metric::CPU_TEMPERATURE,
            Unit::Celsius,
            main(readings.cpu_temperature),
        )
        .number(metric::CPU_VOLTAGE, Unit::Volt, main(readings.cpu_voltage))
        .device(DeviceId::BOARD);
    for (kind, metric) in SUMMARIES {
        let is_kind = |s: &Sensor| s.part == Part::Board && s.kind == kind;
        if !readings.others.iter().any(is_kind) {
            out.text::<&str>(metric, Err(absent()));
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
        let mut collector = ExternalCollector::new(ExternalPort::default());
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
        let mut collector = ExternalCollector::new(Arc::new(AtomicU16::new(1)));
        let samples = collector.sample().unwrap_or_default();
        let status = find(&samples, metric::CPU_TEMPERATURE).map(MetricSample::status);
        assert_eq!(status, Some(SampleStatus::TemporarilyUnavailable));
    }

    #[test]
    fn impossible_values_are_not_shown() {
        let readings = Readings {
            cpu_temperature: Some(sensor(Part::Cpu, Kind::Temperature, Some(52.0))),
            cpu_voltage: None,
            others: vec![sensor(Part::Board, Kind::Temperature, Some(127.0))],
        };
        let samples = samples(readings).finish();
        let number = |metric| find(&samples, metric).and_then(MetricSample::number);
        assert_eq!(number(metric::CPU_TEMPERATURE), Some(52.0));
        assert_eq!(number(metric::CPU_VOLTAGE), None);
        let absent = find(&samples, metric::EXTERNAL_TEMPERATURE).map(MetricSample::status);
        assert_eq!(absent, Some(SampleStatus::SensorNotPresent));
        // Só faltam explicações para os tipos que não vieram.
        assert!(find(&samples, metric::BOARD_TEMPERATURES).is_none());
        assert!(find(&samples, metric::BOARD_FANS).is_some());
    }
}
