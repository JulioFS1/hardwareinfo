//! Leituras dinâmicas devolvidas pela plataforma.

use std::collections::HashMap;

use super::hardware::Field;

#[derive(Debug, Clone)]
pub struct CpuReadings {
    /// Clock de cada processador lógico, em MHz.
    pub clocks: Field<Vec<f64>>,
    pub package_watts: Field<f64>,
    pub cores_watts: Field<f64>,
    pub dram_watts: Field<f64>,
    /// Desempenho máximo permitido agora, em percentual.
    pub performance_limit: Field<f64>,
}

/// Zona térmica declarada pelo firmware.
#[derive(Debug, Clone)]
pub struct ThermalZone {
    pub name: String,
    pub celsius: Field<f64>,
}

#[derive(Debug, Clone)]
pub struct GpuReadings {
    /// Ocupação geral, em percentual.
    pub usage: Field<f64>,
    /// Ocupação de cada tipo de motor.
    pub engines: Field<EngineUsage>,
    pub vram_used: Field<u64>,
    pub vram_total: Field<u64>,
    pub shared_used: Field<u64>,
    pub core_mhz: Field<f64>,
    pub memory_mhz: Field<f64>,
    pub celsius: Field<f64>,
    pub memory_celsius: Field<f64>,
    /// Temperaturas em que a placa reduz o clock e em que desliga.
    pub slowdown_celsius: Field<f64>,
    pub shutdown_celsius: Field<f64>,
    pub watts: Field<f64>,
    pub limit_watts: Field<f64>,
    /// Consumo em relação ao limite, em percentual.
    pub power_load: Field<f64>,
    pub performance_state: Field<String>,
    /// O que está segurando o clock neste momento.
    pub limited_by: Field<String>,
    pub fans: Field<Vec<Fan>>,
}

#[derive(Debug, Clone)]
pub struct Fan {
    pub percent: Field<f64>,
    pub rpm: Field<f64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EngineUsage {
    /// Motor mais ocupado, o mesmo critério do Gerenciador de Tarefas.
    pub busiest: f64,
    pub graphics: f64,
    pub compute: f64,
    pub encode: f64,
    pub decode: f64,
}

impl EngineUsage {
    /// Soma os processos de cada motor e fica com o mais ocupado de cada tipo.
    /// As instâncias têm a forma
    /// `pid_8_luid_0x00000000_0x0000C2F1_phys_0_eng_3_engtype_VideoDecode`.
    pub fn from_instances(instances: &[(String, f64)], luids: &[u64]) -> Self {
        // Por adaptador e motor: o tipo e a soma dos processos.
        let mut engines: HashMap<(u64, &str), (&str, f64)> = HashMap::new();
        for (name, value) in instances {
            let Some(luid) = instance_luid(name).filter(|l| luids.contains(l)) else {
                continue;
            };
            let Some((engine, kind)) = name
                .split_once("_eng_")
                .and_then(|(_, rest)| rest.split_once("_engtype_"))
            else {
                continue;
            };
            engines.entry((luid, engine)).or_insert((kind, 0.0)).1 += value;
        }
        let busiest = |accept: fn(&str) -> bool| {
            let matching = engines.values().filter(|(kind, _)| accept(kind));
            let max = matching.map(|(_, total)| *total).fold(0.0, f64::max);
            max.min(100.0)
        };
        Self {
            busiest: busiest(|_| true),
            graphics: busiest(|kind| kind == "3D"),
            // Os nomes variam: "Compute", "Compute_0", "Cuda".
            compute: busiest(|kind| kind.starts_with("Compute") || kind == "Cuda"),
            encode: busiest(|kind| kind.contains("Encode") || kind.contains("Codec")),
            decode: busiest(|kind| kind.contains("Decode") || kind.contains("Codec")),
        }
    }
}

/// Identificador do adaptador no nome de uma instância dos contadores de GPU.
pub fn instance_luid(name: &str) -> Option<u64> {
    let (_, rest) = name.split_once("luid_")?;
    let mut parts = rest.split('_');
    let mut hex = || u32::from_str_radix(parts.next()?.strip_prefix("0x")?, 16).ok();
    let (high, low) = (hex()?, hex()?);
    Some(u64::from(high) << 32 | u64::from(low))
}

/// Processo em execução e o que ele já consumiu.
#[derive(Debug, Clone)]
pub struct Process {
    pub id: u32,
    /// Distingue processos que reutilizam o mesmo número.
    pub created: i64,
    /// Nome do executável.
    pub executable: String,
    /// Nome do aplicativo, segundo o próprio executável.
    pub description: Option<String>,
    /// Se o executável faz parte do Windows.
    pub is_system: bool,
    /// Tempo de processador, em unidades de 100 ns.
    pub cpu_time: u64,
    /// Memória física que só este processo usa.
    pub memory: u64,
}

impl Process {
    /// Nome do aplicativo ou, sem ele, o do executável.
    pub fn app_name(&self) -> &str {
        self.description.as_deref().unwrap_or(&self.executable)
    }
}

#[derive(Debug, Clone)]
pub struct ProcessReadings {
    pub processes: Vec<Process>,
    /// Ocupação de cada motor de GPU, por processo.
    pub gpu_engines: Field<Vec<(String, f64)>>,
    /// Memória de vídeo dedicada, por processo.
    pub gpu_memory: Field<Vec<(String, f64)>>,
}

/// Processo no nome de uma instância dos contadores de GPU.
pub fn instance_pid(name: &str) -> Option<u32> {
    let rest = name.strip_prefix("pid_")?;
    rest.split('_').next()?.parse().ok()
}

#[derive(Debug, Clone)]
pub struct DriveActivity {
    /// Número do disco no sistema.
    pub index: u32,
    pub read: Field<f64>,
    pub write: Field<f64>,
    /// Parte do tempo com ao menos uma operação em andamento.
    pub active: Field<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct NetworkAdapter {
    /// Índice da interface no sistema.
    pub index: u32,
    /// Nome dado à conexão, que o usuário pode mudar.
    pub name: String,
    pub description: String,
    pub kind: &'static str,
    pub connected: bool,
    pub mac: Option<String>,
    pub ipv4: Vec<String>,
    pub ipv6: Vec<String>,
    pub gateways: Vec<String>,
    pub dns: Vec<String>,
    /// Velocidades do link, em bits por segundo.
    pub receive_speed: Option<u64>,
    pub transmit_speed: Option<u64>,
    /// Totais desde a conexão, em bytes.
    pub received: u64,
    pub sent: u64,
}

#[derive(Debug, Clone)]
pub struct PowerState {
    pub on_ac: Field<bool>,
    pub batteries: Field<Vec<Battery>>,
}

/// Bateria. Energias em Wh e potência em W.
#[derive(Debug, Clone)]
pub struct Battery {
    pub charge: Field<f64>,
    pub remaining: Field<f64>,
    pub full: Field<f64>,
    pub design: Field<f64>,
    /// Positiva ao carregar e negativa ao descarregar.
    pub rate: Field<f64>,
    pub volts: Field<f64>,
    pub cycles: Field<u32>,
    pub celsius: Field<f64>,
    pub state: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_usage_sums_processes_and_ignores_other_adapters() {
        let instance = |pid, luid, engine, kind, value| {
            let name = format!(
                "pid_{pid}_luid_0x00000000_0x{luid:08X}_phys_0_eng_{engine}_engtype_{kind}"
            );
            (name, value)
        };
        let instances = [
            instance(4, 0xC2F1, 0, "3D", 20.0),
            instance(8, 0xC2F1, 0, "3D", 15.0),
            instance(8, 0xC2F1, 5, "3D", 10.0),
            instance(8, 0xC2F1, 3, "VideoDecode", 50.0),
            instance(9, 0xFFFF, 0, "3D", 99.0),
            ("_Total".into(), 100.0),
        ];
        let usage = EngineUsage::from_instances(&instances, &[0xC2F1]);
        assert_eq!((usage.graphics, usage.decode), (35.0, 50.0));
        assert_eq!((usage.busiest, usage.encode), (50.0, 0.0));
    }

    #[test]
    fn luid_joins_both_halves() {
        let name = "luid_0x00000001_0x0000C2F1_phys_0";
        assert_eq!(instance_luid(name), Some(0x1_0000_C2F1));
        assert_eq!(instance_luid("_Total"), None);
    }
}
