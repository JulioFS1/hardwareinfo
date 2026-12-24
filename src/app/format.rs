//! Apresentação de valores em português do Brasil.

use crate::core::metrics::{MetricSample, Outcome, Unit, Value};

pub fn decimal(value: f64, places: usize) -> String {
    format!("{value:.places$}").replace('.', ",")
}

/// Quantidade com separador de milhar: 1.234.567.
pub fn count(value: u64) -> String {
    let digits = value.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push('.');
        }
        text.push(digit);
    }
    text
}

pub fn bytes(value: f64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut scaled = value;
    let mut unit = 0;
    while scaled >= 1024.0 && unit < UNITS.len() - 1 {
        scaled /= 1024.0;
        unit += 1;
    }
    let places = usize::from(unit > 0);
    format!("{} {}", decimal(scaled, places), UNITS[unit])
}

/// Prefixos decimais: 5,2 GB/s, 830 kB/s.
fn scaled(value: f64, unit: &str) -> String {
    let steps = [(1e9, "G"), (1e6, "M"), (1e3, "k")];
    match steps.iter().find(|(step, _)| value.abs() >= *step) {
        Some((step, prefix)) => format!("{} {prefix}{unit}", decimal(value / step, 1)),
        None => format!("{} {unit}", decimal(value, 0)),
    }
}

pub fn duration(seconds: f64) -> String {
    let total = seconds as u64;
    let (days, hours, minutes) = (total / 86_400, total / 3_600 % 24, total / 60 % 60);
    match (days, hours) {
        (0, 0) => format!("{minutes} min"),
        (0, _) => format!("{hours} h {minutes:02} min"),
        _ => format!("{days} d {hours} h {minutes:02} min"),
    }
}

pub fn number(value: f64, unit: Unit) -> String {
    match unit {
        Unit::None | Unit::Count => decimal(value, 0),
        Unit::Percent => format!("{} %", decimal(value, 1)),
        Unit::Bytes => bytes(value),
        Unit::Seconds => duration(value),
        Unit::Megahertz => format!("{} MHz", decimal(value, 0)),
        Unit::Celsius => format!("{} °C", decimal(value, 0)),
        Unit::Volt => format!("{} V", decimal(value, 3)),
        Unit::Watt => format!("{} W", decimal(value, 1)),
        Unit::MegatransfersPerSecond => format!("{} MT/s", decimal(value, 0)),
        // Taxas seguem a convenção decimal dos fabricantes.
        Unit::BytesPerSecond => scaled(value, "B/s"),
        Unit::BitsPerSecond => scaled(value, "bps"),
        Unit::WattHour => format!("{} Wh", decimal(value, 1)),
        Unit::Hours => format!("{} h", decimal(value, 0)),
        Unit::Bits => format!("{} bits", decimal(value, 0)),
        Unit::Rpm => format!("{} RPM", decimal(value, 0)),
    }
}

/// Texto do valor ou, na falta dele, `None`.
pub fn sample(sample: &MetricSample) -> Option<String> {
    match sample.outcome() {
        Outcome::Value(Value::Number(n)) => Some(number(*n, sample.unit)),
        Outcome::Value(Value::Text(text)) => Some(text.clone()),
        Outcome::Missing { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_use_brazilian_conventions() {
        assert_eq!(number(12.34, Unit::Percent), "12,3 %");
        assert_eq!(bytes(16.0 * 1024f64.powi(3)), "16,0 GiB");
        assert_eq!(bytes(512.0), "512 B");
        assert_eq!(number(41.6e9, Unit::BytesPerSecond), "41,6 GB/s");
        assert_eq!(number(2.5e9, Unit::BitsPerSecond), "2,5 Gbps");
        assert_eq!(number(812.0, Unit::BytesPerSecond), "812 B/s");
        assert_eq!(
            (count(999), count(1_234_567)),
            ("999".into(), "1.234.567".into())
        );
        assert_eq!(duration(59.0), "0 min");
        assert_eq!(duration(3_900.0), "1 h 05 min");
        assert_eq!(duration(90_000.0), "1 d 1 h 00 min");
    }
}
