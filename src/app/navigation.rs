//! Páginas do aplicativo e sua organização na barra lateral.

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
    Overlay,
    Benchmarks,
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
            Page::Overlay,
            Page::Benchmarks,
            Page::Fingerprint,
            Page::Reports,
            Page::Diagnostics,
            Page::Settings,
        ],
    ),
];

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
            Self::Overlay => "Painel flutuante",
            Self::Benchmarks => "Desempenho",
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
            Self::Memory => "Utilização, slots e módulos",
            Self::Gpu => "Sensores e identificação de cada placa",
            Self::Motherboard => "Placa-mãe e BIOS/UEFI",
            Self::Storage => "Atividade, volumes e estado de saúde",
            Self::Sensors => "Temperaturas, ventoinhas, consumo e alertas",
            Self::Devices => "Inventário e gerenciamento de dispositivos",
            Self::Network => "Adaptadores e tráfego local",
            Self::Power => "Alimentação, consumo e bateria",
            Self::Monitoring => "Indicadores em tempo real",
            Self::Overlay => "Leituras sobre jogos e outros aplicativos",
            Self::Benchmarks => "Testes de processador, memória e disco",
            Self::Fingerprint => "Assinatura técnica do hardware",
            Self::Reports => "Exportação de relatórios técnicos",
            Self::Diagnostics => "Coletores e APIs disponíveis nesta máquina",
            Self::Settings => "Interface e monitoramento",
        }
    }
}
