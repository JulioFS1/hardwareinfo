//! Páginas do aplicativo e sua organização na barra lateral.

use crate::core::compat::ProbeId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Dashboard,
    System,
    Cpu,
    Memory,
    Gpu,
    Motherboard,
    Storage,
    Sensors,
    Devices,
    Network,
    Power,
    Monitoring,
    Fingerprint,
    Reports,
    Diagnostics,
    Settings,
}

/// Grupos da barra lateral, na ordem da especificação (seção 4.6). "Sistema"
/// e "Diagnóstico" vêm das seções 2.1 e 9.
pub const SECTIONS: &[(Option<&str>, &[Page])] = &[
    (None, &[Page::Dashboard]),
    (
        Some("HARDWARE"),
        &[
            Page::System,
            Page::Cpu,
            Page::Memory,
            Page::Gpu,
            Page::Motherboard,
            Page::Storage,
            Page::Sensors,
        ],
    ),
    (
        Some("COMPUTADOR"),
        &[Page::Devices, Page::Network, Page::Power],
    ),
    (
        Some("FERRAMENTAS"),
        &[
            Page::Monitoring,
            Page::Fingerprint,
            Page::Reports,
            Page::Diagnostics,
            Page::Settings,
        ],
    ),
];

/// Conteúdo previsto de uma página ainda não implementada.
#[derive(Debug, Clone, Copy)]
pub struct Plan {
    pub phase: u8,
    pub items: &'static [&'static str],
    /// Fontes que alimentarão a página.
    pub sources: &'static [ProbeId],
}

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Self::Dashboard => "Dashboard",
            Self::System => "Sistema",
            Self::Cpu => "Processador",
            Self::Memory => "Memória RAM",
            Self::Gpu => "Placa de vídeo",
            Self::Motherboard => "Placa-mãe",
            Self::Storage => "Armazenamento",
            Self::Sensors => "Sensores",
            Self::Devices => "Dispositivos",
            Self::Network => "Rede",
            Self::Power => "Energia",
            Self::Monitoring => "Monitoramento",
            Self::Fingerprint => "Assinatura",
            Self::Reports => "Relatórios",
            Self::Diagnostics => "Diagnóstico",
            Self::Settings => "Configurações",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Dashboard => "Visão geral do computador",
            Self::System => "Sistema operacional e computador",
            Self::Cpu => "Identificação e utilização",
            Self::Memory => "Utilização da memória física",
            Self::Gpu => "Identificação e sensores de cada placa",
            Self::Motherboard => "Placa-mãe e BIOS/UEFI",
            Self::Storage => "Discos e estado de saúde",
            Self::Sensors => "Temperaturas, tensões e ventoinhas",
            Self::Devices => "Inventário e gerenciamento de dispositivos",
            Self::Network => "Adaptadores e tráfego local",
            Self::Power => "Alimentação e bateria",
            Self::Monitoring => "Indicadores em tempo real",
            Self::Fingerprint => "Assinatura técnica do hardware",
            Self::Reports => "Exportação de relatórios técnicos",
            Self::Diagnostics => "Coletores e APIs disponíveis nesta máquina",
            Self::Settings => "Interface e monitoramento",
        }
    }

    /// `None` para páginas já implementadas.
    pub fn plan(self) -> Option<Plan> {
        let plan = |phase, items, sources| {
            Some(Plan {
                phase,
                items,
                sources,
            })
        };
        match self {
            Self::Gpu => plan(
                2,
                &[
                    "Identificação, driver e link PCIe",
                    "VRAM dedicada e compartilhada",
                    "Uso, clocks, temperatura e consumo (Fase 3)",
                ],
                &[
                    ProbeId::Dxgi,
                    ProbeId::Nvml,
                    ProbeId::Adlx,
                    ProbeId::IntelGpu,
                    ProbeId::GpuCounters,
                ],
            ),
            Self::Motherboard => plan(
                2,
                &[
                    "Fabricante, modelo e revisão",
                    "Versão e data da BIOS, versão SMBIOS",
                    "Modo UEFI, Secure Boot e TPM",
                ],
                &[ProbeId::Smbios, ProbeId::Acpi, ProbeId::Wmi],
            ),
            Self::Storage => plan(
                2,
                &[
                    "Modelo, barramento, firmware e capacidade",
                    "Leitura, gravação e temperatura (Fase 3)",
                    "Atributos SMART e saúde",
                ],
                &[ProbeId::Storage, ProbeId::StorageTemperature],
            ),
            Self::Sensors => plan(
                4,
                &[
                    "Temperaturas, tensões e ventoinhas detectadas",
                    "Mínimo, máximo, média e histórico por sensor",
                    "Alertas com limites próprios",
                ],
                &[
                    ProbeId::BoardSensors,
                    ProbeId::ThermalZones,
                    ProbeId::StorageTemperature,
                    ProbeId::Nvml,
                    ProbeId::Hwmon,
                ],
            ),
            Self::Devices => plan(
                5,
                &[
                    "Árvore de dispositivos e drivers",
                    "Conexão e desconexão em tempo real",
                    "Ativar, desativar e ejetar com confirmação",
                ],
                &[ProbeId::Devices, ProbeId::Privileges],
            ),
            // O roadmap não atribui fase a Rede nem a Energia (ver decisões).
            Self::Network => plan(
                3,
                &[
                    "Adaptadores, endereços e velocidade do link",
                    "Taxas de download e upload",
                    "Sinal Wi-Fi",
                ],
                &[ProbeId::Sysinfo, ProbeId::Wmi],
            ),
            Self::Power => plan(
                3,
                &[
                    "Fonte de energia e nível da bateria",
                    "Capacidade de projeto, desgaste e ciclos",
                ],
                &[ProbeId::Power, ProbeId::Wmi],
            ),
            Self::Monitoring => plan(
                3,
                &[
                    "Escolha dos indicadores acompanhados",
                    "Gráficos comparativos entre componentes",
                ],
                &[ProbeId::Sysinfo, ProbeId::Pdh, ProbeId::GpuCounters],
            ),
            Self::Fingerprint => plan(
                6,
                &[
                    "Hash SHA-256 da configuração, calculado localmente",
                    "Comparação entre duas assinaturas",
                ],
                &[ProbeId::Cpuid, ProbeId::Smbios, ProbeId::Dxgi],
            ),
            Self::Reports => plan(
                6,
                &[
                    "Relatórios em JSON, CSV e HTML",
                    "Versão sem números de série nem endereços MAC",
                ],
                &[],
            ),
            Self::Dashboard
            | Self::System
            | Self::Cpu
            | Self::Memory
            | Self::Diagnostics
            | Self::Settings => None,
        }
    }
}
