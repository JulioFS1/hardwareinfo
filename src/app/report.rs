//! Relatórios técnicos: conteúdo escolhido pelo usuário, em JSON, CSV ou HTML.

use std::fmt::Write;

use chrono::{DateTime, Local, Utc};
use serde::Serialize;

use super::{format, labels, sensors, watch};
use crate::{
    core::{
        devices::{Category, Device, Inventory},
        fingerprint::Fingerprint,
        metrics::{DeviceId, Metric, MetricSample, Outcome, SampleStatus, Unit, metric},
    },
    monitoring::{
        archive::History,
        history::{MetricStore, Point, Stats},
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    System,
    Cpu,
    Memory,
    Gpu,
    Board,
    Storage,
    Network,
    Power,
    Sensors,
    Devices,
    Fingerprint,
    History,
}

impl Part {
    pub const ALL: [Self; 12] = [
        Self::System,
        Self::Cpu,
        Self::Memory,
        Self::Gpu,
        Self::Board,
        Self::Storage,
        Self::Network,
        Self::Power,
        Self::Sensors,
        Self::Devices,
        Self::Fingerprint,
        Self::History,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "Sistema",
            Self::Cpu => "Processador",
            Self::Memory => "Memória",
            Self::Gpu => "Placa de vídeo",
            Self::Board => "Placa-mãe",
            Self::Storage => "Armazenamento",
            Self::Network => "Rede",
            Self::Power => "Energia",
            Self::Sensors => "Sensores",
            Self::Devices => "Dispositivos",
            Self::Fingerprint => "Assinatura",
            Self::History => "Histórico",
        }
    }

    /// Começo do identificador dos componentes desta parte.
    fn prefixes(self) -> &'static [&'static str] {
        match self {
            Self::System => &["system"],
            Self::Cpu => &["cpu"],
            Self::Memory => &["memory"],
            Self::Gpu => &["gpu"],
            Self::Board => &["board"],
            Self::Storage => &["storage"],
            Self::Network => &["net"],
            Self::Power => &["power", "battery"],
            Self::Sensors | Self::Devices | Self::Fingerprint | Self::History => &[],
        }
    }
}

/// Relatórios prontos da especificação. Escolher um marca as partes dele.
pub const PRESETS: &[(&str, &[Part])] = &[
    (
        "Geral",
        &[
            Part::System,
            Part::Cpu,
            Part::Memory,
            Part::Gpu,
            Part::Board,
            Part::Storage,
        ],
    ),
    ("Completo", &Part::ALL),
    ("CPU", &[Part::Cpu]),
    ("GPU", &[Part::Gpu]),
    ("Memória", &[Part::Memory]),
    ("Armazenamento", &[Part::Storage]),
    ("Sensores", &[Part::Sensors]),
    ("Dispositivos", &[Part::Devices]),
    ("Histórico", &[Part::History]),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Html,
    Csv,
    Json,
}

impl Format {
    pub const ALL: [Self; 3] = [Self::Html, Self::Csv, Self::Json];

    pub fn label(self) -> &'static str {
        match self {
            Self::Html => "HTML",
            Self::Csv => "CSV",
            Self::Json => "JSON",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }
}

/// Linha de uma seção: um dado de um componente.
#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub component: String,
    pub item: String,
    /// Texto como aparece no aplicativo, ou o motivo de não haver valor.
    pub value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<f64>,
    pub unit: Unit,
    pub status: SampleStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stats: Option<Stats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<&'static str>,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Section {
    pub part: Part,
    pub title: &'static str,
    pub rows: Vec<Row>,
}

/// Indicador no período escolhido.
#[derive(Debug, Clone, Serialize)]
pub struct Trend {
    pub component: String,
    pub item: String,
    pub unit: Unit,
    pub stats: Stats,
    pub points: Vec<Point>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub generated_at: DateTime<Utc>,
    pub app_version: &'static str,
    /// Sem nomes escolhidos pelo usuário nem identificadores únicos.
    pub sanitized: bool,
    pub sections: Vec<Section>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<Trend>,
}

/// Dados de que um relatório é feito.
pub struct Contents<'a> {
    pub store: &'a MetricStore,
    pub inventory: Option<&'a Inventory>,
    pub fingerprint: Option<&'a Fingerprint>,
    pub history: Option<&'a History>,
}

impl Report {
    pub fn new(contents: &Contents<'_>, parts: &[Part], sanitized: bool) -> Self {
        let parts = Part::ALL.into_iter().filter(|part| parts.contains(part));
        let sections = parts.filter_map(|part| {
            let rows = match part {
                Part::History => return None,
                Part::Sensors => sensor_rows(contents.store, sanitized),
                Part::Devices => {
                    let devices = contents.inventory.map(Inventory::devices);
                    device_rows(devices.unwrap_or_default(), sanitized)
                }
                Part::Fingerprint => contents
                    .fingerprint
                    .map(fingerprint_rows)
                    .unwrap_or_default(),
                _ => metric_rows(contents.store, part, sanitized),
            };
            Some(Section {
                part,
                title: part.label(),
                rows,
            })
        });
        Self {
            generated_at: Utc::now(),
            app_version: env!("CARGO_PKG_VERSION"),
            sanitized,
            sections: sections.collect(),
            history: contents.history.map(trends).unwrap_or_default(),
        }
    }

    pub fn write(&self, format: Format) -> Result<String, String> {
        match format {
            Format::Json => serde_json::to_string_pretty(self).map_err(|error| error.to_string()),
            Format::Csv => Ok(self.csv()),
            Format::Html => Ok(self.html()),
        }
    }
}

/// Nome de um componente. No relatório sem identificadores, os que o usuário
/// escolheu dão lugar a uma descrição.
fn component(store: &MetricStore, device: &DeviceId, sanitized: bool) -> String {
    let text = |metric| store.latest(device, metric).and_then(format::sample);
    if *device == DeviceId::SYSTEM {
        return "Sistema".into();
    }
    if *device == DeviceId::POWER {
        return "Alimentação".into();
    }
    if let Some(name) = text(metric::MODULE_LOCATOR) {
        return format!("Memória, {name}");
    }
    if let Some((drive, letter)) = device.0.split_once('/')
        && drive.starts_with("storage")
    {
        return format!("Volume {letter}:");
    }
    if let Some((_, thread)) = device.0.split_once("/thread") {
        return format!("Processador, thread {thread}");
    }
    if sanitized && let Some(name) = text(metric::NET_DESCRIPTION) {
        return name;
    }
    watch::device_name(store, device)
}

fn row(store: &MetricStore, sample: &MetricSample, item: &str, sanitized: bool) -> Row {
    let value = match sample.outcome() {
        Outcome::Value(_) => format::sample(sample).unwrap_or_default(),
        Outcome::Missing { status, .. } => status.label().into(),
    };
    Row {
        component: component(store, &sample.device, sanitized),
        item: item.into(),
        value,
        number: sample.number(),
        unit: sample.unit,
        status: sample.status(),
        stats: None,
        origin: Some(sample.origin.label()),
        source: Some(sample.source.label()),
        at: sample.timestamp,
    }
}

fn metric_rows(store: &MetricStore, part: Part, sanitized: bool) -> Vec<Row> {
    let samples = store.snapshot().into_iter();
    let samples = samples.filter(|sample| {
        let belongs = part
            .prefixes()
            .iter()
            .any(|p| sample.device.0.starts_with(p));
        belongs && is_included(sample.metric, sanitized)
    });
    let rows = samples.map(|s| row(store, s, labels::of(s.metric.0), sanitized));
    rows.collect()
}

/// O uso de cada aplicativo nunca entra: revela o que a pessoa faz.
fn is_included(metric: Metric, sanitized: bool) -> bool {
    !metric.is_per_app() && !(sanitized && metric.is_sensitive())
}

fn sensor_rows(store: &MetricStore, sanitized: bool) -> Vec<Row> {
    let sensors = sensors::all(store).into_iter();
    let rows = sensors.filter_map(|sensor| {
        let sample = store.latest(&sensor.device, sensor.metric)?;
        let mut row = row(store, sample, sensor.label, sanitized);
        row.stats = store.stats(&sensor.device, sensor.metric);
        Some(row)
    });
    rows.collect()
}

fn device_rows(devices: &[Device], sanitized: bool) -> Vec<Row> {
    let at = Utc::now();
    let mut rows = Vec::new();
    for device in devices.iter().filter(|d| d.present && !d.is_software()) {
        // O nome amigável pode ter sido escolhido pela pessoa, como em um
        // telefone ou fone. O modelo vem do driver.
        let name = match (sanitized, device.category()) {
            (true, Category::Bluetooth) => "Dispositivo Bluetooth",
            (true, _) => device.model.as_deref().unwrap_or("Sem descrição"),
            (false, _) => device.title(),
        };
        let mut add = |item: &str, value: Option<&str>| {
            let Some(value) = value.filter(|value| !value.is_empty()) else {
                return;
            };
            rows.push(Row {
                component: name.into(),
                item: item.into(),
                value: value.into(),
                number: None,
                unit: Unit::None,
                status: SampleStatus::Available,
                stats: None,
                origin: None,
                source: Some("Windows"),
                at,
            });
        };
        add("Categoria", Some(device.category().label()));
        add("Estado", Some(device.state().label()));
        add("Problema", device.problem().as_deref());
        add("Fabricante", device.manufacturer.as_deref());
        add("Barramento", Some(device.bus()));
        add("Versão do driver", device.driver.version.as_deref());
        add("Data do driver", device.driver.date.as_deref());
        if !(sanitized && device.are_hardware_ids_private()) {
            let id = device.hardware_ids.first();
            add("Identificador de hardware", id.map(String::as_str));
        }
        if !sanitized {
            add("Identificador da unidade", Some(&device.id));
        }
    }
    rows
}

fn fingerprint_rows(fingerprint: &Fingerprint) -> Vec<Row> {
    let row = |component: &str, item: &str, value: &str| Row {
        component: component.into(),
        item: item.into(),
        value: value.into(),
        number: None,
        unit: Unit::None,
        status: SampleStatus::Available,
        stats: None,
        origin: Some("Calculado"),
        source: None,
        at: fingerprint.created_at,
    };
    let mut rows = vec![row("Computador", "SHA-256", &fingerprint.sha256)];
    for kind in &fingerprint.unread {
        rows.push(row(kind.label(), "Leitura", "Não foi possível ler agora"));
    }
    let components = fingerprint.components.iter();
    rows.extend(components.map(|c| row(c.kind.label(), "Identificação", &c.name)));
    rows
}

fn trends(history: &History) -> Vec<Trend> {
    let series = history.series.iter();
    let trends = series.map(|series| Trend {
        component: series.key.name.clone(),
        item: labels::of(&series.key.metric).to_owned(),
        unit: series.unit,
        stats: series.stats,
        points: series.points.iter().copied().collect(),
    });
    trends.collect()
}

fn local(at: DateTime<Utc>) -> String {
    let at = at.with_timezone(&Local);
    at.format("%d/%m/%Y %H:%M:%S").to_string()
}

const COLUMNS: [&str; 13] = [
    "Seção",
    "Componente",
    "Item",
    "Valor",
    "Número",
    "Unidade",
    "Estado",
    "Mínimo",
    "Máximo",
    "Média",
    "Origem",
    "Fonte",
    "Momento",
];

impl Report {
    /// Ponto e vírgula, vírgula decimal e marca de UTF-8: é o que o Excel em
    /// português abre sem importar.
    fn csv(&self) -> String {
        let mut out = String::from("\u{FEFF}");
        line(&mut out, COLUMNS.map(str::to_owned));
        let number = |value: Option<f64>| value.map_or(String::new(), csv_number);
        for section in &self.sections {
            for row in &section.rows {
                let cells = [
                    text(section.title),
                    text(&row.component),
                    text(&row.item),
                    text(&row.value),
                    number(row.number),
                    unit(row.unit),
                    text(row.status.label()),
                    number(row.stats.map(|s| s.min)),
                    number(row.stats.map(|s| s.max)),
                    number(row.stats.map(|s| s.average)),
                    text(row.origin.unwrap_or_default()),
                    text(row.source.unwrap_or_default()),
                    local(row.at),
                ];
                line(&mut out, cells);
            }
        }
        for trend in &self.history {
            for point in trend.points.iter() {
                let status = if point.value.is_some() {
                    SampleStatus::Available
                } else {
                    SampleStatus::TemporarilyUnavailable
                };
                let value = point.value.map(|v| format::number(v, trend.unit));
                let mut cells = [const { String::new() }; COLUMNS.len()];
                cells[0] = Part::History.label().into();
                cells[1] = text(&trend.component);
                cells[2] = text(&trend.item);
                cells[3] = value.unwrap_or_else(|| "Sem leitura".into());
                cells[4] = number(point.value);
                cells[5] = unit(trend.unit);
                cells[6] = status.label().into();
                cells[12] = local(point.at);
                line(&mut out, cells);
            }
        }
        out
    }

    fn html(&self) -> String {
        let mut out = String::new();
        // Escrever em uma `String` não falha.
        let _ = self.write_html(&mut out);
        out
    }

    fn write_html(&self, out: &mut String) -> std::fmt::Result {
        let when = local(self.generated_at);
        write!(
            out,
            "<!DOCTYPE html>\n<html lang=\"pt-BR\"><head><meta charset=\"utf-8\">\
             <meta name=\"viewport\" content=\"width=device-width\">\
             <title>Relatório de hardware, {when}</title><style>{STYLE}</style></head><body>\
             <header><h1>Relatório de hardware</h1><p>{when}, Hardware Monitor {}. {}</p></header>\
             <main>",
            self.app_version,
            if self.sanitized {
                "Sem números de série, endereços e nomes escolhidos pelo usuário."
            } else {
                "Contém números de série, endereços e nomes. Cuidado ao compartilhar."
            }
        )?;
        for section in &self.sections {
            write!(out, "<section><h2>{}</h2>", section.title)?;
            if section.rows.is_empty() {
                out.push_str("<p class=\"m\">Sem dados.</p></section>");
                continue;
            }
            let has_stats = section.rows.iter().any(|row| row.stats.is_some());
            for rows in section.rows.chunk_by(|a, b| a.component == b.component) {
                write!(out, "<h3>{}</h3><table>", escape(&rows[0].component))?;
                for row in rows {
                    let missing = row.status != SampleStatus::Available;
                    let class = if missing { " class=\"m\"" } else { "" };
                    write!(
                        out,
                        "<tr><th>{}</th><td{class}>{}</td>",
                        escape(&row.item),
                        escape(&row.value)
                    )?;
                    if has_stats {
                        let stats = row.stats.map(|stats| stats_text(stats, row.unit));
                        write!(out, "<td class=\"m\">{}</td>", stats.unwrap_or_default())?;
                    }
                    let origin = [row.origin, row.source].into_iter().flatten();
                    let origin: Vec<_> = origin.collect();
                    write!(out, "<td class=\"m r\">{}</td></tr>", origin.join(" · "))?;
                }
                out.push_str("</table>");
            }
            out.push_str("</section>");
        }
        if !self.history.is_empty() {
            write!(out, "<section><h2>{}</h2>", Part::History.label())?;
            for trend in &self.history {
                write!(
                    out,
                    "<h3>{}: {}</h3><p class=\"m\">{}</p>{}",
                    escape(&trend.component),
                    escape(&trend.item),
                    stats_text(trend.stats, trend.unit),
                    graph(trend)
                )?;
            }
            out.push_str("</section>");
        }
        out.push_str("</main></body></html>\n");
        Ok(())
    }
}

fn line<const N: usize>(out: &mut String, cells: [String; N]) {
    out.push_str(&cells.join(";"));
    out.push_str("\r\n");
}

/// Célula de texto. Um começo que a planilha leria como fórmula recebe um
/// apóstrofo, porque nomes de dispositivos vêm de fora.
fn text(value: &str) -> String {
    let formula = value.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let value = if formula {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    if value.contains([';', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

fn csv_number(value: f64) -> String {
    value.to_string().replace('.', ",")
}

fn unit(unit: Unit) -> String {
    match unit {
        Unit::None | Unit::Count => "",
        Unit::Percent => "%",
        Unit::Bytes => "bytes",
        Unit::Seconds => "s",
        Unit::Megahertz => "MHz",
        Unit::Celsius => "°C",
        Unit::Volt => "V",
        Unit::Watt => "W",
        Unit::Rpm => "RPM",
        Unit::MegatransfersPerSecond => "MT/s",
        Unit::BytesPerSecond => "bytes/s",
        Unit::BitsPerSecond => "bits/s",
        Unit::WattHour => "Wh",
        Unit::Hours => "h",
        Unit::Bits => "bits",
    }
    .into()
}

pub fn stats_text(stats: Stats, unit: Unit) -> String {
    let text = |value| format::number(value, unit);
    format!(
        "Mín. {}, máx. {}, média {}",
        text(stats.min),
        text(stats.max),
        text(stats.average)
    )
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            letter => out.push(letter),
        }
    }
    out
}

/// Linha do período em SVG, de zero ao máximo. Lacunas interrompem a linha.
fn graph(trend: &Trend) -> String {
    const WIDTH: f64 = 900.0;
    const HEIGHT: f64 = 90.0;
    let (Some(first), Some(last)) = (trend.points.first(), trend.points.last()) else {
        return String::new();
    };
    let span = (last.at - first.at).num_seconds().max(1) as f64;
    let top = match trend.unit {
        Unit::Percent => 100.0,
        _ => trend.stats.max.max(f64::MIN_POSITIVE),
    };
    let mut path = String::new();
    let mut is_open = false;
    for point in &trend.points {
        let Some(value) = point.value else {
            is_open = false;
            continue;
        };
        let x = (point.at - first.at).num_seconds() as f64 / span * WIDTH;
        let y = HEIGHT - (value / top).clamp(0.0, 1.0) * HEIGHT;
        let command = if is_open { 'L' } else { 'M' };
        // `h0` faz um ponto isolado aparecer.
        let _ = write!(path, "{command}{x:.1} {y:.1}h0");
        is_open = true;
    }
    format!(
        "<svg viewBox=\"0 -2 {WIDTH} {}\" role=\"img\"><path d=\"{path}\"/></svg>\
         <p class=\"m a\"><span>{}</span><span>{}</span></p>",
        HEIGHT + 4.0,
        local(first.at),
        local(last.at)
    )
}

const STYLE: &str = "\
body{margin:0;font:14px/1.45 'Segoe UI',system-ui,sans-serif;color:#171C25;background:#F4F6F8}\
header{background:#1D2B49;color:#fff;padding:20px 32px}header p{margin:4px 0 0;color:#B4C0D4}\
h1{font-size:22px;margin:0}main{max-width:1000px;margin:0 auto;padding:16px}\
section{background:#fff;border:1px solid #D8DEE7;padding:14px 18px;margin:0 0 14px}\
h2{font-size:17px;margin:0;color:#1D2B49}h3{font-size:14px;margin:14px 0 4px}\
table{width:100%;border-collapse:collapse}\
th,td{text-align:left;padding:4px 10px 4px 0;border-top:1px solid #D8DEE7;vertical-align:top;overflow-wrap:anywhere}\
th{font-weight:400;color:#667085;width:26%}.m{color:#667085}.r{text-align:right;font-size:12px;width:30%}\
p.m{margin:2px 0}.a{display:flex;justify-content:space-between;font-size:12px}\
svg{width:100%;display:block;border-bottom:1px solid #D8DEE7}\
path{fill:none;stroke:#0E8FA5;stroke-width:1.6;stroke-linecap:square;vector-effect:non-scaling-stroke}\
@media print{body{background:#fff}section{break-inside:avoid-page;border:0;padding:0}\
header{print-color-adjust:exact;-webkit-print-color-adjust:exact}}";

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use chrono::TimeDelta;

    use super::*;
    use crate::{
        core::{
            error::CollectorError,
            metrics::{Origin, Source},
        },
        monitoring::archive::{Key, Series},
    };

    fn store() -> MetricStore {
        let mut store = MetricStore::new(TimeDelta::minutes(1));
        let drive = DeviceId::numbered("storage", 0);
        let net = DeviceId::numbered("net", 0);
        let app = DeviceId::numbered("process", 0);
        let mut add = |device: &DeviceId, metric, unit, value: Result<_, _>| {
            let (source, origin) = (Source::OperatingSystem, Origin::Measured);
            store.insert_inventory(MetricSample::from_result::<crate::core::metrics::Value>(
                device.clone(),
                metric,
                unit,
                source,
                origin,
                value,
            ));
        };
        let none = Unit::None;
        add(&drive, metric::DRIVE_MODEL, none, Ok("=Disco; <b>".into()));
        add(&drive, metric::DRIVE_SERIAL, none, Ok("SERIE123".into()));
        let unsupported = CollectorError::Unsupported("sem sensor".into());
        let celsius = Unit::Celsius;
        add(&drive, metric::DRIVE_TEMPERATURE, celsius, Err(unsupported));
        add(&net, metric::NET_NAME, none, Ok("Rede da Ana".into()));
        add(&net, metric::NET_DESCRIPTION, none, Ok("Adaptador".into()));
        add(&net, metric::NET_MAC, none, Ok("AA:BB".into()));
        add(&app, metric::PROCESS_NAME, none, Ok("jogo.exe".into()));
        store
    }

    fn history() -> History {
        let at = |minute| DateTime::UNIX_EPOCH + TimeDelta::minutes(minute);
        let point = |minute, value| Point {
            at: at(minute),
            value,
        };
        History {
            from: at(0),
            to: at(9),
            series: vec![Series {
                key: Key {
                    device: "cpu0".into(),
                    metric: "cpu.usage".into(),
                    name: "Processador".into(),
                },
                unit: Unit::Percent,
                points: VecDeque::from([
                    point(0, Some(12.5)),
                    point(1, None),
                    point(9, Some(50.0)),
                ]),
                stats: Stats {
                    min: 12.5,
                    max: 50.0,
                    average: 31.25,
                },
            }],
        }
    }

    fn device() -> Device {
        Device {
            id: r"USB\VID_1&PID_2\SERIEUSB".into(),
            name: Some("Celular da Ana".into()),
            model: Some("Dispositivo USB".into()),
            enumerator: "USB".into(),
            present: true,
            unique_id: true,
            ..Device::default()
        }
    }

    fn make(format: Format, sanitized: bool) -> String {
        let inventory = Inventory::new(vec![device()]);
        let (store, history) = (store(), history());
        let contents = Contents {
            store: &store,
            inventory: Some(&inventory),
            fingerprint: None,
            history: Some(&history),
        };
        let report = Report::new(&contents, &Part::ALL, sanitized);
        report.write(format).unwrap()
    }

    #[test]
    fn a_sanitized_report_has_no_identifiers_in_any_format() {
        let secrets = ["SERIE123", "SERIEUSB", "AA:BB", "Ana"];
        for format in Format::ALL {
            let text = make(format, true);
            for secret in secrets {
                assert!(!text.contains(secret), "{secret} em {format:?}");
            }
            assert!(text.contains("Adaptador"));
            let full = make(format, false);
            assert!(secrets.iter().all(|secret| full.contains(secret)));
            // Os aplicativos abertos ficam fora mesmo do completo.
            assert!(!full.contains("jogo.exe"));
        }
    }

    #[test]
    fn text_from_devices_cannot_become_code() {
        let csv = make(Format::Csv, true);
        assert!(csv.contains("\"'=Disco; <b>\""));
        let html = make(Format::Html, true);
        assert!(html.contains("=Disco; &lt;b&gt;") && !html.contains("<b>"));
    }

    #[test]
    fn a_missing_value_is_never_a_number() {
        let csv = make(Format::Csv, true);
        let line = csv.lines().find(|line| line.contains("Temperatura;"));
        assert!(line.unwrap().contains("Temperatura;Não suportado;;°C;"));
        assert!(csv.contains("Uso;Sem leitura;;%"));
        assert!(csv.contains("Uso;12,5 %;12,5;%"));
        for line in csv.lines().filter(|line| !line.contains('"')) {
            assert_eq!(line.split(';').count(), COLUMNS.len(), "{line}");
        }
        let json: serde_json::Value = serde_json::from_str(&make(Format::Json, true)).unwrap();
        assert_eq!(
            json["history"][0]["points"][1]["value"],
            serde_json::Value::Null
        );
    }
}
