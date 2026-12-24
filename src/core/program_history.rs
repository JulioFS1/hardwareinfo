//! Datas de instalação e de última execução dos programas, como o Windows as
//! registra, e a ligação delas com os itens de uma análise de espaço.

use std::collections::HashMap;

use chrono::{Local, NaiveDate, NaiveTime};

use super::disk_usage::{NodeId, NodeKind, Tree};

/// Segundos desde 1970.
pub type Timestamp = i64;

/// Programa que registrou a data em que foi instalado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Install {
    pub program: String,
    pub folder: String,
    pub date: NaiveDate,
}

impl Install {
    /// `None` quando faltam dados ou a pasta não é só do programa.
    pub fn parse(program: &str, folder: &str, date: &str) -> Option<Self> {
        let folder = folder.trim().trim_matches('"').trim_end_matches('\\');
        let is_shared = folder.matches('\\').count() == 0
            || ["\\program files", "\\program files (x86)", "\\windows"]
                .iter()
                .any(|shared| folder.to_lowercase().ends_with(shared));
        if program.is_empty() || is_shared {
            return None;
        }
        Some(Self {
            program: program.into(),
            folder: folder.into(),
            date: NaiveDate::parse_from_str(date.trim(), "%Y%m%d").ok()?,
        })
    }

    pub fn timestamp(&self) -> Option<Timestamp> {
        let start = self.date.and_time(NaiveTime::MIN);
        Some(start.and_local_timezone(Local).earliest()?.timestamp())
    }
}

/// Registros lidos do sistema.
#[derive(Debug, Clone, Default)]
pub struct History {
    pub installs: Vec<Install>,
    /// Caminho do executável e última vez em que foi iniciado.
    pub runs: Vec<(String, Timestamp)>,
}

/// Converte um FILETIME. Zero significa que o sistema não tem a data.
pub fn from_filetime(ticks: i64) -> Option<Timestamp> {
    /// Segundos entre 1601, origem do FILETIME, e 1970.
    const EPOCH_OFFSET: i64 = 11_644_473_600;
    (ticks > 0).then(|| ticks / 10_000_000 - EPOCH_OFFSET)
}

/// Desfaz a troca de letras (ROT13) que o Explorer aplica aos nomes.
pub fn rot13(text: &str) -> String {
    let turn = |c: char, first: u8| char::from((c as u8 - first + 13) % 26 + first);
    text.chars()
        .map(|c| match c {
            'a'..='z' => turn(c, b'a'),
            'A'..='Z' => turn(c, b'A'),
            _ => c,
        })
        .collect()
}

/// Última execução em um registro do Explorer (UserAssist).
pub fn user_assist_time(data: &[u8]) -> Option<Timestamp> {
    const LAST_RUN: usize = 60;
    let bytes = data.get(LAST_RUN..LAST_RUN + 8)?.try_into().ok()?;
    from_filetime(i64::from_le_bytes(bytes))
}

pub fn is_program(name: &str) -> bool {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    extension.is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
}

/// Registros ligados aos itens de uma análise.
#[derive(Debug, Clone, Default)]
pub struct Programs {
    installs: HashMap<NodeId, Install>,
    runs: HashMap<NodeId, Timestamp>,
}

impl Programs {
    pub fn new(tree: &Tree, history: History) -> Self {
        let mut found = Self::default();
        for install in history.installs {
            if let Some(id) = locate(tree, &install.folder, true) {
                found.installs.insert(id, install);
            }
        }
        for (path, time) in history.runs {
            if let Some(id) = locate(tree, &path, false) {
                let last = found.runs.entry(id).or_insert(time);
                *last = time.max(*last);
            }
        }
        found
    }

    /// Instalação do programa que é dono da pasta em que o item está.
    pub fn install(&self, tree: &Tree, id: NodeId) -> Option<&Install> {
        let mut next = Some(id);
        while let Some(id) = next {
            if let Some(install) = self.installs.get(&id) {
                return Some(install);
            }
            next = tree.get(id)?.parent();
        }
        None
    }

    pub fn last_run(&self, id: NodeId) -> Option<Timestamp> {
        self.runs.get(&id).copied()
    }
}

/// Procura um caminho na árvore, sem diferenciar maiúsculas. Com
/// `accept_above`, uma pasta que contém o alvo inteiro equivale à raiz.
fn locate(tree: &Tree, path: &str, accept_above: bool) -> Option<NodeId> {
    let path = path.to_lowercase();
    let root = tree.get(Tree::ROOT)?;
    let roots: Vec<_> = if root.kind == NodeKind::Computer {
        tree.children(Tree::ROOT).collect()
    } else {
        vec![(Tree::ROOT, root)]
    };
    for (id, node) in roots {
        let base = node.name.to_lowercase();
        let base = base.trim_end_matches('\\');
        if accept_above && within(base, &path).is_some() {
            return Some(id);
        }
        let Some(rest) = within(&path, base) else {
            continue;
        };
        let mut parts = rest.split('\\').filter(|part| !part.is_empty());
        return parts.try_fold(id, |folder, part| {
            let mut children = tree.children(folder);
            let found = children.find(|(_, node)| node.name.to_lowercase() == part);
            found.map(|(id, _)| id)
        });
    }
    None
}

/// O que sobra de `path` depois de `folder`, se ele estiver dentro dela.
fn within<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let rest = path.strip_prefix(folder)?;
    (rest.is_empty() || rest.starts_with('\\')).then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(root: &str) -> (Tree, NodeId, NodeId) {
        let mut tree = Tree::default();
        let root = tree.add(None, root, NodeKind::Folder, 0, 0);
        let games = tree.add(Some(root), "Jogos", NodeKind::Folder, 0, 0);
        let program = tree.add(Some(games), "Jogo.exe", NodeKind::File, 1, 1);
        tree.finish();
        (tree, games, program)
    }

    fn history(folder: &str) -> History {
        History {
            installs: vec![Install::parse("Jogo", folder, "20250312").unwrap()],
            runs: vec![
                (r"c:\jogos\jogo.EXE".into(), 200),
                (r"C:\Jogos\Jogo.exe".into(), 100),
                (r"C:\Jogos\outro.exe".into(), 300),
            ],
        }
    }

    #[test]
    fn records_are_matched_to_items() {
        let (tree, games, program) = tree(r"C:\");
        let programs = Programs::new(&tree, history(r"C:\JOGOS\"));
        assert_eq!(programs.install(&tree, program).unwrap().program, "Jogo");
        assert!(programs.install(&tree, games).is_some());
        assert!(programs.install(&tree, Tree::ROOT).is_none());
        // Vale a execução mais recente entre as fontes.
        assert_eq!(programs.last_run(program), Some(200));
        assert_eq!(programs.last_run(games), None);
    }

    #[test]
    fn a_target_inside_the_program_folder_belongs_to_it() {
        let (tree, _, program) = tree(r"C:\Programa\dados");
        let programs = Programs::new(&tree, history(r"C:\Programa"));
        assert!(programs.install(&tree, program).is_some());
        let programs = Programs::new(&tree, history(r"C:\Prog"));
        assert!(programs.install(&tree, program).is_none());
    }

    #[test]
    fn incomplete_or_shared_installs_are_ignored() {
        assert!(Install::parse("A", r"C:\A", "").is_none());
        assert!(Install::parse("A", r"C:\A", "13/02/2025").is_none());
        assert!(Install::parse("A", "", "20250312").is_none());
        assert!(Install::parse("A", r"D:\", "20250312").is_none());
        assert!(Install::parse("A", r"C:\Program Files", "20250312").is_none());
        assert!(Install::parse("A", "\"C:\\A\\\"", "20250312").is_some());
    }

    #[test]
    fn system_formats_are_decoded() {
        assert_eq!(rot13(r"P:\Wbtbf\n.rkr"), r"C:\Jogos\a.exe");
        assert_eq!(from_filetime(0), None);
        assert_eq!(from_filetime(116_444_736_010_000_000), Some(1));
        let mut data = vec![0; 72];
        assert_eq!(user_assist_time(&data), None);
        data[60..68].copy_from_slice(&116_444_736_010_000_000i64.to_le_bytes());
        assert_eq!(user_assist_time(&data), Some(1));
        assert!(is_program("a.EXE") && !is_program("exe") && !is_program("a.dll"));
    }
}
