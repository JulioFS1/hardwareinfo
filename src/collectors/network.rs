//! Adaptadores de rede e taxas de tráfego desta máquina.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use super::{Collector, CollectorInfo, SampleResult, WARM_UP, batch::Batch};
use crate::{
    core::{
        error::CollectorError,
        hardware::{Field, provided},
        metrics::{DeviceId, MetricSample, Origin, Source, Unit, metric},
        telemetry::NetworkAdapter,
    },
    platform,
};

/// Total de bytes de uma interface em um instante.
#[derive(Debug, Clone, Copy)]
struct Reading {
    at: Instant,
    received: u64,
    sent: u64,
}

/// Bytes por segundo recebidos e enviados.
type Rates = (f64, f64);

#[derive(Default)]
pub struct NetworkCollector {
    previous: HashMap<u32, Reading>,
}

impl NetworkCollector {
    fn read(&mut self) -> Field<Vec<(NetworkAdapter, Option<Rates>)>> {
        let adapters = platform::network()?;
        let at = Instant::now();
        let mut current = HashMap::new();
        let readings = adapters
            .into_iter()
            .map(|adapter| {
                let now = Reading {
                    at,
                    received: adapter.received,
                    sent: adapter.sent,
                };
                current.insert(adapter.index, now);
                let before = self.previous.get(&adapter.index);
                let rates = before.and_then(|before| rates(*before, now));
                (adapter, rates)
            })
            .collect();
        self.previous = current;
        Ok(readings)
    }
}

/// Taxas entre duas leituras, ou `None` se os contadores
/// voltaram a zero, o que acontece quando o adaptador reinicia.
fn rates(before: Reading, now: Reading) -> Option<Rates> {
    let seconds = now.at.duration_since(before.at).as_secs_f64();
    let received = now.received.checked_sub(before.received)?;
    let sent = now.sent.checked_sub(before.sent)?;
    (seconds > 0.0).then_some((received as f64 / seconds, sent as f64 / seconds))
}

impl Collector for NetworkCollector {
    fn info(&self) -> CollectorInfo {
        CollectorInfo::every("network", "Rede", Duration::from_secs(1))
    }

    fn detect(&mut self) -> Result<(), CollectorError> {
        self.read()?;
        std::thread::sleep(WARM_UP);
        Ok(())
    }

    fn sample(&mut self) -> SampleResult {
        let readings = self.read()?.into_iter();
        Ok(readings.flat_map(|(a, rates)| samples(a, rates)).collect())
    }
}

fn samples(adapter: NetworkAdapter, rates: Option<Rates>) -> Vec<MetricSample> {
    let device = DeviceId::numbered("net", adapter.index);
    let list = |items: Vec<String>| (!items.is_empty()).then(|| items.join("\n"));
    let rates = rates.ok_or_else(|| CollectorError::Temporary("aguardando outra leitura".into()));
    // Um link é usado nos dois sentidos ao mesmo tempo: vale o mais ocupado.
    let usage = rates.clone().and_then(|(received, sent)| {
        let percent = |rate: f64, bits: u64| rate * 8.0 / bits as f64 * 100.0;
        let speeds = adapter.receive_speed.zip(adapter.transmit_speed);
        let usage = speeds.map(|(down, up)| percent(received, down).max(percent(sent, up)));
        provided(usage.map(|percent| percent.min(100.0)))
    });
    let speed = |bits: Option<u64>| {
        let missing = || CollectorError::Unsupported("sem link ativo".into());
        bits.map(|bits| bits as f64).ok_or_else(missing)
    };
    let mut out = Batch::new(device, Source::OperatingSystem);
    out.text(metric::NET_NAME, Ok(adapter.name))
        .text(metric::NET_DESCRIPTION, Ok(adapter.description))
        .text(metric::NET_KIND, Ok(adapter.kind))
        .text(
            metric::NET_STATE,
            Ok(if adapter.connected {
                "Conectado"
            } else {
                "Desconectado"
            }),
        )
        .optional(metric::NET_MAC, adapter.mac)
        .optional(metric::NET_IPV4, list(adapter.ipv4))
        .optional(metric::NET_IPV6, list(adapter.ipv6))
        .optional(metric::NET_GATEWAY, list(adapter.gateways))
        .optional(metric::NET_DNS, list(adapter.dns))
        .number(
            metric::NET_DOWN_SPEED,
            Unit::BitsPerSecond,
            speed(adapter.receive_speed),
        )
        .number(
            metric::NET_UP_SPEED,
            Unit::BitsPerSecond,
            speed(adapter.transmit_speed),
        )
        .from(Source::OperatingSystem, Origin::Measured)
        .bytes(metric::NET_RECEIVED, Ok(adapter.received))
        .bytes(metric::NET_SENT, Ok(adapter.sent))
        .from(Source::OperatingSystem, Origin::Calculated)
        .number(
            metric::NET_DOWN,
            Unit::BytesPerSecond,
            rates.clone().map(|(received, _)| received),
        )
        .number(
            metric::NET_UP,
            Unit::BytesPerSecond,
            rates.map(|(_, sent)| sent),
        )
        .number(metric::NET_USAGE, Unit::Percent, usage);
    out.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_need_time_and_survive_a_counter_reset() {
        let start = Instant::now();
        let reading = |seconds, received, sent| Reading {
            at: start + Duration::from_secs(seconds),
            received,
            sent,
        };
        let first = reading(0, 1_000, 500);
        assert_eq!(rates(first, reading(2, 5_000, 500)), Some((2_000.0, 0.0)));
        assert_eq!(rates(first, reading(2, 10, 0)), None);
        assert_eq!(rates(first, first), None);
    }

    #[test]
    fn usage_follows_the_busiest_direction_and_needs_a_link() {
        let mut adapter = NetworkAdapter {
            receive_speed: Some(100_000_000),
            transmit_speed: Some(100_000_000),
            ..NetworkAdapter::default()
        };
        let usage = |adapter: &NetworkAdapter| {
            let samples = samples(adapter.clone(), Some((1_250_000.0, 6_250_000.0)));
            let usage = samples.iter().find(|s| s.metric == metric::NET_USAGE);
            usage.unwrap().number()
        };
        assert_eq!(usage(&adapter), Some(50.0));
        adapter.receive_speed = None;
        assert_eq!(usage(&adapter), None);
    }
}
