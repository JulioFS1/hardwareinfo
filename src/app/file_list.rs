//! Lista de arquivos de uma análise, com ordenação por data.

use std::cmp::Reverse;

use chrono::{DateTime, Local};

use crate::{
    core::{
        disk_usage::{NodeId, NodeKind, Tree},
        program_history::{Install, Timestamp, is_program},
    },
    monitoring::disk_scan::ScanResult,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Name,
    Size,
    Installed,
    Modified,
    LastRun,
}

impl Column {
    pub const ALL: [Self; 5] = [
        Self::Name,
        Self::Size,
        Self::Installed,
        Self::Modified,
        Self::LastRun,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Nome",
            Self::Size => "Tamanho",
            Self::Installed => "Instalação",
            Self::Modified => "Modificação",
            Self::LastRun => "Última execução",
        }
    }
}

/// O que a pessoa escolheu ver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// Inclui os arquivos das subpastas, em vez de listar só a pasta aberta.
    pub subfolders: bool,
    pub only_programs: bool,
    pub column: Column,
    pub descending: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            subfolders: true,
            only_programs: false,
            column: Column::Modified,
            descending: true,
        }
    }
}

impl Options {
    /// Ordena pela coluna ou, se já era ela, inverte a ordem.
    pub fn sort_by(&mut self, column: Column) {
        self.descending = if self.column == column {
            !self.descending
        } else {
            column != Column::Name
        };
        self.column = column;
    }
}

/// Data de instalação de um item.
#[derive(Debug, Clone, Copy)]
pub enum Installed<'a> {
    /// Informada pelo programa ao Windows.
    Program(&'a Install),
    /// Sem esse registro, a data em que o item foi criado no disco.
    Created(Timestamp),
}

impl Installed<'_> {
    fn timestamp(self) -> Option<Timestamp> {
        match self {
            Self::Program(install) => install.timestamp(),
            Self::Created(time) => Some(time),
        }
    }
}

pub fn installed(result: &ScanResult, id: NodeId) -> Option<Installed<'_>> {
    if let Some(install) = result.programs.install(&result.tree, id) {
        return Some(Installed::Program(install));
    }
    result.tree.get(id)?.created.map(Installed::Created)
}

/// Lista pronta, refeita só quando algo de que ela depende muda.
#[derive(Default)]
pub struct FileList {
    pub options: Options,
    made_for: Option<(Options, NodeId, Option<DateTime<Local>>)>,
    rows: Vec<NodeId>,
}

impl FileList {
    pub fn rows(
        &mut self,
        result: &ScanResult,
        folder: NodeId,
        updated_at: Option<DateTime<Local>>,
    ) -> &[NodeId] {
        let wanted = Some((self.options, folder, updated_at));
        if self.made_for != wanted {
            self.rows = rows(result, folder, self.options);
            self.made_for = wanted;
        }
        &self.rows
    }
}

fn rows(result: &ScanResult, folder: NodeId, options: Options) -> Vec<NodeId> {
    let tree = &result.tree;
    let mut found = if options.subfolders {
        files_below(tree, folder)
    } else {
        tree.children(folder).map(|(id, _)| id).collect()
    };
    if options.only_programs {
        found.retain(|id| {
            let node = tree.get(*id);
            node.is_some_and(|n| n.kind == NodeKind::File && is_program(&n.name))
        });
    }
    let time = |id: NodeId| match options.column {
        Column::Installed => installed(result, id)?.timestamp(),
        Column::Modified => tree.get(id)?.modified,
        Column::LastRun => result.programs.last_run(id),
        Column::Size => i64::try_from(tree.get(id)?.bytes).ok(),
        Column::Name => None,
    };
    if options.column == Column::Name {
        found.sort_by_cached_key(|id| tree.get(*id).map(|node| node.name.to_lowercase()));
        if options.descending {
            found.reverse();
        }
        return found;
    }
    // Quem não tem a data fica sempre no fim.
    found.sort_by_cached_key(|id| {
        let time = time(*id);
        let order = time.map(|time| if options.descending { !time } else { time });
        let bytes = tree.get(*id).map(|node| node.bytes);
        (time.is_none(), order, Reverse(bytes))
    });
    found
}

fn files_below(tree: &Tree, folder: NodeId) -> Vec<NodeId> {
    let mut found = Vec::new();
    let mut pending = vec![folder];
    while let Some(folder) = pending.pop() {
        for (id, node) in tree.children(folder) {
            if node.is_container() {
                pending.push(id);
            } else if node.kind == NodeKind::File {
                found.push(id);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::core::program_history::{History, Programs};

    fn result() -> ScanResult {
        let mut tree = Tree::default();
        let root = tree.add(None, r"C:\", NodeKind::Folder, 0, 0);
        let folder = tree.add(Some(root), "pasta", NodeKind::Folder, 0, 0);
        for (parent, name, created, modified) in [
            (root, "b.exe", Some(10), Some(30)),
            (folder, "a.exe", Some(20), None),
            (folder, "c.dat", None, Some(40)),
        ] {
            let id = tree.add(Some(parent), name, NodeKind::File, 5, 1);
            tree.set_dates(id, created, modified);
        }
        tree.add(Some(root), "", NodeKind::SmallFiles, 1, 9);
        tree.finish();
        let history = History {
            installs: Vec::new(),
            runs: vec![(r"C:\pasta\a.exe".into(), 50)],
        };
        ScanResult {
            programs: Programs::new(&tree, history.clone()),
            history,
            tree,
            elapsed: Duration::ZERO,
        }
    }

    fn names(options: Options) -> Vec<String> {
        let result = result();
        let rows = rows(&result, Tree::ROOT, options);
        let name = |id: &NodeId| result.tree.get(*id).unwrap().name.to_string();
        rows.iter().map(name).collect()
    }

    #[test]
    fn items_without_the_date_come_last_in_both_orders() {
        let mut options = Options::default();
        assert_eq!(names(options), ["c.dat", "b.exe", "a.exe"]);
        options.sort_by(Column::Modified);
        assert_eq!(names(options), ["b.exe", "c.dat", "a.exe"]);
        options.sort_by(Column::Installed);
        assert_eq!(names(options), ["a.exe", "b.exe", "c.dat"]);
        options.sort_by(Column::LastRun);
        assert_eq!(names(options)[0], "a.exe");
        options.sort_by(Column::Name);
        assert_eq!(names(options), ["a.exe", "b.exe", "c.dat"]);
    }

    #[test]
    fn scope_and_program_filters() {
        let mut options = Options {
            only_programs: true,
            column: Column::Name,
            descending: false,
            ..Options::default()
        };
        assert_eq!(names(options), ["a.exe", "b.exe"]);
        options.subfolders = false;
        assert_eq!(names(options), ["b.exe"]);
        options.only_programs = false;
        assert_eq!(names(options), ["", "b.exe", "pasta"]);
    }
}
