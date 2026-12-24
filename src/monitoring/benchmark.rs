//! Execução dos testes de desempenho, fora da thread da interface.
//!
//! Cada medida repete um trabalho pequeno e completo até o tempo acabar, para
//! responder rápido a um cancelamento.

use std::{
    fs, hint,
    path::{Path, PathBuf},
    sync::{
        Arc, Barrier,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use chrono::Utc;
use sha2::{Digest, Sha256};

use super::{scheduler::Notify, task::Task};
use crate::{
    core::{
        benchmark::{METHOD, Run, Score, Suite, Test},
        error::CollectorError,
        hardware::Field,
    },
    platform::DirectFile,
};

/// Duração de cada medida.
const TIME: Duration = Duration::from_secs(3);

/// O que testar.
pub struct Plan {
    pub suite: Suite,
    pub target: Option<String>,
    /// Pasta do arquivo temporário, no teste de disco.
    pub folder: Option<PathBuf>,
}

pub struct Benchmark {
    pub suite: Suite,
    task: Task<Run>,
    done: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
}

impl Benchmark {
    pub fn start(plan: Plan, notify: Notify) -> Self {
        let done = Arc::new(AtomicUsize::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let context = Context {
            done: done.clone(),
            cancel: cancel.clone(),
            notify: notify.clone(),
            time: TIME,
        };
        Self {
            suite: plan.suite,
            task: Task::start("desempenho", notify, move || run(&plan, &context)),
            done,
            cancel,
        }
    }

    /// Medida em andamento.
    pub fn current(&self) -> Option<Test> {
        let done = self.done.load(Ordering::Relaxed);
        self.suite.tests().get(done).copied()
    }

    pub fn poll(&self) -> Option<Field<Run>> {
        self.task.poll()
    }
}

impl Drop for Benchmark {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

struct Context {
    done: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
    notify: Notify,
    time: Duration,
}

impl Context {
    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn check(&self) -> Field<()> {
        if self.is_cancelled() {
            return Err(CollectorError::Query("teste cancelado".into()));
        }
        Ok(())
    }

    fn finish(&self, scores: &mut Vec<Score>, test: Test, value: f64) -> Field<()> {
        self.check()?;
        scores.push(Score { test, value });
        self.done.fetch_add(1, Ordering::Relaxed);
        (self.notify)();
        Ok(())
    }
}

fn run(plan: &Plan, context: &Context) -> Field<Run> {
    let logical = thread::available_parallelism().map_or(1, usize::from);
    let threads = match plan.suite {
        Suite::Cpu => logical,
        // Mais do que isto já não aumenta a vazão da memória nem a do disco.
        Suite::Memory => logical.min(8),
        Suite::Disk => STREAMS,
    };
    let mut scores = Vec::new();
    match plan.suite {
        Suite::Cpu => cpu(context, threads, &mut scores)?,
        Suite::Memory => memory(context, threads, &mut scores)?,
        Suite::Disk => {
            let folder = plan.folder.as_deref();
            let missing = || CollectorError::Query("nenhuma pasta para o teste".into());
            disk(context, folder.ok_or_else(missing)?, &mut scores)?;
        }
    }
    Ok(Run {
        at: Utc::now(),
        method: METHOD,
        suite: plan.suite,
        target: plan.target.clone(),
        threads,
        scores,
    })
}

/// Trabalho por segundo, somando as threads. `prepare` cria o trabalho de cada
/// uma, que devolve quanto fez a cada volta.
fn rate<W: FnMut() -> f64>(
    context: &Context,
    threads: usize,
    prepare: impl Fn(usize) -> W + Sync,
) -> f64 {
    let barrier = Barrier::new(threads);
    let work = |index| {
        let mut work = prepare(index);
        // A primeira volta aquece caches e clock, e não conta.
        work();
        barrier.wait();
        let start = Instant::now();
        let mut total = 0.0;
        while start.elapsed() < context.time && !context.is_cancelled() {
            total += work();
        }
        total / start.elapsed().as_secs_f64()
    };
    thread::scope(|scope| {
        let work = &work;
        let running: Vec<_> = (0..threads).map(|i| scope.spawn(move || work(i))).collect();
        let rates = running.into_iter().map(|t| t.join().unwrap_or(0.0));
        rates.sum()
    })
}

fn cpu(context: &Context, threads: usize, scores: &mut Vec<Score>) -> Field<()> {
    let steps = [
        (Test::Sha256Single, 1),
        (Test::Sha256All, threads),
        (Test::MatrixSingle, 1),
        (Test::MatrixAll, threads),
        (Test::SortSingle, 1),
        (Test::SortAll, threads),
    ];
    for (test, threads) in steps {
        let value = match test {
            Test::Sha256Single | Test::Sha256All => rate(context, threads, hashing),
            Test::MatrixSingle | Test::MatrixAll => rate(context, threads, matrices),
            _ => rate(context, threads, sorting),
        };
        context.finish(scores, test, value)?;
    }
    Ok(())
}

/// Gerador simples e repetível (SplitMix64).
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }
}

/// SHA-256 de um bloco que cabe no cache L1.
fn hashing(index: usize) -> impl FnMut() -> f64 {
    const BLOCK: usize = 16 * 1024;
    const REPEAT: usize = 64;
    let data = vec![index as u8; BLOCK];
    move || {
        for _ in 0..REPEAT {
            hint::black_box(Sha256::digest(hint::black_box(&data)));
        }
        (BLOCK * REPEAT) as f64
    }
}

/// Multiplicação de matrizes de números de 64 bits, dentro do cache L2.
fn matrices(index: usize) -> impl FnMut() -> f64 {
    const N: usize = 96;
    let mut random = Random(index as u64);
    let mut fill = || -> Vec<f64> { (0..N * N).map(|_| random.next() as f64 / 1e19).collect() };
    let (left, right) = (fill(), fill());
    let mut result = vec![0.0; N * N];
    move || {
        result.fill(0.0);
        let left = hint::black_box(&left);
        for (row, out) in left
            .as_chunks::<N>()
            .0
            .iter()
            .zip(result.as_chunks_mut::<N>().0)
        {
            for (factor, line) in row.iter().zip(right.as_chunks::<N>().0) {
                for (cell, value) in out.iter_mut().zip(line) {
                    *cell += factor * value;
                }
            }
        }
        hint::black_box(&result);
        // Uma soma e uma multiplicação por passo.
        (2 * N * N * N) as f64
    }
}

/// Ordenação de números sorteados: decisões difíceis de prever e memória.
fn sorting(index: usize) -> impl FnMut() -> f64 {
    const ITEMS: usize = 100_000;
    let mut random = Random(index as u64);
    let source: Vec<u64> = (0..ITEMS).map(|_| random.next()).collect();
    let mut list = source.clone();
    move || {
        list.copy_from_slice(&source);
        list.sort_unstable();
        hint::black_box(&list);
        ITEMS as f64
    }
}

/// Memória de cada thread, bem maior que os caches quando somada.
const BUFFER: usize = 64 * 1024 * 1024 / 8;

fn memory(context: &Context, threads: usize, scores: &mut Vec<Score>) -> Field<()> {
    const BYTES: f64 = (BUFFER * 8) as f64;
    // Preenchida antes, porque o Windows só entrega uma página quando é escrita.
    let read = rate(context, threads, |index| {
        let data = vec![index as u64 + 1; BUFFER];
        move || {
            let sum = data.iter().fold(0_u64, |sum, v| sum.wrapping_add(*v));
            hint::black_box(sum);
            BYTES
        }
    });
    context.finish(scores, Test::MemoryRead, read)?;
    let write = rate(context, threads, |_| {
        let mut data = vec![0_u64; BUFFER];
        let mut value = 0;
        move || {
            value += 1;
            data.fill(hint::black_box(value));
            hint::black_box(&data);
            BYTES
        }
    });
    context.finish(scores, Test::MemoryWrite, write)?;
    let copy = rate(context, threads, |index| {
        let source = vec![index as u64 + 1; BUFFER / 2];
        let mut target = vec![0; BUFFER / 2];
        move || {
            target.copy_from_slice(hint::black_box(&source));
            hint::black_box(&target);
            BYTES / 2.0
        }
    });
    context.finish(scores, Test::MemoryCopy, copy)?;
    let hops = rate(context, 1, |_| chasing());
    context.finish(scores, Test::MemoryLatency, 1e9 / hops)
}

/// Segue uma corrente sorteada por toda a memória. Cada passo depende do
/// anterior, então o processador não consegue adiantar a leitura.
fn chasing() -> impl FnMut() -> f64 {
    /// Um elo por linha de cache.
    #[derive(Clone, Copy)]
    #[repr(align(64))]
    struct Link(u32);
    const LINKS: usize = 128 * 1024 * 1024 / 64;
    const HOPS: usize = 200_000;
    let mut links: Vec<Link> = (0..LINKS as u32).map(Link).collect();
    let mut random = Random(7);
    // Algoritmo de Sattolo: uma única volta passa por todos os elos.
    for last in (1..LINKS).rev() {
        links.swap(last, (random.next() % last as u64) as usize);
    }
    let mut at = 0;
    move || {
        for _ in 0..HOPS {
            at = links[at as usize].0;
        }
        hint::black_box(at);
        HOPS as f64
    }
}

/// Leituras ou gravações simultâneas no teste sequencial.
const STREAMS: usize = 4;
const BLOCK: usize = 1024 * 1024;
/// Limite de gravação, para não gastar o SSD à toa.
const FILE: usize = 1024 * BLOCK;
const SMALL: usize = 4096;
/// Um disco lento não chega ao fim do arquivo. O teste lê só o que gravou.
const WRITE_LIMIT: Duration = Duration::from_secs(15);

/// Apaga o arquivo temporário em qualquer saída.
struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        // No Windows, o sistema já o apagou ao fechar.
        let _ = fs::remove_file(&self.0);
    }
}

fn disk(context: &Context, folder: &Path, scores: &mut Vec<Score>) -> Field<()> {
    let failed = |error: std::io::Error| CollectorError::Query(error.to_string());
    let path = folder.join("hardware-monitor-teste.tmp");
    let temporary = Temporary(path.clone());
    // O arquivo existe enquanto este identificador estiver aberto.
    let first = DirectFile::create(&path).map_err(failed)?;
    let open = || DirectFile::open(&path);
    let share = FILE / STREAMS;

    let start = Instant::now();
    let write = |stream: usize| -> std::io::Result<usize> {
        let file = open()?;
        let mut random = Random(stream as u64);
        // Dados sorteados, porque alguns SSDs comprimem o que se repete.
        let mut buffer = Buffer::new(BLOCK);
        buffer.fill(&mut random);
        let mut done = 0;
        while done < share && start.elapsed() < WRITE_LIMIT && !context.is_cancelled() {
            file.write(buffer.bytes(), (stream * share + done) as u64)?;
            done += BLOCK;
        }
        Ok(done)
    };
    let written: Vec<_> = thread::scope(|scope| {
        let write = &write;
        let running: Vec<_> = (0..STREAMS)
            .map(|stream| scope.spawn(move || write(stream)))
            .collect();
        let results = running.into_iter().map(|thread| {
            let stopped = || Err(std::io::Error::other("a gravação parou"));
            thread.join().unwrap_or_else(|_| stopped())
        });
        results.collect::<Result<_, _>>().map_err(failed)
    })?;
    context.check()?;
    first.flush().map_err(failed)?;
    let bytes = written.iter().sum::<usize>() as f64;
    let value = bytes / start.elapsed().as_secs_f64();
    context.finish(scores, Test::DiskWrite, value)?;

    let broken = AtomicBool::new(false);
    let reader = |size: usize| {
        let file = open();
        let mut buffer = Buffer::new(size);
        let broken = &broken;
        move |offset: usize| {
            let read = file.as_ref().map_err(std::io::Error::kind);
            let read = read.and_then(|f| {
                let result = f.read(buffer.bytes_mut(), offset as u64);
                result.map_err(|e| e.kind())
            });
            if read.is_err() {
                broken.store(true, Ordering::Relaxed);
                context.cancel.store(true, Ordering::Relaxed);
                return 0.0;
            }
            size as f64
        }
    };
    let read = rate(context, STREAMS, |stream| {
        let mut read = reader(BLOCK);
        let (length, mut at) = (written[stream].max(BLOCK), 0);
        move || {
            let offset = stream * share + at;
            at = (at + BLOCK) % length;
            read(offset)
        }
    });
    let check = || match broken.load(Ordering::Relaxed) {
        true => Err(CollectorError::Query("a leitura do arquivo falhou".into())),
        false => Ok(()),
    };
    check()?;
    context.finish(scores, Test::DiskRead, read)?;

    let small = rate(context, 1, |_| {
        let mut read = reader(SMALL);
        let mut random = Random(11);
        let written = &written;
        move || {
            let stream = random.next() as usize % STREAMS;
            let blocks = (written[stream] / SMALL).max(1);
            let block = random.next() as usize % blocks;
            read(stream * share + block * SMALL)
        }
    });
    check()?;
    context.finish(scores, Test::DiskRandomRead, small / SMALL as f64)?;
    drop(first);
    drop(temporary);
    Ok(())
}

/// Memória alinhada, como o acesso direto ao disco exige.
struct Buffer {
    data: Vec<u8>,
    start: usize,
    size: usize,
}

impl Buffer {
    fn new(size: usize) -> Self {
        let data = vec![0; size + SMALL];
        let start = data.as_ptr().align_offset(SMALL).min(SMALL);
        Self { data, start, size }
    }

    fn fill(&mut self, random: &mut Random) {
        for chunk in self.bytes_mut().as_chunks_mut::<8>().0 {
            *chunk = random.next().to_le_bytes();
        }
    }

    fn bytes(&self) -> &[u8] {
        &self.data[self.start..self.start + self.size]
    }

    fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.data[self.start..self.start + self.size]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> Context {
        Context {
            done: Arc::default(),
            cancel: Arc::default(),
            notify: Arc::new(|| {}),
            time: Duration::from_millis(30),
        }
    }

    #[test]
    fn every_cpu_test_reports_a_rate() {
        let context = context();
        let mut scores = Vec::new();
        cpu(&context, 2, &mut scores).unwrap();
        let tests: Vec<_> = scores.iter().map(|s| s.test).collect();
        assert_eq!(tests, Suite::Cpu.tests());
        assert!(scores.iter().all(|s| s.value > 0.0));
        assert_eq!(context.done.load(Ordering::Relaxed), 6);
    }

    #[test]
    fn a_cancelled_run_has_no_result() {
        let context = context();
        context.cancel.store(true, Ordering::Relaxed);
        assert!(cpu(&context, 1, &mut Vec::new()).is_err());
    }

    #[test]
    #[ignore = "grava 1 GiB"]
    fn the_disk_test_leaves_nothing_behind() {
        let folder = std::env::temp_dir().join(format!("hm-disco-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let mut scores = Vec::new();
        disk(&context(), &folder, &mut scores).unwrap();
        println!("{scores:?}");
        assert!(scores.iter().all(|s| s.value > 0.0));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        fs::remove_dir(&folder).unwrap();
    }

    #[test]
    #[ignore = "usa 512 MiB de memória"]
    fn memory_is_slower_than_the_cache() {
        let mut scores = Vec::new();
        memory(&context(), 2, &mut scores).unwrap();
        println!("{scores:?}");
        let latency = scores.last().unwrap().value;
        assert!((20.0..2_000.0).contains(&latency));
    }
}
