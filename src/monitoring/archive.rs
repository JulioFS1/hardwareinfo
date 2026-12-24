//! Histórico guardado em disco: resumo por minuto dos indicadores com gráfico e
//! registro de alertas, em um arquivo SQLite. Todo acesso fica em uma thread.

use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use chrono::{DateTime, TimeDelta, Utc};
use rusqlite::{Connection, Transaction, params};

use super::{
    history::{Point, Stats},
    scheduler::Notify,
};
use crate::core::metrics::{MetricSample, Unit, metric};

/// Indicador guardado. O nome do componente faz parte da chave porque a posição
/// de um disco pode mudar entre uma inicialização e outra.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    pub device: String,
    pub metric: String,
    pub name: String,
}

/// Resumo de um minuto.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Minute {
    start: i64,
    min: f64,
    max: f64,
    sum: f64,
    count: u32,
}

impl Minute {
    fn new(start: i64, value: f64) -> Self {
        Self {
            start,
            min: value,
            max: value,
            sum: value,
            count: 1,
        }
    }

    fn add(&mut self, value: f64) {
        self.min = self.min.min(value);
        self.max = self.max.max(value);
        self.sum += value;
        self.count += 1;
    }
}

struct Entry {
    key: Key,
    unit: Unit,
    minute: Minute,
}

/// Alerta como fica no arquivo. O conteúdo é do módulo de alertas.
#[derive(Debug, Clone, PartialEq)]
pub struct AlertRecord {
    pub started: DateTime<Utc>,
    pub rule: u32,
    pub json: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    pub key: Key,
    pub unit: Unit,
    pub points: VecDeque<Point>,
    pub stats: Stats,
}

/// Período pedido, já dividido em pontos.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct History {
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
    pub series: Vec<Series>,
}

/// Energia que um componente usou em um quarto de hora.
#[derive(Debug, Clone, PartialEq)]
pub struct Energy {
    pub start: DateTime<Utc>,
    pub name: String,
    pub watt_hours: f64,
    /// Minutos com leitura.
    pub minutes: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Size {
    pub bytes: u64,
    /// Minuto mais antigo guardado, em segundos desde 1970.
    pub oldest: Option<i64>,
}

enum Request {
    Record(Vec<Entry>),
    Alert(AlertRecord),
    ForgetAlerts,
    Query {
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        points: u32,
        reply: Sender<Result<History, String>>,
    },
    Energy {
        from: DateTime<Utc>,
        reply: Sender<Result<Vec<Energy>, String>>,
    },
    Keep(TimeDelta),
    Clear,
}

#[derive(Debug)]
pub enum Reply {
    Size(Size),
    Alerts(Vec<AlertRecord>),
    Failed(String),
}

/// Consulta em andamento.
pub struct Query<T = History>(Receiver<Result<T, String>>);

impl<T> Query<T> {
    pub fn poll(&self) -> Option<Result<T, String>> {
        match self.0.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err("o histórico em disco não está disponível".into()))
            }
        }
    }
}

pub struct Archive {
    requests: Option<Sender<Request>>,
    replies: Receiver<Reply>,
    thread: Option<JoinHandle<()>>,
    open: HashMap<Key, (Unit, Minute)>,
}

impl Archive {
    pub fn start(path: PathBuf, keep: TimeDelta, notify: Notify) -> Self {
        let (requests, received) = mpsc::channel();
        let (sender, replies) = mpsc::channel();
        let spawned = thread::Builder::new()
            .name("historico".into())
            .spawn(move || {
                let reply = |reply| {
                    let _ = sender.send(reply);
                    notify();
                };
                if let Err(error) = run(&path, keep, &received, &notify, &reply) {
                    tracing::warn!(%error, "histórico em disco indisponível");
                    reply(Reply::Failed(error.to_string()));
                }
            });
        if let Err(error) = &spawned {
            tracing::warn!(%error, "não foi possível iniciar o histórico em disco");
        }
        Self {
            requests: Some(requests),
            replies,
            thread: spawned.ok(),
            open: HashMap::new(),
        }
    }

    fn send(&self, request: Request) {
        // Sem a thread, a falha já foi informada por `Reply::Failed`.
        if let Some(requests) = &self.requests {
            let _ = requests.send(request);
        }
    }

    pub fn try_replies(&self) -> impl Iterator<Item = Reply> {
        self.replies.try_iter()
    }

    /// Acrescenta uma leitura ao minuto em curso.
    pub fn add(&mut self, key: Key, sample: &MetricSample) {
        let Some(value) = sample.number() else {
            return;
        };
        let start = sample.timestamp.timestamp().div_euclid(60) * 60;
        match self.open.get_mut(&key) {
            Some((_, minute)) if minute.start == start => minute.add(value),
            // Uma leitura fora de ordem não reabre um minuto já gravado.
            Some((_, minute)) if minute.start > start => {}
            _ => {
                let minute = Minute::new(start, value);
                let before = self.open.insert(key.clone(), (sample.unit, minute));
                if let Some((unit, minute)) = before {
                    self.send(Request::Record(vec![Entry { key, unit, minute }]));
                }
            }
        }
    }

    /// Grava ou atualiza um alerta.
    pub fn save_alert(&self, record: AlertRecord) {
        self.send(Request::Alert(record));
    }

    pub fn forget_alerts(&self) {
        self.send(Request::ForgetAlerts);
    }

    pub fn query(&self, from: DateTime<Utc>, to: DateTime<Utc>, points: u32) -> Query {
        let (reply, receiver) = mpsc::channel();
        self.send(Request::Query {
            from,
            to,
            points,
            reply,
        });
        Query(receiver)
    }

    /// Energia de cada componente que informa o próprio consumo.
    pub fn energy(&self, from: DateTime<Utc>) -> Query<Vec<Energy>> {
        let (reply, receiver) = mpsc::channel();
        self.send(Request::Energy { from, reply });
        Query(receiver)
    }

    pub fn keep(&self, time: TimeDelta) {
        self.send(Request::Keep(time));
    }

    pub fn clear(&mut self) {
        self.open.clear();
        self.send(Request::Clear);
    }
}

impl Drop for Archive {
    /// Grava os minutos em curso e espera a thread terminar.
    fn drop(&mut self) {
        let open = std::mem::take(&mut self.open).into_iter();
        let entries = open.map(|(key, (unit, minute))| Entry { key, unit, minute });
        self.send(Request::Record(entries.collect()));
        self.requests = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

const SCHEMA: &str = "
    PRAGMA journal_mode = WAL;
    PRAGMA synchronous = NORMAL;
    PRAGMA auto_vacuum = INCREMENTAL;
    CREATE TABLE IF NOT EXISTS series (
        id INTEGER PRIMARY KEY,
        device TEXT NOT NULL,
        metric TEXT NOT NULL,
        name TEXT NOT NULL,
        unit TEXT NOT NULL,
        UNIQUE (device, metric, name)
    );
    CREATE TABLE IF NOT EXISTS minutes (
        series INTEGER NOT NULL REFERENCES series (id),
        start INTEGER NOT NULL,
        min REAL NOT NULL,
        max REAL NOT NULL,
        sum REAL NOT NULL,
        count INTEGER NOT NULL,
        PRIMARY KEY (series, start)
    ) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS alerts (
        started INTEGER NOT NULL,
        rule INTEGER NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (started, rule)
    ) WITHOUT ROWID;
";

/// Alertas devolvidos ao abrir.
const ALERTS: u32 = 200;

const PURGE_INTERVAL: Duration = Duration::from_secs(3_600);

fn run(
    path: &Path,
    mut keep: TimeDelta,
    requests: &Receiver<Request>,
    notify: &Notify,
    reply: &impl Fn(Reply),
) -> rusqlite::Result<()> {
    if let Some(parent) = path.parent() {
        // Se falhar, abrir o arquivo explica o motivo.
        let _ = std::fs::create_dir_all(parent);
    }
    let mut database = open(path)?;
    purge(&database, keep)?;
    let mut purged = Instant::now();
    reply(Reply::Alerts(alerts(&database)?));
    reply(Reply::Size(size(&database)?));
    // O que chega junto é gravado de uma vez, para poupar o disco.
    while let Ok(first) = requests.recv() {
        let mut batch = vec![first];
        if matches!(batch[0], Request::Record(_)) {
            thread::sleep(Duration::from_millis(50));
        }
        batch.extend(requests.try_iter());
        let (mut changed, mut keep_changed) = (false, false);
        let mut transaction = database.transaction()?;
        for request in batch {
            match request {
                Request::Record(entries) => {
                    entries.iter().try_for_each(|e| record(&transaction, e))?;
                    changed |= !entries.is_empty();
                }
                Request::Alert(alert) => {
                    transaction.execute(
                        "INSERT OR REPLACE INTO alerts (started, rule, json) VALUES (?1, ?2, ?3)",
                        params![alert.started.timestamp_millis(), alert.rule, alert.json],
                    )?;
                }
                Request::ForgetAlerts => {
                    transaction.execute("DELETE FROM alerts", [])?;
                }
                Request::Query {
                    from,
                    to,
                    points,
                    reply,
                } => {
                    let found = query(&transaction, from, to, points);
                    let _ = reply.send(found.map_err(|error| error.to_string()));
                    notify();
                }
                Request::Energy { from, reply } => {
                    let found = energy(&transaction, from);
                    let _ = reply.send(found.map_err(|error| error.to_string()));
                    notify();
                }
                Request::Keep(time) => {
                    keep = time;
                    (changed, keep_changed) = (true, true);
                }
                Request::Clear => {
                    transaction.execute_batch(
                        "DELETE FROM minutes; DELETE FROM series; DELETE FROM alerts;",
                    )?;
                    // Só depois de confirmar a limpeza o espaço pode ser devolvido.
                    transaction.commit()?;
                    database.execute_batch("PRAGMA incremental_vacuum;")?;
                    transaction = database.transaction()?;
                    changed = true;
                }
            }
        }
        transaction.commit()?;
        if changed {
            if keep_changed || purged.elapsed() > PURGE_INTERVAL {
                purge(&database, keep)?;
                purged = Instant::now();
            }
            reply(Reply::Size(size(&database)?));
        }
    }
    Ok(())
}

/// Abre o arquivo. Um arquivo danificado é guardado com outro nome.
fn open(path: &Path) -> rusqlite::Result<Connection> {
    let connect = || {
        let database = Connection::open(path)?;
        database.busy_timeout(Duration::from_secs(5))?;
        // Precisa vir antes da primeira tabela para valer.
        database.execute_batch("PRAGMA auto_vacuum = INCREMENTAL;")?;
        database.execute_batch(SCHEMA)?;
        Ok(database)
    };
    connect().or_else(|error: rusqlite::Error| {
        use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
        if !matches!(
            error.sqlite_error_code(),
            Some(DatabaseCorrupt | NotADatabase)
        ) {
            return Err(error);
        }
        tracing::warn!(%error, "histórico danificado, começando outro");
        if std::fs::rename(path, path.with_extension("invalido.db")).is_err() {
            return Err(error);
        }
        connect()
    })
}

fn record(transaction: &Transaction<'_>, entry: &Entry) -> rusqlite::Result<()> {
    let Entry { key, unit, minute } = entry;
    transaction
        .prepare_cached(
            "INSERT OR IGNORE INTO series (device, metric, name, unit) VALUES (?1, ?2, ?3, ?4)",
        )?
        .execute(params![key.device, key.metric, key.name, unit.name()])?;
    // O mesmo minuto pode ter sido começado antes de o aplicativo reabrir.
    transaction
        .prepare_cached(
            "INSERT INTO minutes (series, start, min, max, sum, count)
             SELECT id, ?4, ?5, ?6, ?7, ?8 FROM series
             WHERE device = ?1 AND metric = ?2 AND name = ?3
             ON CONFLICT (series, start) DO UPDATE SET
                 min = min(min, excluded.min),
                 max = max(max, excluded.max),
                 sum = sum + excluded.sum,
                 count = count + excluded.count",
        )?
        .execute(params![
            key.device,
            key.metric,
            key.name,
            minute.start,
            minute.min,
            minute.max,
            minute.sum,
            minute.count
        ])?;
    Ok(())
}

fn query(
    transaction: &Transaction<'_>,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    points: u32,
) -> rusqlite::Result<History> {
    let span = (to - from).num_seconds().max(60);
    let minutes = (span / i64::from(points.max(1)) / 60).max(1);
    let step = minutes * 60;
    let mut statement = transaction.prepare_cached(
        "SELECT device, metric, name, unit, start / ?3 * ?3 AS slot,
                min(min), max(max), sum(sum), sum(count)
         FROM minutes JOIN series ON series.id = minutes.series
         WHERE start >= ?1 AND start <= ?2
         GROUP BY series.id, slot ORDER BY device, metric, name, slot",
    )?;
    let mut rows = statement.query(params![from.timestamp(), to.timestamp(), step])?;
    let mut found: BTreeMap<Key, (Unit, Vec<Minute>)> = BTreeMap::new();
    while let Some(row) = rows.next()? {
        let key = Key {
            device: row.get(0)?,
            metric: row.get(1)?,
            name: row.get(2)?,
        };
        let unit: String = row.get(3)?;
        let slot = Minute {
            start: row.get(4)?,
            min: row.get(5)?,
            max: row.get(6)?,
            sum: row.get(7)?,
            count: row.get(8)?,
        };
        let entry = found.entry(key);
        let entry = entry.or_insert_with(|| (Unit::named(&unit), Vec::new()));
        entry.1.push(slot);
    }
    let series = found.into_iter().filter_map(|(key, (unit, slots))| {
        let stats = stats(&slots)?;
        let points = spread(&slots, step);
        Some(Series {
            key,
            unit,
            points,
            stats,
        })
    });
    Ok(History {
        from,
        to,
        series: series.collect(),
    })
}

/// Potência média de cada minuto, somada ao longo do tempo.
fn energy(transaction: &Transaction<'_>, from: DateTime<Utc>) -> rusqlite::Result<Vec<Energy>> {
    let mut statement = transaction.prepare_cached(
        "SELECT start / 900 * 900 AS slot, name, sum(sum / count) / 60.0, count(*)
         FROM minutes JOIN series ON series.id = minutes.series
         WHERE metric IN (?1, ?2) AND start >= ?3
         GROUP BY series.id, slot ORDER BY slot",
    )?;
    let sources = [metric::CPU_POWER.0, metric::GPU_POWER.0];
    let rows = statement.query_map(params![sources[0], sources[1], from.timestamp()], |row| {
        Ok(Energy {
            start: DateTime::from_timestamp(row.get(0)?, 0).unwrap_or_default(),
            name: row.get(1)?,
            watt_hours: row.get(2)?,
            minutes: row.get(3)?,
        })
    })?;
    rows.collect()
}

fn stats(slots: &[Minute]) -> Option<Stats> {
    let (first, rest) = slots.split_first()?;
    let total = rest.iter().fold(*first, |a, b| Minute {
        start: a.start,
        min: a.min.min(b.min),
        max: a.max.max(b.max),
        sum: a.sum + b.sum,
        count: a.count + b.count,
    });
    Some(Stats {
        min: total.min,
        max: total.max,
        average: total.sum / f64::from(total.count),
    })
}

/// Média de cada intervalo, com uma lacuna onde o aplicativo esteve fechado.
fn spread(slots: &[Minute], step: i64) -> VecDeque<Point> {
    let mut points = VecDeque::with_capacity(slots.len());
    let mut previous = None;
    for slot in slots {
        let at = |start: i64| DateTime::from_timestamp(start, 0).unwrap_or_default();
        if previous.is_some_and(|previous| slot.start - previous > step) {
            points.push_back(Point {
                at: at(slot.start - step),
                value: None,
            });
        }
        previous = Some(slot.start);
        points.push_back(Point {
            at: at(slot.start),
            value: Some(slot.sum / f64::from(slot.count)),
        });
    }
    points
}

fn purge(database: &Connection, keep: TimeDelta) -> rusqlite::Result<()> {
    let limit = Utc::now() - keep;
    // Assim a chave primária localiza as linhas, sem percorrer a tabela.
    let removed = database.execute(
        "DELETE FROM minutes WHERE (series, start) IN (
             SELECT series.id, old.start FROM series
             JOIN minutes AS old ON old.series = series.id AND old.start < ?1)",
        [limit.timestamp()],
    )?;
    database.execute(
        "DELETE FROM alerts WHERE started < ?1",
        [limit.timestamp_millis()],
    )?;
    if removed > 0 {
        database.execute_batch("PRAGMA incremental_vacuum;")?;
    }
    Ok(())
}

fn alerts(database: &Connection) -> rusqlite::Result<Vec<AlertRecord>> {
    let sql = "SELECT started, rule, json FROM alerts ORDER BY started DESC LIMIT ?1";
    let mut statement = database.prepare(sql)?;
    let rows = statement.query_map([ALERTS], |row| {
        Ok(AlertRecord {
            started: DateTime::from_timestamp_millis(row.get(0)?).unwrap_or_default(),
            rule: row.get(1)?,
            json: row.get(2)?,
        })
    })?;
    rows.collect()
}

fn size(database: &Connection) -> rusqlite::Result<Size> {
    let pages: i64 = database.query_row("PRAGMA page_count", [], |row| row.get(0))?;
    let page: i64 = database.query_row("PRAGMA page_size", [], |row| row.get(0))?;
    let oldest = database.query_row(
        // Uma busca por série, em vez de percorrer a tabela inteira.
        "SELECT min(first) FROM (SELECT
             (SELECT min(start) FROM minutes WHERE minutes.series = series.id) AS first
         FROM series)",
        [],
        |row| row.get(0),
    )?;
    Ok(Size {
        bytes: (pages * page).unsigned_abs(),
        oldest,
    })
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::Arc};

    use super::*;
    use crate::core::metrics::{DeviceId, Origin, Source};

    struct File(PathBuf);

    impl File {
        fn new(name: &str) -> Self {
            let folder = format!("hm-historico-{name}-{}", std::process::id());
            Self(std::env::temp_dir().join(folder))
        }

        fn start(&self) -> Archive {
            let keep = TimeDelta::days(2);
            Archive::start(self.0.join("historico.db"), keep, Arc::new(|| {}))
        }
    }

    impl Drop for File {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn key() -> Key {
        Key {
            device: "cpu0".into(),
            metric: "cpu.usage".into(),
            name: "Processador".into(),
        }
    }

    fn add(archive: &mut Archive, at: DateTime<Utc>, value: f64) {
        let mut sample = MetricSample::new(
            DeviceId::CPU,
            metric::CPU_USAGE,
            Unit::Percent,
            Source::OperatingSystem,
            Origin::Measured,
            value,
        );
        sample.timestamp = at;
        archive.add(key(), &sample);
    }

    fn read(archive: &Archive, from: DateTime<Utc>, to: DateTime<Utc>, points: u32) -> History {
        wait(&archive.query(from, to, points))
    }

    fn wait<T>(query: &Query<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(result) = query.poll() {
                return result.unwrap();
            }
            assert!(Instant::now() < deadline, "sem resposta");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Início do minuto atual, menos alguns minutos.
    fn minutes_ago(minutes: i64) -> DateTime<Utc> {
        let now = Utc::now().timestamp() / 60 * 60;
        DateTime::from_timestamp(now - minutes * 60, 0).unwrap()
    }

    #[test]
    fn readings_survive_reopening_and_gaps_stay_gaps() {
        let file = File::new("reabrir");
        let second = TimeDelta::seconds(1);
        let mut archive = file.start();
        add(&mut archive, minutes_ago(10), 10.0);
        add(&mut archive, minutes_ago(10) + second, 30.0);
        drop(archive);
        let mut archive = file.start();
        // O mesmo minuto continua de onde parou.
        add(&mut archive, minutes_ago(10) + second * 2, 50.0);
        add(&mut archive, minutes_ago(9), 40.0);
        add(&mut archive, minutes_ago(3), 60.0);
        drop(archive);

        let archive = file.start();
        let found = read(&archive, minutes_ago(20), minutes_ago(0), 600);
        assert_eq!(found.series.len(), 1);
        let series = &found.series[0];
        assert_eq!((&series.key, series.unit), (&key(), Unit::Percent));
        let values: Vec<_> = series.points.iter().map(|p| p.value).collect();
        assert_eq!(values, [Some(30.0), Some(40.0), None, Some(60.0)]);
        assert_eq!((series.stats.min, series.stats.max), (10.0, 60.0));
        assert_eq!(series.stats.average, 38.0);
        // Menos pontos: os minutos são reunidos, sem perder os extremos.
        let found = read(&archive, minutes_ago(20), minutes_ago(0), 2);
        assert!(found.series[0].points.len() <= 3);
        assert_eq!(found.series[0].stats.max, 60.0);
    }

    #[test]
    fn old_data_is_removed_and_everything_can_be_cleared() {
        let file = File::new("limpeza");
        let mut archive = file.start();
        let old = Utc::now() - TimeDelta::days(5);
        add(&mut archive, old, 1.0);
        add(&mut archive, minutes_ago(1), 2.0);
        archive.save_alert(AlertRecord {
            started: minutes_ago(1),
            rule: 1,
            json: "{}".into(),
        });
        drop(archive);
        let mut archive = file.start();
        let found = read(&archive, old - TimeDelta::days(1), Utc::now(), 600);
        assert_eq!(found.series[0].points.len(), 1);
        let replies = |archive: &Archive| -> Vec<_> { archive.try_replies().collect() };
        let alerts = replies(&archive);
        assert!(
            alerts
                .iter()
                .any(|r| matches!(r, Reply::Alerts(list) if list.len() == 1))
        );
        archive.clear();
        assert!(read(&archive, old, Utc::now(), 600).series.is_empty());
    }

    #[test]
    fn energy_adds_the_average_power_of_each_minute() {
        let file = File::new("energia");
        let mut archive = file.start();
        for (minute, watts) in [(3, 50.0), (3, 70.0), (2, 120.0)] {
            let mut sample = MetricSample::new(
                DeviceId::CPU,
                metric::CPU_POWER,
                Unit::Watt,
                Source::OperatingSystem,
                Origin::Measured,
                watts,
            );
            sample.timestamp = minutes_ago(minute);
            let key = Key {
                metric: metric::CPU_POWER.0.into(),
                ..key()
            };
            archive.add(key, &sample);
        }
        add(&mut archive, minutes_ago(2), 99.0);
        drop(archive);
        let archive = file.start();
        let query = archive.energy(minutes_ago(60));
        let found = wait(&query);
        // Um minuto a 60 W e outro a 120 W. O uso, em porcentagem, não entra.
        let total: f64 = found.iter().map(|slot| slot.watt_hours).sum();
        assert!((total - 3.0).abs() < 1e-9);
        assert_eq!(found.iter().map(|slot| slot.minutes).sum::<u32>(), 2);
    }

    #[test]
    fn a_damaged_file_is_kept_aside() {
        let file = File::new("danificado");
        fs::create_dir_all(&file.0).unwrap();
        fs::write(file.0.join("historico.db"), vec![7; 8192]).unwrap();
        let archive = file.start();
        assert!(
            read(&archive, minutes_ago(5), Utc::now(), 10)
                .series
                .is_empty()
        );
        assert!(file.0.join("historico.invalido.db").exists());
    }
}
