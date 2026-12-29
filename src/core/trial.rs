//! Modo seguro: libera as consultas ao hardware uma a uma.
//!
//! Um driver com defeito pode travar o Windows inteiro, e então não sobra
//! ninguém para registrar o erro. Por isso cada consulta é anotada no disco
//! antes de começar. A que estava em teste quando o computador parou fica
//! desligada na abertura seguinte.
//!
//! Sem [`start`], ou em um computador que não precisa disto, tudo é liberado.

use std::{
    fs::{self, File},
    io::{self, Write},
    path::PathBuf,
    sync::{Condvar, Mutex, MutexGuard, PoisonError},
    thread::{self, ThreadId},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use super::error::CollectorError;

/// Só perguntam ao próprio Windows, sem chegar a um driver de dispositivo.
const BASIC: [&str; 8] = [
    "Sistema",
    "Memória",
    "Consumo do aplicativo",
    "Sensores internos",
    "Sistema operacional (sysinfo)",
    "CPUID",
    "Privilégios do processo",
    "Sensores da CPU e da placa-mãe",
];
/// Leituras que chegam ao mesmo driver. Se uma trava, as outras do grupo também
/// ficam desligadas, para não travar o computador de novo.
const FAMILIES: [&[&str]; 6] = [
    &[
        "Identificação de discos",
        "Temperatura de discos",
        "Armazenamento",
    ],
    &["Zonas térmicas ACPI", "Zonas térmicas"],
    &["Energia e bateria", "Energia"],
    &["Configuration Manager", "Lista de dispositivos"],
    &[
        "Contadores de desempenho",
        "Medidor de energia",
        "Processador",
    ],
    &[
        "Contadores de GPU",
        "DXGI",
        "Placas de vídeo",
        "Uso por aplicativo",
    ],
];
/// Tempo entre duas consultas, para um travamento atrasado apontar a certa.
const SETTLE: Duration = Duration::from_millis(1_500);
/// Uma consulta sem resposta deixa de segurar as outras.
const PATIENCE: Duration = Duration::from_secs(20);
/// Um travamento neste prazo ainda é atribuído às leituras recém-liberadas.
const PROBATION: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Record {
    /// A pessoa aceitou testar as leituras.
    consent: bool,
    approved: Vec<String>,
    blocked: Vec<String>,
    /// Consultas em andamento, da mais antiga para a mais nova.
    trying: Vec<String>,
    /// Sessão com leituras recém-liberadas, ainda sem terminar bem.
    probation: bool,
}

impl Record {
    /// Conclui o que aconteceu na sessão anterior. Devolve se uma leitura
    /// explica o fim dela.
    fn recover(&mut self) -> bool {
        let explained = !self.trying.is_empty() || self.probation;
        if let Some(culprit) = self.trying.pop() {
            tracing::warn!(
                leitura = culprit,
                "a sessão anterior parou durante esta leitura"
            );
            self.blocked.push(culprit);
        } else if self.probation {
            tracing::warn!("a sessão anterior parou logo depois de liberar as leituras");
            self.consent = false;
            self.approved.clear();
        }
        self.trying.clear();
        self.probation = false;
        explained
    }
}

fn related(one: &str, other: &str) -> bool {
    let family = |names: &&[&str]| names.contains(&one) && names.contains(&other);
    one == other || FAMILIES.iter().any(family)
}

struct Trial {
    path: Option<PathBuf>,
    record: Record,
    /// Uma leitura parou a sessão anterior.
    recovered: bool,
    /// Quem está em teste e desde quando.
    turn: Option<(ThreadId, Instant)>,
    probation_since: Option<Instant>,
    closing: bool,
}

static TRIAL: Mutex<Option<Trial>> = Mutex::new(None);
static NEXT: Condvar = Condvar::new();

fn lock() -> MutexGuard<'static, Option<Trial>> {
    TRIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Trial {
    fn save(&self) {
        let Some(path) = &self.path else { return };
        // Só vale se chegar ao disco antes de um travamento.
        let write = || -> io::Result<()> {
            let draft = path.with_extension("novo");
            let mut file = File::create(&draft)?;
            file.write_all(&serde_json::to_vec_pretty(&self.record)?)?;
            file.sync_all()?;
            drop(file);
            fs::rename(draft, path)
        };
        if let Err(error) = write() {
            tracing::warn!(%error, "andamento do modo seguro não gravado");
        }
    }

    fn occupied(&self) -> bool {
        self.turn
            .is_some_and(|(_, since)| since.elapsed() < PATIENCE)
    }

    /// `None` se a leitura pode entrar em teste.
    fn refusal(&self, name: &str) -> Option<Refusal> {
        if self.record.blocked.iter().any(|b| related(b, name)) {
            Some(Refusal::Blocked)
        } else if self.closing || (!self.record.consent && !BASIC.contains(&name)) {
            Some(Refusal::Waiting)
        } else {
            None
        }
    }
}

/// Por que uma leitura não foi feita.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// O computador parou durante ela.
    Blocked,
    /// Falta a pessoa autorizar.
    Waiting,
}

impl From<Refusal> for CollectorError {
    fn from(refusal: Refusal) -> Self {
        Self::Temporary(refusal.text().into())
    }
}

impl Refusal {
    pub fn text(self) -> &'static str {
        match self {
            Self::Blocked => {
                "desligada, porque o computador travou nesta leitura ou em uma parecida"
            }
            Self::Waiting => "ainda não testada, por causa do modo seguro",
        }
    }
}

/// Liga o modo seguro, com o registro guardado em `path`.
pub fn start(path: Option<PathBuf>) {
    let text = path.as_ref().and_then(|path| fs::read_to_string(path).ok());
    let mut record: Record = text
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    tracing::info!(?record, "modo seguro");
    let recovered = record.recover();
    let trial = Trial {
        path,
        record,
        recovered,
        turn: None,
        probation_since: None,
        closing: false,
    };
    trial.save();
    *lock() = Some(trial);
}

/// O programa terminou normalmente.
pub fn finish() {
    if let Some(trial) = lock().as_mut() {
        trial.closing = true;
        trial.record.trying.clear();
        trial.record.probation = false;
        trial.save();
    }
    NEXT.notify_all();
}

/// Encerra o período de observação quando ele passa sem problemas.
pub fn tick() {
    let mut guard = lock();
    let Some(trial) = guard.as_mut() else { return };
    let over = |since: Instant| since.elapsed() >= PROBATION;
    if trial.record.trying.is_empty() && trial.probation_since.is_some_and(over) {
        trial.probation_since = None;
        trial.record.probation = false;
        trial.save();
    }
}

/// Leitura em teste. Ao sair de escopo, é considerada boa.
pub struct Pass {
    name: Option<&'static str>,
    nested: bool,
}

/// Espera a vez da leitura `name`. A mesma thread pode pedir outra dentro dela.
pub fn enter(name: &'static str) -> Result<Pass, Refusal> {
    let free = Pass {
        name: None,
        nested: false,
    };
    let me = thread::current().id();
    let mut guard = lock();
    loop {
        let Some(trial) = guard.as_mut() else {
            return Ok(free);
        };
        if let Some(refusal) = trial.refusal(name) {
            return Err(refusal);
        }
        if trial.record.approved.iter().any(|a| a == name) {
            return Ok(free);
        }
        let nested = trial.turn.is_some_and(|(holder, _)| holder == me);
        if nested && trial.record.trying.iter().any(|t| t == name) {
            return Ok(free);
        }
        if nested || !trial.occupied() {
            tracing::info!(leitura = name, "testando");
            trial.record.trying.push(name.into());
            if !nested {
                trial.turn = Some((me, Instant::now()));
            }
            if !BASIC.contains(&name) {
                trial.record.probation = true;
                trial.probation_since = Some(Instant::now());
            }
            trial.save();
            return Ok(Pass {
                name: Some(name),
                nested,
            });
        }
        let wait = NEXT.wait_timeout(guard, Duration::from_millis(500));
        guard = wait.unwrap_or_else(PoisonError::into_inner).0;
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        let Some(name) = self.name else { return };
        if !BASIC.contains(&name) {
            thread::sleep(SETTLE);
        }
        let me = thread::current().id();
        if let Some(trial) = lock().as_mut() {
            trial.record.trying.retain(|other| other != name);
            if !trial.record.approved.iter().any(|a| a == name) {
                trial.record.approved.push(name.into());
            }
            let mine = trial.turn.is_some_and(|(holder, _)| holder == me);
            if mine && !self.nested {
                trial.turn = None;
            }
            trial.save();
        }
        NEXT.notify_all();
    }
}

/// O que a interface mostra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub consent: bool,
    /// Leitura em teste agora.
    pub trying: Option<String>,
    pub approved: usize,
    pub blocked: Vec<String>,
}

/// `None` fora do modo seguro.
pub fn summary() -> Option<Summary> {
    let guard = lock();
    let trial = guard.as_ref()?;
    Some(Summary {
        consent: trial.record.consent,
        trying: trial.record.trying.last().cloned(),
        approved: trial.record.approved.len(),
        blocked: trial.record.blocked.clone(),
    })
}

/// Se foi uma leitura, e não a janela, que parou a sessão anterior.
pub fn explains_last_failure() -> bool {
    lock().as_ref().is_some_and(|trial| trial.recovered)
}

/// Se alguma leitura está em teste e dentro do prazo.
pub fn is_busy() -> bool {
    lock().as_ref().is_some_and(Trial::occupied)
}

/// A pessoa autorizou testar as leituras que faltam.
pub fn consent() {
    change(|record| record.consent = true);
}

/// Libera um novo teste das leituras desligadas.
pub fn retry() {
    change(|record| record.blocked.clear());
}

fn change(edit: impl FnOnce(&mut Record)) {
    if let Some(trial) = lock().as_mut() {
        edit(&mut trial.record);
        trial.save();
    }
    NEXT.notify_all();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_reading_takes_the_blame() {
        let mut record = Record {
            consent: true,
            approved: vec!["Rede".into()],
            trying: vec!["Placas de vídeo".into(), "NVIDIA NVML".into()],
            probation: true,
            ..Record::default()
        };
        assert!(record.recover());
        assert_eq!(record.blocked, ["NVIDIA NVML"]);
        assert_eq!(record.approved, ["Rede"]);
        assert!(record.consent && record.trying.is_empty());
    }

    #[test]
    fn readings_of_the_same_driver_are_blocked_together() {
        assert!(related("Armazenamento", "Identificação de discos"));
        assert!(related("Rede", "Rede"));
        assert!(!related("Rede", "Armazenamento"));
    }

    /// Um nome trocado em outro arquivo desfaria o grupo sem aviso.
    #[cfg(windows)]
    #[test]
    fn the_names_of_the_families_exist() {
        let collectors = crate::collectors::all(Default::default());
        let mut names: Vec<_> = collectors.iter().map(|c| c.info().name).collect();
        names.extend(crate::platform::probes().iter().map(|p| p.name));
        names.push("Lista de dispositivos");
        for name in FAMILIES.iter().copied().flatten().chain(&BASIC) {
            assert!(names.contains(name), "{name}");
        }
    }

    #[test]
    fn a_late_freeze_withdraws_the_consent() {
        let mut record = Record {
            consent: true,
            approved: vec!["Rede".into()],
            probation: true,
            ..Record::default()
        };
        assert!(record.recover());
        assert_eq!(record, Record::default());
    }
}
