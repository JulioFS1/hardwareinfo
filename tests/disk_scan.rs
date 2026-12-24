//! Análise de espaço em pastas reais.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use hardware_monitor::{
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
