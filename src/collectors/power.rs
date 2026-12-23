//! Fonte de energia e baterias.

use std::time::Duration;

use super::{Collector, CollectorInfo, SampleResult, batch::Batch};
use crate::{
    core::{
        hardware::{Field, provided},
        metrics::{DeviceId, Origin, Source, Unit, metric},
        telemetry::Battery,
    },
    platform,
};

pub struct PowerCollector;

impl Collector for PowerCollector {
    fn info(&self) -> CollectorInfo {
        CollectorInfo::every("power", "Energia", Duration::from_secs(5))
    }

    fn sample(&mut self) -> SampleResult {
        let state = platform::power_state()?;
        let mut out = Batch::new(DeviceId::POWER, Source::OperatingSystem);
        out.text(
            metric::POWER_SOURCE,
            state.on_ac.map(|ac| if ac { "Tomada" } else { "Bateria" }),
        )
        .number(
            metric::BATTERY_COUNT,
            Unit::Count,
            state
                .batteries
                .as_ref()
                .map(|list| list.len() as f64)
                .map_err(Clone::clone),
        );
        for (index, battery) in state.batteries.into_iter().flatten().enumerate() {
            out.device(DeviceId::numbered("battery", index));
            describe(&mut out, battery);
        }
        Ok(out.finish())
    }
}

/// Parte da capacidade de projeto já perdida, em percentual.
fn wear(full: &Field<f64>, design: &Field<f64>) -> Field<f64> {
    let (full, design) = (full.clone()?, design.clone()?);
    // Uma bateria nova pode carregar um pouco além do projeto.
    provided((design > 0.0).then(|| (100.0 - full / design * 100.0).max(0.0)))
}

/// Horas até esvaziar, ou até encher se estiver carregando.
fn hours_left(battery: &Battery) -> Field<f64> {
    let (rate, remaining) = (battery.rate.clone()?, battery.remaining.clone()?);
    let energy = if rate > 0.0 {
        (battery.full.clone()? - remaining).max(0.0)
    } else {
        remaining
    };
    provided((rate != 0.0).then(|| energy / rate.abs()))
}

fn describe(out: &mut Batch, battery: Battery) {
    let wear = wear(&battery.full, &battery.design);
    let seconds = hours_left(&battery).map(|hours| hours * 3_600.0);
    let source = Source::OperatingSystem;
    out.from(source, Origin::Detected)
        .text(metric::BATTERY_STATE, Ok(battery.state))
        .number(metric::BATTERY_CYCLES, Unit::Count, battery.cycles)
        .from(source, Origin::Advertised)
        .number(metric::BATTERY_DESIGN, Unit::WattHour, battery.design)
        .from(source, Origin::Measured)
        .number(metric::BATTERY_FULL, Unit::WattHour, battery.full)
        .number(metric::BATTERY_REMAINING, Unit::WattHour, battery.remaining)
        .number(metric::BATTERY_RATE, Unit::Watt, battery.rate)
        .number(metric::BATTERY_VOLTAGE, Unit::Volt, battery.volts)
        .number(metric::BATTERY_TEMPERATURE, Unit::Celsius, battery.celsius)
        .from(source, Origin::Calculated)
        .number(metric::BATTERY_CHARGE, Unit::Percent, battery.charge)
        .from(source, Origin::Estimated)
        .number(metric::BATTERY_WEAR, Unit::Percent, wear)
        .number(metric::BATTERY_TIME, Unit::Seconds, seconds);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn battery(rate: f64) -> Battery {
        Battery {
            charge: Ok(50.0),
            remaining: Ok(20.0),
            full: Ok(40.0),
            design: Ok(50.0),
            rate: Ok(rate),
            volts: provided(None),
            cycles: provided(None),
            celsius: provided(None),
            state: "",
        }
    }

    #[test]
    fn wear_and_time_come_from_the_capacities() {
        let discharging = battery(-10.0);
        let wear = wear(&discharging.full, &discharging.design).unwrap();
        assert!((wear - 20.0).abs() < 1e-9);
        assert_eq!(hours_left(&discharging), Ok(2.0));
        assert_eq!(hours_left(&battery(40.0)), Ok(0.5));
        assert!(hours_left(&battery(0.0)).is_err());
    }
}
