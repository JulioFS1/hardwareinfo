//! Saúde dos discos: página de log SMART do NVMe e atributos SMART SATA.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// O próprio disco declara falha ou risco de perda de dados.
    Critical,
    Attention,
    /// Nenhum alerta nos atributos disponíveis. Não garante que está saudável.
    NoAlerts,
}

impl Verdict {
    pub fn label(self) -> &'static str {
        match self {
            Self::Critical => "Crítico: o disco relata falha",
            Self::Attention => "Atenção: desgaste ou erros registrados",
            Self::NoAlerts => "Sem alertas nos indicadores disponíveis",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Health {
    /// O disco sinalizou uma condição crítica.
    pub failing: bool,
    pub celsius: Option<i32>,
    pub percentage_used: Option<u8>,
    pub available_spare: Option<u8>,
    pub spare_threshold: Option<u8>,
    pub bytes_read: Option<u128>,
    pub bytes_written: Option<u128>,
    pub power_cycles: Option<u128>,
    pub power_on_hours: Option<u128>,
    pub unsafe_shutdowns: Option<u128>,
    /// Erros de mídia (NVMe) ou setores realocados (SATA).
    pub media_errors: Option<u128>,
}

impl Health {
    pub fn verdict(&self) -> Verdict {
        let worn = self.percentage_used.is_some_and(|p| p >= 100);
        let low_spare = self
            .available_spare
            .zip(self.spare_threshold)
            .is_some_and(|(spare, threshold)| spare <= threshold);
        let errors = self.media_errors.is_some_and(|e| e > 0);
        if self.failing {
            Verdict::Critical
        } else if worn || low_spare || errors {
            Verdict::Attention
        } else {
            Verdict::NoAlerts
        }
    }

    /// Página 02h do NVMe ("SMART / Health Information"), de 512 bytes.
    pub fn from_nvme_log(log: &[u8]) -> Option<Self> {
        let log: &[u8; 512] = log.get(..512)?.try_into().ok()?;
        // Alguns controladores respondem com a página toda zerada.
        if log.iter().all(|b| *b == 0) {
            return None;
        }
        let counter = |offset: usize| {
            let bytes = log[offset..offset + 16].try_into().ok();
            bytes.map(u128::from_le_bytes)
        };
        // Uma unidade de dados equivale a mil blocos de 512 bytes.
        let data = |offset| counter(offset).and_then(|units| units.checked_mul(512_000));
        let kelvin = i32::from(u16::from_le_bytes([log[1], log[2]]));
        Some(Self {
            failing: log[0] != 0,
            celsius: (kelvin != 0).then_some(kelvin - 273),
            available_spare: Some(log[3]),
            spare_threshold: Some(log[4]),
            percentage_used: Some(log[5]),
            bytes_read: data(32),
            bytes_written: data(48),
            power_cycles: counter(112),
            power_on_hours: counter(128),
            unsafe_shutdowns: counter(144),
            media_errors: counter(160),
        })
    }

    /// Setor SMART de um disco SATA: até 30 atributos de 12 bytes a partir do
    /// byte 2. Só usa atributos de significado comum entre fabricantes.
    pub fn from_ata(failing: bool, sector: &[u8]) -> Self {
        let table = sector.get(2..362).unwrap_or_default();
        let raw = |id: u8| {
            let entry = table.as_chunks::<12>().0.iter().find(|a| a[0] == id)?;
            let value = entry[5..11].iter().rev();
            Some(value.fold(0u64, |acc, b| acc << 8 | u64::from(*b)))
        };
        // Nos bytes altos vêm mínimos, máximos ou minutos, conforme a marca.
        let low = |id, mask: u64| raw(id).map(|v| u128::from(v & mask));
        Self {
            failing,
            celsius: raw(194)
                .or_else(|| raw(190))
                .map(|v| (v & 0xFF) as i32)
                .filter(|c| (1..120).contains(c)),
            power_on_hours: low(9, 0xFFFF_FFFF),
            power_cycles: low(12, 0xFFFF_FFFF),
            media_errors: low(5, 0xFFFF_FFFF),
            ..Self::default()
        }
    }

    /// Se há algum indicador além do estado geral.
    pub fn has_attributes(&self) -> bool {
        self.percentage_used.is_some()
            || self.power_on_hours.is_some()
            || self.power_cycles.is_some()
            || self.media_errors.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nvme(edit: impl FnOnce(&mut [u8])) -> Health {
        let mut log = [0u8; 512];
        log[1..3].copy_from_slice(&314u16.to_le_bytes());
        log[3] = 100;
        log[4] = 10;
        log[5] = 7;
        log[48..52].copy_from_slice(&1000u32.to_le_bytes());
        log[128..130].copy_from_slice(&4321u16.to_le_bytes());
        edit(&mut log);
        Health::from_nvme_log(&log).unwrap()
    }

    #[test]
    fn decodes_the_nvme_log() {
        let health = nvme(|_| {});
        assert_eq!(health.celsius, Some(41));
        assert_eq!(health.percentage_used, Some(7));
        assert_eq!(health.bytes_written, Some(512_000_000));
        assert_eq!(health.power_on_hours, Some(4321));
        assert_eq!(health.verdict(), Verdict::NoAlerts);
    }

    #[test]
    fn verdict_follows_the_worst_indicator() {
        assert_eq!(nvme(|l| l[0] = 4).verdict(), Verdict::Critical);
        assert_eq!(nvme(|l| l[3] = 9).verdict(), Verdict::Attention);
        assert_eq!(nvme(|l| l[5] = 120).verdict(), Verdict::Attention);
        assert_eq!(nvme(|l| l[160] = 1).verdict(), Verdict::Attention);
    }

    #[test]
    fn empty_or_short_logs_are_not_a_healthy_drive() {
        assert_eq!(Health::from_nvme_log(&[0; 512]), None);
        assert_eq!(Health::from_nvme_log(&[1; 100]), None);
        assert!(!Health::from_ata(false, &[0; 512]).has_attributes());
        assert!(!Health::from_ata(false, &[]).has_attributes());
    }

    #[test]
    fn decodes_common_ata_attributes() {
        let mut sector = [0u8; 512];
        sector[2] = 9;
        sector[7..9].copy_from_slice(&12_000u16.to_le_bytes());
        sector[14] = 194;
        sector[19] = 33; // atual
        sector[21] = 50; // máximo, no byte alto
        let health = Health::from_ata(false, &sector);
        assert_eq!(health.power_on_hours, Some(12_000));
        assert_eq!(health.celsius, Some(33));
        assert_eq!(health.media_errors, None);
    }
}
