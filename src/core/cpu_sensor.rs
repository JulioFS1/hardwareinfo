//! Sensores internos de processadores Intel: registradores e unidades.

use serde::{Deserialize, Serialize};

/// Registradores consultados, todos só para leitura.
pub mod register {
    /// Tensão pedida pelo processador.
    pub const PERFORMANCE: u32 = 0x198;
    /// Temperatura do núcleo em que a leitura é feita.
    pub const CORE: u32 = 0x19C;
    /// Temperatura em que o processador reduz o clock.
    pub const LIMIT: u32 = 0x1A2;
    pub const PACKAGE: u32 = 0x1B1;
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CpuSample {
    /// Temperatura em que o processador reduz o clock.
    pub limit: Option<f64>,
    pub package: Option<f64>,
    pub volts: Option<f64>,
    pub cores: Vec<Core>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Core {
    /// Em processadores com dois tipos de núcleo, se é o de desempenho.
    pub performance: Option<bool>,
    pub celsius: Option<f64>,
}

pub fn limit(value: u64) -> Option<f64> {
    let celsius = value >> 16 & 0xFF;
    (celsius > 0).then_some(celsius as f64)
}

/// O sensor informa quantos graus faltam para o limite.
pub fn package(value: u64, limit: f64) -> f64 {
    limit - (value >> 16 & 0x7F) as f64
}

/// Como [`package`], mas o núcleo diz se a leitura vale.
pub fn core(value: u64, limit: f64) -> Option<f64> {
    (value >> 31 & 1 == 1).then(|| package(value, limit))
}

pub fn volts(value: u64) -> Option<f64> {
    let steps = value >> 32 & 0xFFFF;
    (steps > 0).then_some(steps as f64 / 8192.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_become_celsius_and_volts() {
        assert_eq!(limit(0x0064_0000), Some(100.0));
        assert_eq!(package(0x8823_0000, 100.0), 65.0);
        assert_eq!(core(0x8823_0000, 100.0), Some(65.0));
        assert_eq!(volts(0x2800 << 32), Some(1.25));
    }

    #[test]
    fn absent_readings_are_not_zero() {
        assert_eq!(limit(0), None);
        assert_eq!(core(0x0823_0000, 100.0), None);
        assert_eq!(volts(0), None);
    }
}
