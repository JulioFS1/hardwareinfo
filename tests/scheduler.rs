//! O agendador com coletores simulados: isolamento, recuperação e pausa.

use std::{
    collections::HashMap,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use hardware_monitor::{
    collectors::{Collector, CollectorInfo, SampleResult},
    core::{
        error::CollectorError,
        metrics::{DeviceId, MetricSample, Origin, Source, Unit, metric},
    },
    monitoring::scheduler::{Event, Health, Monitor},
};

const TICK: Duration = Duration::from_millis(10);

struct Fake {
    id: &'static str,
    calls: u32,
    behaviour: fn(u32) -> SampleResult,
}

fn fake(id: &'static str, behaviour: fn(u32) -> SampleResult) -> Box<dyn Collector> {
    Box::new(Fake {
        id,
        calls: 0,
        behaviour,
    })
}

impl Collector for Fake {
    fn info(&self) -> CollectorInfo {
        CollectorInfo {
            id: self.id,
            name: self.id,
            min_interval: TICK,
            default_interval: Some(TICK),
        }
    }
    fn sample(&mut self) -> SampleResult {
        self.calls += 1;
        (self.behaviour)(self.calls)
    }
}

fn reading() -> SampleResult {
    Ok(vec![MetricSample::new(
        DeviceId::CPU,
        metric::CPU_USAGE,
        Unit::Percent,
        Source::OperatingSystem,
        Origin::Measured,
        1.0,
    )])
}

fn start(collectors: Vec<Box<dyn Collector>>) -> Monitor {
    Monitor::start(collectors, &HashMap::new(), Arc::new(|| {}))
}

/// Junta eventos até `done` aceitar o conjunto, ou falha depois de 3 s.
fn collect_until(monitor: &Monitor, done: impl Fn(&[Event]) -> bool) -> Vec<Event> {
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut events = Vec::new();
    while !done(&events) {
        assert!(Instant::now() < deadline, "prazo esgotado: {events:?}");
        events.extend(monitor.try_events());
        thread::sleep(Duration::from_millis(2));
    }
    events
}

fn samples(events: &[Event]) -> usize {
    let is_sample = |e: &&Event| matches!(e, Event::Samples(..));
    events.iter().filter(is_sample).count()
}

fn has_health(events: &[Event], id: &str, test: fn(&Health) -> bool) -> bool {
    events
        .iter()
        .any(|e| matches!(e, Event::Health(i, h) if *i == id && test(h)))
}

#[test]
fn a_panicking_collector_does_not_stop_the_others() {
    let monitor = start(vec![
        fake("quebrado", |_| panic!("defeito proposital")),
        fake("bom", |_| reading()),
    ]);
    let events = collect_until(&monitor, |e| {
        samples(e) >= 5 && has_health(e, "quebrado", |h| matches!(h, Health::Stopped(_)))
    });
    assert!(has_health(&events, "bom", |h| *h == Health::Running));
}

#[test]
fn a_failing_collector_recovers() {
    let monitor = start(vec![fake("instavel", |call| {
        if call <= 2 {
            Err(CollectorError::Temporary("ocupado".into()))
        } else {
            reading()
        }
    })]);
    let events = collect_until(&monitor, |e| samples(e) >= 2);
    let failing = |h: &Health| matches!(h, Health::Failing(_));
    assert!(has_health(&events, "instavel", failing));
    assert!(has_health(&events, "instavel", |h| *h == Health::Running));
}

#[test]
fn pausing_stops_collection_and_resuming_restarts_it() {
    let monitor = start(vec![fake("bom", |_| reading())]);
    collect_until(&monitor, |e| samples(e) >= 2);
    monitor.set_paused(true);
    thread::sleep(Duration::from_millis(60));
    monitor.try_events().count();
    thread::sleep(Duration::from_millis(100));
    assert_eq!(monitor.try_events().count(), 0);
    monitor.set_paused(false);
    collect_until(&monitor, |e| samples(e) >= 2);
}

#[test]
fn shutdown_is_prompt_even_while_paused_and_bounded_when_stuck() {
    let monitor = start(vec![fake("bom", |_| reading())]);
    monitor.set_paused(true);
    let begin = Instant::now();
    drop(monitor);
    assert!(begin.elapsed() < Duration::from_secs(1));

    let stuck = start(vec![fake("preso", |_| {
        thread::sleep(Duration::from_secs(20));
        reading()
    })]);
    thread::sleep(Duration::from_millis(50));
    let begin = Instant::now();
    drop(stuck);
    assert!(begin.elapsed() < Duration::from_secs(4));
}

/// Coletor que só tem inventário.
struct Fixed(SampleResult);

impl Collector for Fixed {
    fn info(&self) -> CollectorInfo {
        CollectorInfo {
            id: "fixo",
            name: "fixo",
            min_interval: TICK,
            default_interval: None,
        }
    }
    fn inventory(&mut self) -> SampleResult {
        self.0.clone()
    }
}

#[test]
fn inventory_only_collectors_report_once_and_finish() {
    let monitor = start(vec![Box::new(Fixed(reading()))]);
    let events = collect_until(&monitor, |e| {
        has_health(e, "fixo", |h| *h == Health::Running)
    });
    let inventories = events.iter().filter(|e| matches!(e, Event::Inventory(_)));
    assert_eq!(inventories.count(), 1);
    thread::sleep(TICK * 5);
    assert_eq!(monitor.try_events().count(), 0);

    let error = CollectorError::Query("sem resposta".into());
    let monitor = start(vec![Box::new(Fixed(Err(error)))]);
    collect_until(&monitor, |e| {
        has_health(e, "fixo", |h| matches!(h, Health::Stopped(_)))
    });
}
