//! Acesso ao WMI. Cada verificação roda em sua thread, com COM próprio.

use serde::Deserialize;
use wmi::{WMIConnection, WMIError};

use crate::core::compat::{ProbeResult, ProbeStatus};

/// `WBEM_E_ACCESS_DENIED` e `E_ACCESSDENIED`.
const ACCESS_DENIED: [u32; 2] = [0x8004_1003, 0x8007_0005];
/// `WBEM_E_NOT_SUPPORTED`, `WBEM_E_INVALID_CLASS` e `WBEM_E_INVALID_NAMESPACE`.
const NOT_SUPPORTED: [u32; 3] = [0x8004_100C, 0x8004_1010, 0x8004_100E];

fn failure(error: &WMIError) -> ProbeResult {
    if let WMIError::HResultError { hres } = error {
        let code = hres.cast_unsigned();
        if ACCESS_DENIED.contains(&code) {
            return ProbeResult::new(
                ProbeStatus::PermissionDenied,
                "exige execução como administrador",
            );
        }
        if NOT_SUPPORTED.contains(&code) {
            return ProbeResult::unsupported("o equipamento não oferece esta consulta");
        }
    }
    ProbeResult::error(error.to_string())
}

pub fn cimv2() -> ProbeResult {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Os {
        build_number: String,
    }
    let query = || -> Result<Vec<Os>, WMIError> {
        WMIConnection::new()?.raw_query("SELECT BuildNumber FROM Win32_OperatingSystem")
    };
    match query() {
        Ok(rows) => match rows.first() {
            Some(os) => ProbeResult::ok(format!("respondendo, Windows build {}", os.build_number)),
            None => ProbeResult::partial("conectado, mas sem dados do sistema"),
        },
        Err(error) => failure(&error),
    }
}

pub fn thermal_zones() -> ProbeResult {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Zone {
        /// Décimos de kelvin.
        current_temperature: u32,
    }
    let query = || -> Result<Vec<Zone>, WMIError> {
        WMIConnection::with_namespace_path("ROOT\\WMI")?
            .raw_query("SELECT CurrentTemperature FROM MSAcpi_ThermalZoneTemperature")
    };
    match query() {
        Ok(zones) if zones.is_empty() => {
            ProbeResult::unsupported("a placa-mãe não declara zonas térmicas")
        }
        Ok(zones) => {
            let readings: Vec<String> = zones
                .iter()
                .map(|z| {
                    let celsius = f64::from(z.current_temperature) / 10.0 - 273.15;
                    format!("{celsius:.0} °C").replace('.', ",")
                })
                .collect();
            // São zonas do firmware, que podem ser fixas e não são o pacote.
            ProbeResult::partial(format!(
                "{}; não equivale à temperatura da CPU",
                readings.join(", ")
            ))
        }
        Err(error) => failure(&error),
    }
}
