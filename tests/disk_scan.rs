//! Análise de espaço em pastas reais.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use hardware_monitor::{
    app::disk_usage::{DiskUsage, Target},
    core::{
        disk_usage::{NodeKind, SMALL_FILE, Tree},
        error::CollectorError,
    },
    monitoring::disk_scan::{DiskScan, ScanResult},
};

fn scan(targets: Vec<PathBuf>, limit: Duration) -> Result<ScanResult, CollectorError> {
    let scan = DiskScan::start(targets, Arc::new(|| {}));
    let deadline = Instant::now() + limit;
    loop {
        if let Some(result) = scan.poll() {
            return result;
        }
        assert!(Instant::now() < deadline, "a análise não terminou");
        thread::sleep(Duration::from_millis(5));
    }
}

/// Pasta temporária, apagada no fim do teste.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("hm-{name}-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write(path: &Path, size: u64) {
    // Bytes variados: um arquivo de zeros poderia ser guardado sem ocupar espaço.
    let data: Vec<u8> = (0..size).map(|n| (n % 251) as u8).collect();
    let mut file = fs::File::create(path).unwrap();
    std::io::Write::write_all(&mut file, &data).unwrap();
    file.sync_all().unwrap();
}

#[test]
fn folders_files_and_hard_links_are_measured() {
    let folder = Folder::new("analise");
    let deep = folder.0.join("jogos").join("ação");
    fs::create_dir_all(&deep).unwrap();
    write(&deep.join("dados.bin"), 3 * SMALL_FILE);
    fs::hard_link(deep.join("dados.bin"), folder.0.join("mesmo.bin")).unwrap();
    // Mais itens do que cabem em uma única resposta do sistema.
    for index in 0..2_000 {
        let name = format!("um arquivo pequeno com nome comprido {index:05}.txt");
        fs::write(folder.0.join(name), "x").unwrap();
    }

    let result = scan(vec![folder.0.clone()], Duration::from_secs(60)).unwrap();
    let tree = &result.tree;
    let root = tree.get(Tree::ROOT).unwrap();
    // O hard link conta uma vez só.
    assert_eq!(root.files, 2_001);
    let slack = 2_001 * 8 * 1024;
    assert!((3 * SMALL_FILE..=3 * SMALL_FILE + slack).contains(&root.bytes));
    let small = tree
        .children(Tree::ROOT)
        .find(|(_, node)| node.kind == NodeKind::SmallFiles);
    assert_eq!(small.unwrap().1.files, 2_000);
    let (games, _) = tree
        .children(Tree::ROOT)
        .find(|(_, node)| &*node.name == "jogos")
        .unwrap();
    let (action, _) = tree.children(games).next().unwrap();
    assert_eq!(tree.path(action), deep);
}

#[test]
fn several_targets_share_one_root() {
    let (a, b) = (Folder::new("alvo-a"), Folder::new("alvo-b"));
    write(&a.0.join("a.bin"), 2 * SMALL_FILE);
    write(&b.0.join("b.bin"), SMALL_FILE);
    let targets = vec![a.0.clone(), b.0.clone()];
    let result = scan(targets, Duration::from_secs(60)).unwrap();
    let root = result.tree.get(Tree::ROOT).unwrap();
    assert_eq!((root.kind, root.files), (NodeKind::Computer, 2));
    let first = result.tree.children(Tree::ROOT).next().unwrap().0;
    assert_eq!(result.tree.path(first), a.0);
}

#[test]
fn a_missing_target_is_an_error_and_not_an_empty_map() {
    let missing = std::env::temp_dir().join("hm-esta-pasta-nao-existe");
    assert!(scan(vec![missing], Duration::from_secs(60)).is_err());
}

/// Mede um disco inteiro. Roda sob demanda: `cargo test -- --ignored`.
#[test]
#[ignore = "demora e depende do computador"]
fn whole_drive() {
    let root = if cfg!(windows) { r"C:\" } else { "/" };
    let result = scan(vec![root.into()], Duration::from_secs(600)).unwrap();
    let node = result.tree.get(Tree::ROOT).unwrap();
    println!(
        "{} arquivos, {} GiB, {} pastas sem permissão, {:?}",
        node.files,
        node.bytes >> 30,
        result.tree.denied_count(),
        result.elapsed
    );
    assert!(node.bytes > 0);
}

/// Procura arquivos com conteúdo que o Windows lista como se não ocupassem
/// espaço, o que faria o mapa somar menos do que o disco usa.
#[cfg(windows)]
#[test]
#[ignore = "demora e depende do computador"]
fn files_listed_without_allocation() {
    use hardware_monitor::{core::disk_usage::EntryKind, platform::list_dir};

    for root in [r"C:\Windows", r"C:\Program Files", r"C:\ProgramData"] {
        let mut pending = vec![PathBuf::from(root)];
        let (mut files, mut empty, mut hidden, mut allocated) = (0u64, 0u64, 0u64, 0u64);
        let started = Instant::now();
        while let Some(folder) = pending.pop() {
            if started.elapsed() > Duration::from_secs(60) {
                println!("{root}: interrompido por tempo");
                break;
            }
            for entry in list_dir(&folder).unwrap_or_default() {
                let path = folder.join(&entry.name);
                match entry.kind {
                    EntryKind::Folder => pending.push(path),
                    EntryKind::File => {
                        files += 1;
                        allocated += entry.allocated;
                        if entry.allocated == 0 {
                            empty += 1;
                            hidden += fs::metadata(&path).map_or(0, |data| data.len());
                        }
                    }
                    EntryKind::Skipped => {}
                }
            }
        }
        println!(
            "{root}: {files} arquivos, {} MiB alocados; {empty} sem alocação, com {} MiB de conteúdo",
            allocated >> 20,
            hidden >> 20
        );
    }
}

#[test]
fn refreshing_keeps_the_open_folder_and_the_map() {
    let folder = Folder::new("atualizar");
    let inside = folder.0.join("dentro");
    fs::create_dir(&inside).unwrap();
    fs::write(inside.join("a"), vec![1; 100_000]).unwrap();
    let mut disk = DiskUsage::new(Arc::new(|| {}));
    let wait = |disk: &mut DiskUsage| {
        while disk.progress().is_some() {
            thread::sleep(Duration::from_millis(5));
            disk.poll();
        }
    };
    disk.start(Target::Folder(folder.0.clone()));
    wait(&mut disk);
    let opened = |disk: &DiskUsage| {
        let tree = &disk.result.as_ref().unwrap().tree;
        let node = tree.get(disk.current).unwrap();
        (node.name.to_string(), node.files)
    };
    let tree = &disk.result.as_ref().unwrap().tree;
    disk.current = tree.children(Tree::ROOT).next().unwrap().0;
    assert_eq!(opened(&disk), ("dentro".into(), 1));

    fs::write(inside.join("b"), vec![1; 100_000]).unwrap();
    // Fora da pasta aberta: só entra quando a raiz for atualizada.
    fs::write(folder.0.join("c"), vec![1; 100_000]).unwrap();
    disk.refresh();
    assert!(disk.result.is_some());
    wait(&mut disk);
    assert_eq!(opened(&disk), ("dentro".into(), 2));
    let total = |disk: &DiskUsage| {
        let tree = &disk.result.as_ref().unwrap().tree;
        tree.get(Tree::ROOT).unwrap().files
    };
    assert_eq!(total(&disk), 2);

    // A pasta aberta sumiu: volta para a que a continha.
    fs::remove_dir_all(&inside).unwrap();
    disk.refresh();
    wait(&mut disk);
    assert_eq!((disk.current, total(&disk)), (Tree::ROOT, 1));
}

/// O computador de testes tem programas instalados, como o Git.
#[cfg(windows)]
#[test]
#[ignore = "depende dos programas instalados"]
fn installed_programs_are_found() {
    let history = hardware_monitor::platform::program_history();
    let (installs, runs) = (history.installs.len(), history.runs.len());
    println!("{installs} instalações com data e {runs} execuções registradas");
    assert!(installs > 0);
}
