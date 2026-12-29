//! Sensores que o Windows não mostra, e a leitura do JSON que o
//! LibreHardwareMonitor publica no próprio computador.
//!
//! O conteúdo vem de outro programa: tudo é conferido e limitado aqui.

use std::collections::HashSet;

use serde_json::Value;

/// Limite de sensores aceitos, bem acima do que um computador tem.
const MAX_SENSORS: usize = 128;
const MAX_NAME: usize = 48;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Cpu,
    Board,
    Gpu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Temperature,
    Voltage,
    Fan,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sensor {
    /// Identificador estável, só com letras, números e hifens.
    pub id: String,
    pub part: Part,
    pub kind: Kind,
    pub name: String,
    /// Em °C, V ou RPM. `None` se o programa não tem o valor.
    pub value: Option<f64>,
}

/// O que interessa das leituras.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Readings {
    pub cpu_temperature: Option<Sensor>,
    /// Temperatura em que o processador reduz o clock.
    pub cpu_limit: Option<f64>,
    pub cpu_voltage: Option<Sensor>,
    pub others: Vec<Sensor>,
}

/// Leituras do processador que resumem o pacote, da melhor para a pior.
const PACKAGE: [&str; 4] = [
    "CPU Package",
    "Core (Tctl/Tdie)",
    "Core (Tdie)",
    "Core (Tctl)",
];

/// Valores derivados de outros da mesma lista, ou já lidos do driver de vídeo.
const REDUNDANT: [&str; 6] = [
    "Distance to TjMax",
    "Core Max",
    "Core Average",
    "CCDs Max",
    "CCDs Average",
    "GPU Core",
];

/// `None` quando o conteúdo não é do LibreHardwareMonitor.
pub fn parse(json: &[u8]) -> Option<Readings> {
    let root: Value = serde_json::from_slice(json).ok()?;
    root.get("Children")?.as_array()?;
    let mut sensors = Vec::new();
    collect(&root, None, &mut HashSet::new(), &mut sensors);

    let mut take = |part, kind, names: &[&str]| {
        let position = names.iter().find_map(|name| {
            let matches = |s: &Sensor| s.part == part && s.kind == kind && s.name == *name;
            sensors.iter().position(matches)
        })?;
        Some(sensors.remove(position))
    };
    let cpu_temperature = take(Part::Cpu, Kind::Temperature, &PACKAGE);
    // A placa-mãe mede a tensão; o processador só informa a que pediu.
    let cpu_voltage = take(Part::Board, Kind::Voltage, &["Vcore"])
        .or_else(|| take(Part::Cpu, Kind::Voltage, &["CPU Core", "Core (SVI2 TFN)"]));
    sensors.retain(|sensor| {
        let useful = sensor.part == Part::Board || sensor.kind == Kind::Temperature;
        useful && !REDUNDANT.iter().any(|name| sensor.name.contains(name))
    });
    Some(Readings {
        cpu_temperature,
        cpu_limit: None,
        cpu_voltage,
        others: sensors,
    })
}

fn collect(node: &Value, part: Option<Part>, seen: &mut HashSet<String>, out: &mut Vec<Sensor>) {
    let text = |key| node.get(key).and_then(Value::as_str);
    let part = text("HardwareId").and_then(part_of).or(part);
    if let Some(sensor) = sensor(node, part)
        && out.len() < MAX_SENSORS
        && seen.insert(sensor.id.clone())
    {
        out.push(sensor);
    }
    let children = node.get("Children").and_then(Value::as_array);
    for child in children.into_iter().flatten() {
        collect(child, part, seen, out);
    }
}

fn part_of(id: &str) -> Option<Part> {
    let starts = |prefixes: &[&str]| prefixes.iter().any(|prefix| id.starts_with(prefix));
    if starts(&["/intelcpu", "/amdcpu"]) {
        Some(Part::Cpu)
    } else if starts(&["/gpu"]) {
        Some(Part::Gpu)
    } else if starts(&["/motherboard", "/lpc"]) {
        Some(Part::Board)
    } else {
        None
    }
}

fn sensor(node: &Value, part: Option<Part>) -> Option<Sensor> {
    let text = |key| node.get(key).and_then(Value::as_str);
    let id = text("SensorId")?;
    let part = part_of(id).or(part)?;
    let kind = match text("Type")? {
        "Temperature" => Kind::Temperature,
        "Voltage" => Kind::Voltage,
        "Fan" => Kind::Fan,
        _ => return None,
    };
    let id = id.trim_matches('/').chars().take(80);
    let id = id.map(|c| if c.is_ascii_alphanumeric() { c } else { '-' });
    let name = text("Text")?.chars().filter(|c| !c.is_control());
    Some(Sensor {
        id: id.collect(),
        part,
        kind,
        name: name.take(MAX_NAME).collect::<String>().trim().to_owned(),
        value: number(node),
    })
}

/// O valor sem arredondar, se houver. O texto segue o idioma do Windows e a
/// unidade escolhida no programa, que pode ser Fahrenheit.
fn number(node: &Value) -> Option<f64> {
    let read = |key| match node.get(key)? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => from_text(text),
        _ => None,
    };
    let value = read("RawValue").or_else(|| read("Value"))?;
    value.is_finite().then_some(value)
}

fn from_text(text: &str) -> Option<f64> {
    let text = text.trim();
    let end = text.find(|c: char| !matches!(c, '0'..='9' | '-' | '+' | '.' | ','));
    let (digits, unit) = text.split_at(end.unwrap_or(text.len()));
    let value: f64 = digits.replace(',', ".").parse().ok()?;
    Some(if unit.trim() == "°F" {
        (value - 32.0) / 1.8
    } else {
        value
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn leaf(id: &str, kind: &str, name: &str, value: Value) -> Value {
        json!({"SensorId": id, "Type": kind, "Text": name, "Value": value, "Children": []})
    }

    fn sample() -> Value {
        let mut package = leaf(
            "/intelcpu/0/temperature/8",
            "Temperature",
            "CPU Package",
            json!("61,0 °C"),
        );
        package["RawValue"] = json!(61.25);
        json!({"id": 0, "Text": "Sensor", "Children": [{"Text": "PC", "Children": [
            {"Text": "Placa", "HardwareId": "/motherboard", "Children": [
                {"Text": "Nuvoton", "HardwareId": "/lpc/nct6798d/0", "Children": [
                    {"Text": "Voltages", "Children": [
                        leaf("/lpc/nct6798d/0/voltage/0", "Voltage", "Vcore", json!("1,248 V")),
                        leaf("/lpc/nct6798d/0/voltage/1", "Voltage", "+12V", json!("12.096 V")),
                    ]},
                    {"Text": "Fans", "Children": [
                        leaf("/lpc/nct6798d/0/fan/0", "Fan", "Fan #1", json!("0 RPM")),
                        leaf("/lpc/nct6798d/0/fan/0", "Fan", "Repetida", json!("5 RPM")),
                        leaf("/lpc/nct6798d/0/fan/1", "Fan", "Fan #2", json!("-")),
                    ]},
                ]},
            ]},
            {"Text": "Intel", "HardwareId": "/intelcpu/0", "Children": [
                leaf("/intelcpu/0/temperature/0", "Temperature", "P-Core #1", json!("131,0 °F")),
                leaf("/intelcpu/0/temperature/1", "Temperature", "P-Core #1 Distance to TjMax", json!("40 °C")),
                leaf("/intelcpu/0/voltage/0", "Voltage", "CPU Core", json!("1,3 V")),
                leaf("/intelcpu/0/load/0", "Load", "CPU Total", json!("10 %")),
                package,
            ]},
            {"Text": "Disco", "HardwareId": "/nvme/0", "Children": [
                leaf("/nvme/0/temperature/0", "Temperature", "Temperature", json!("40 °C")),
            ]},
        ]}]})
    }

    fn readings() -> Readings {
        parse(sample().to_string().as_bytes()).unwrap_or_default()
    }

    #[test]
    fn package_and_vcore_are_recognized() {
        let readings = readings();
        let value = |sensor: Option<Sensor>| sensor.and_then(|s| s.value);
        assert_eq!(value(readings.cpu_temperature), Some(61.25));
        assert_eq!(value(readings.cpu_voltage), Some(1.248));
    }

    #[test]
    fn only_useful_sensors_are_listed() {
        let readings = readings();
        let list: Vec<_> = readings
            .others
            .iter()
            .map(|s| (&*s.name, s.value))
            .collect();
        assert_eq!(
            list[..3],
            [
                ("+12V", Some(12.096)),
                ("Fan #1", Some(0.0)),
                ("Fan #2", None)
            ]
        );
        assert_eq!(list.len(), 4);
        assert_eq!(list[3].0, "P-Core #1");
        assert!(list[3].1.is_some_and(|value| (value - 55.0).abs() < 0.001));
        assert_eq!(readings.others[1].id, "lpc-nct6798d-0-fan-0");
    }

    #[test]
    fn other_content_is_refused() {
        assert_eq!(parse(b"<html></html>"), None);
        assert_eq!(parse(b"{\"a\": 1}"), None);
    }

    #[test]
    fn text_that_is_not_a_number_has_no_value() {
        for text in ["-", "", "NaN", "Infinity", "1.2.3 V"] {
            assert_eq!(from_text(text), None, "{text}");
        }
    }
}
