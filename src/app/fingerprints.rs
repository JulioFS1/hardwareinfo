//! Assinatura atual do computador e as que foram guardadas.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use chrono::Local;

use crate::{
    core::{
        devices::{Category, Device, Inventory},
        fingerprint::{Component, Fingerprint, Kind},
        hardware::PciId,
        metrics::{DeviceId, Metric, MetricSample, Outcome, SampleStatus, Value, metric},
    },
    monitoring::history::MetricStore,
};

/// Assinatura lida de um arquivo.
#[derive(Debug, Clone)]
pub struct Saved {
    pub path: PathBuf,
    pub fingerprint: Fingerprint,
    /// Trazida pelo usuário, talvez de outro computador.
    pub imported: bool,
}

#[derive(Default)]
pub struct Fingerprints {
    pub current: Option<Fingerprint>,
    /// Da mais nova para a mais antiga.
    pub saved: Vec<Saved>,
    /// Posição em `saved` com que a atual é comparada.
    pub compared: usize,
    folder: Option<PathBuf>,
}

impl Fingerprints {
    pub fn open(folder: Option<PathBuf>) -> Self {
        let mut saved = folder.as_deref().map(load_all).unwrap_or_default();
        saved.sort_by_key(|item| std::cmp::Reverse(item.fingerprint.created_at));
        Self {
            saved,
            folder,
            ..Self::default()
        }
    }

    /// Calcula a assinatura. Uma configuração nova é guardada sozinha, para
    /// haver com o que comparar depois. Devolve `true` se ela mudou desde a
    /// última guardada neste computador.
    pub fn update(&mut self, fingerprint: Fingerprint) -> io::Result<bool> {
        let last = self.saved.iter().find(|item| !item.imported);
        let last = last.map(|item| &item.fingerprint);
        let is_new = last.is_none_or(|last| last.sha256 != fingerprint.sha256);
        // Só dá para falar em mudança entre assinaturas feitas do mesmo jeito.
        let changed = is_new && last.is_some_and(|last| last.format == fingerprint.format);
        let complete = fingerprint.is_complete();
        self.current = Some(fingerprint);
        if is_new && complete {
            self.save_current()?;
        }
        Ok(changed && complete)
    }

    pub fn save_current(&mut self) -> io::Result<()> {
        let (Some(folder), Some(current)) = (&self.folder, &self.current) else {
            return Err(io::Error::other("pasta do usuário inacessível"));
        };
        fs::create_dir_all(folder)?;
        let at = current.created_at.with_timezone(&Local);
        let path = folder.join(format!("assinatura-{}.json", at.format("%Y%m%d-%H%M%S")));
        write(&path, current)?;
        self.saved.retain(|item| item.path != path);
        self.saved.insert(
            0,
            Saved {
                path,
                fingerprint: current.clone(),
                imported: false,
            },
        );
        Ok(())
    }

    /// Acrescenta uma assinatura de outro lugar, até o aplicativo fechar.
    pub fn import(&mut self, path: &Path) -> Result<(), String> {
        let fingerprint = read(path)?;
        self.saved.push(Saved {
            path: path.to_owned(),
            fingerprint,
            imported: true,
        });
        self.compared = self.saved.len() - 1;
        Ok(())
    }

    pub fn remove(&mut self, index: usize) -> io::Result<()> {
        let Some(item) = self.saved.get(index) else {
            return Ok(());
        };
        if !item.imported {
            fs::remove_file(&item.path)?;
        }
        self.saved.remove(index);
        self.compared = self.compared.min(self.saved.len().saturating_sub(1));
        Ok(())
    }
}

pub fn write(path: &Path, fingerprint: &Fingerprint) -> io::Result<()> {
    fs::write(path, serde_json::to_string_pretty(fingerprint)?)
}

fn read(path: &Path) -> Result<Fingerprint, String> {
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    serde_json::from_str(&text).map_err(|_| "o arquivo não é uma assinatura de hardware".into())
}

fn load_all(folder: &Path) -> Vec<Saved> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let paths = entries.flatten().map(|entry| entry.path());
    paths
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .filter_map(|path| match read(&path) {
            Ok(fingerprint) => Some(Saved {
                path,
                fingerprint,
                imported: false,
            }),
            Err(error) => {
                tracing::warn!(error, "assinatura guardada ilegível");
                None
            }
        })
        .collect()
}

/// Reúne os componentes a partir das leituras já feitas.
pub fn build(store: &MetricStore, inventory: Option<&Inventory>) -> Fingerprint {
    let mut reader = Reader {
        store,
        components: Vec::new(),
        unread: Vec::new(),
    };
    let one = |device| vec![device];
    let memory: Vec<_> = store
        .devices("memory/slot")
        .into_iter()
        .filter(|slot| store.latest(slot, metric::MODULE_SIZE).is_some())
        .collect();
    let drives: Vec<_> = store
        .devices("storage")
        .into_iter()
        .filter(|drive| is_internal(store, drive))
        .collect();
    reader.add(
        Kind::Cpu,
        one(DeviceId::CPU),
        metric::CPU_BRAND,
        &[
            metric::CPU_VENDOR,
            metric::CPU_FAMILY,
            metric::CPU_MODEL,
            metric::CPU_STEPPING,
            metric::CPU_CORES,
            metric::CPU_THREADS,
        ],
    );
    reader.add(
        Kind::Board,
        one(DeviceId::BOARD),
        metric::BOARD_MODEL,
        &[
            metric::BOARD_VENDOR,
            metric::BOARD_REVISION,
            metric::BOARD_CHIPSET,
        ],
    );
    reader.add(
        Kind::Firmware,
        one(DeviceId::BOARD),
        metric::BIOS_VENDOR,
        &[metric::BIOS_VERSION, metric::BIOS_DATE],
    );
    reader.add(
        Kind::Memory,
        memory,
        metric::MODULE_PART,
        &[
            metric::MODULE_VENDOR,
            metric::MODULE_SIZE,
            metric::MODULE_GENERATION,
            metric::MODULE_FORM,
            metric::MODULE_SPEED,
        ],
    );
    reader.add(
        Kind::Gpu,
        store.devices("gpu"),
        metric::GPU_NAME,
        &[
            metric::GPU_PCI_ID,
            metric::GPU_SUBSYSTEM,
            metric::GPU_REVISION,
        ],
    );
    reader.add(
        Kind::Storage,
        drives,
        metric::DRIVE_MODEL,
        &[
            metric::DRIVE_VENDOR,
            metric::DRIVE_BUS,
            metric::DRIVE_KIND,
            metric::DRIVE_SIZE,
            metric::DRIVE_FIRMWARE,
        ],
    );
    match inventory {
        Some(inventory) => {
            let devices = inventory.devices().iter();
            reader.components.extend(devices.filter_map(pci));
        }
        None => reader.unread.push(Kind::Pci),
    }
    Fingerprint::new(reader.components, reader.unread)
}

/// Pendrives e cartões entram e saem; não fazem parte da configuração.
fn is_internal(store: &MetricStore, drive: &DeviceId) -> bool {
    let bus = store
        .latest(drive, metric::DRIVE_BUS)
        .map(MetricSample::outcome);
    !matches!(bus, Some(Outcome::Value(Value::Text(bus))) if bus == "USB" || bus == "SD")
}

fn pci(device: &Device) -> Option<Component> {
    let skip = !device.present || device.removable || device.category() == Category::Display;
    if skip || !device.enumerator.eq_ignore_ascii_case("PCI") {
        return None;
    }
    let id = PciId::parse(device.hardware_ids.first()?)?;
    let mut name = format!("{:04X}:{:04X}", id.vendor, id.device);
    if let Some((vendor, model)) = id.subsystem {
        name += &format!(" ({vendor:04X}:{model:04X})");
    }
    if let Some(revision) = id.revision {
        name += &format!(" rev. {revision:02X}");
    }
    Some(Component {
        kind: Kind::Pci,
        name,
        details: BTreeMap::new(),
        title: Some(device.title().to_owned()),
    })
}

struct Reader<'a> {
    store: &'a MetricStore,
    components: Vec<Component>,
    unread: Vec<Kind>,
}

impl Reader<'_> {
    fn add(&mut self, kind: Kind, devices: Vec<DeviceId>, name: Metric, details: &[Metric]) {
        let mut failed = devices.is_empty();
        for device in &devices {
            let mut text = |metric| match self.read(device, metric) {
                Ok(text) => text,
                Err(Failed) => {
                    failed = true;
                    None
                }
            };
            let name = text(name).unwrap_or_else(|| "Sem identificação".into());
            let details = details
                .iter()
                .filter_map(|metric| Some((metric.0.to_owned(), text(*metric)?)))
                .collect();
            self.components.push(Component {
                kind,
                name,
                details,
                title: None,
            });
        }
        if failed {
            self.unread.push(kind);
        }
    }

    /// `Ok(None)` quando o equipamento não informa o dado, o que é estável e
    /// não impede a assinatura.
    fn read(&self, device: &DeviceId, metric: Metric) -> Result<Option<String>, Failed> {
        debug_assert!(!metric.is_sensitive());
        let sample = self.store.latest(device, metric);
        let Some(sample) = sample else {
            return Ok(None);
        };
        match (sample.outcome(), sample.status()) {
            (Outcome::Value(Value::Text(text)), _) => {
                Ok(Some(text.split_whitespace().collect::<Vec<_>>().join(" ")))
            }
            (Outcome::Value(Value::Number(number)), _) => Ok(Some(number.to_string())),
            (
                Outcome::Missing { .. },
                SampleStatus::Unsupported
                | SampleStatus::NotReported
                | SampleStatus::SensorNotPresent,
            ) => Ok(None),
            _ => Err(Failed),
        }
    }
}

/// A leitura falhou, e pode dar certo em outra hora.
struct Failed;

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;

    use super::*;
    use crate::core::{
        error::CollectorError,
        fingerprint::compare,
        metrics::{Origin, Source, Unit},
    };

    fn sample(
        device: &DeviceId,
        metric: Metric,
        value: Result<&str, CollectorError>,
    ) -> MetricSample {
        let (source, origin) = (Source::OperatingSystem, Origin::Detected);
        MetricSample::from_result(device.clone(), metric, Unit::None, source, origin, value)
    }

    fn store(bus: &str, bios: Result<&str, CollectorError>) -> MetricStore {
        let mut store = MetricStore::new(TimeDelta::minutes(1));
        let drive = DeviceId::numbered("storage", 0);
        for sample in [
            sample(&DeviceId::CPU, metric::CPU_BRAND, Ok("CPU  X ")),
            sample(&DeviceId::BOARD, metric::BIOS_VENDOR, Ok("AMI")),
            sample(&DeviceId::BOARD, metric::BIOS_VERSION, bios),
            sample(&drive, metric::DRIVE_MODEL, Ok("Disco")),
            sample(&drive, metric::DRIVE_BUS, Ok(bus)),
            sample(&drive, metric::DRIVE_SERIAL, Ok("SEGREDO")),
        ] {
            store.insert_inventory(sample);
        }
        store
    }

    #[test]
    fn serial_numbers_and_usb_drives_stay_out() {
        let built = build(&store("NVMe", Ok("1.0")), None);
        let text = serde_json::to_string(&built).unwrap();
        assert!(text.contains("\"CPU X\"") && text.contains("Disco"));
        assert!(!text.contains("SEGREDO"));
        assert!(built.unread.contains(&Kind::Pci) && built.unread.contains(&Kind::Gpu));
        let built = build(&store("USB", Ok("1.0")), None);
        assert!(!serde_json::to_string(&built).unwrap().contains("Disco"));
    }

    #[test]
    fn a_failure_differs_from_a_field_the_hardware_does_not_have() {
        let unsupported = build(
            &store("NVMe", Err(CollectorError::Unsupported("x".into()))),
            None,
        );
        assert!(!unsupported.unread.contains(&Kind::Firmware));
        let failed = build(
            &store("NVMe", Err(CollectorError::Temporary("x".into()))),
            None,
        );
        assert!(failed.unread.contains(&Kind::Firmware));
    }

    #[test]
    fn only_a_new_configuration_is_saved() {
        let name = format!("hm-assinaturas-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let make = |bios| {
            let mut made = build(&store("NVMe", Ok(bios)), None);
            made.unread.clear();
            made
        };
        let mut list = Fingerprints::open(Some(folder.clone()));
        assert!(!list.update(make("1.0")).unwrap());
        assert!(!list.update(make("1.0")).unwrap());
        assert_eq!(list.saved.len(), 1);

        let mut list = Fingerprints::open(Some(folder.clone()));
        let mut newer = make("1.1");
        newer.created_at += TimeDelta::seconds(5);
        assert!(list.update(newer).unwrap());
        assert_eq!(list.saved.len(), 2);
        let changes = compare(&list.saved[1].fingerprint, &list.saved[0].fingerprint);
        assert_eq!(changes.len(), 1);
        fs::remove_dir_all(folder).unwrap();
    }
}
