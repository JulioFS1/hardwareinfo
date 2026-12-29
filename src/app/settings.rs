//! Preferências do usuário, gravadas em JSON.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};

use crate::collectors::SensorSource;

use super::{alerts::Rule, overlay::OverlayView, ranking::AppsView, watch::Watch};

pub const INTERVAL_CHOICES: [u64; 6] = [1, 2, 5, 10, 30, 60];
pub const HISTORY_CHOICES: [u32; 4] = [5, 15, 30, 60];
pub const ARCHIVE_CHOICES: [u32; 5] = [0, 7, 30, 90, 365];
pub const SCALE_CHOICES: [f32; 5] = [0.9, 1.0, 1.1, 1.25, 1.5];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    #[default]
    Light,
    Dark,
}

/// Leitura de sensores que o Windows não mostra a um programa comum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExternalSensors {
    pub source: SensorSource,
    /// Porta do LibreHardwareMonitor.
    pub port: u16,
    /// Como a versão 0.9.0 gravava a escolha do LibreHardwareMonitor.
    #[serde(rename = "on", skip_serializing)]
    legacy: bool,
}

impl Default for ExternalSensors {
    /// A porta é a que o programa usa de fábrica.
    fn default() -> Self {
        Self {
            source: SensorSource::Off,
            port: 8085,
            legacy: false,
        }
    }
}

impl ExternalSensors {
    fn sanitize(&mut self) {
        self.port = self.port.max(1);
        if std::mem::take(&mut self.legacy) && self.source == SensorSource::Off {
            self.source = SensorSource::LibreHardwareMonitor;
        }
    }
}

/// Campos ausentes recebem o padrão, então arquivos antigos continuam válidos.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeChoice,
    pub scale: f32,
    pub sidebar_collapsed: bool,
    pub history_minutes: u32,
    /// Intervalo de coleta, em segundos, por identificador do coletor.
    pub intervals: HashMap<String, u64>,
    /// Indicadores da página de monitoramento.
    pub watched: Vec<Watch>,
    /// Lista de aplicativos do Dashboard.
    pub apps: AppsView,
    pub alerts: Vec<Rule>,
    /// Dias de histórico em disco. Zero desliga a gravação.
    pub archive_days: u32,
    /// Fechar a janela mantém o monitoramento, com o ícone na bandeja.
    pub keep_in_tray: bool,
    /// Avisos do Windows quando um alerta começa.
    pub notifications: bool,
    pub overlay: OverlayView,
    /// Preço do kWh, em reais. Zero quando não foi informado.
    pub energy_price: f64,
    pub external: ExternalSensors,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::default(),
            scale: 1.0,
            sidebar_collapsed: false,
            history_minutes: 5,
            intervals: HashMap::new(),
            watched: Watch::defaults(),
            apps: AppsView::default(),
            alerts: Vec::new(),
            archive_days: 30,
            keep_in_tray: false,
            notifications: true,
            overlay: OverlayView::default(),
            energy_price: 0.0,
            external: ExternalSensors::default(),
        }
    }
}

impl Settings {
    /// Traz valores editados à mão de volta aos limites aceitos.
    fn sanitized(mut self) -> Self {
        if !self.scale.is_finite() {
            self.scale = 1.0;
        }
        self.scale = self.scale.clamp(0.9, 1.5);
        if !self.energy_price.is_finite() {
            self.energy_price = 0.0;
        }
        self.energy_price = self.energy_price.clamp(0.0, 100.0);
        self.external.sanitize();
        self.overlay.sanitize();
        self.apps.rows = self.apps.rows.clamp(1, 20);
        self.history_minutes = self.history_minutes.clamp(1, 60);
        self.archive_days = self.archive_days.min(3_650);
        for seconds in self.intervals.values_mut() {
            *seconds = (*seconds).clamp(1, 3_600);
        }
        self
    }

    pub fn interval_map(&self) -> HashMap<String, Duration> {
        self.intervals
            .iter()
            .map(|(id, seconds)| (id.clone(), Duration::from_secs(*seconds)))
            .collect()
    }
}

pub fn default_path() -> Option<PathBuf> {
    super::data_dir().map(|dir| dir.join("config.json"))
}

/// Um arquivo ilegível é preservado com outro nome e substituído pelo padrão.
pub fn load(path: &Path) -> Settings {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                tracing::warn!(%error, "configurações ilegíveis, usando o padrão");
            }
            return Settings::default();
        }
    };
    match serde_json::from_str::<Settings>(&text) {
        Ok(settings) => settings.sanitized(),
        Err(error) => {
            tracing::warn!(%error, "configurações inválidas, usando o padrão");
            if let Err(error) = fs::rename(path, path.with_extension("invalido.json")) {
                tracing::warn!(%error, "não foi possível preservar o arquivo inválido");
            }
            Settings::default()
        }
    }
}

/// Grava em arquivo temporário e renomeia, para nunca deixar metade gravada.
pub fn save(path: &Path, settings: &Settings) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, serde_json::to_string_pretty(settings)?)?;
    fs::rename(temporary, path)
}
