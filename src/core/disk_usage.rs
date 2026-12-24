//! Ocupação de espaço em disco, em forma de árvore.

use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    path::PathBuf,
};

use super::program_history::Timestamp;

/// Arquivos menores que isto são somados em um único item por pasta, o que
/// limita a memória usada em discos com milhões de arquivos. Os programas ficam
/// de fora da soma, para aparecerem na lista por data.
pub const SMALL_FILE: u64 = 1024 * 1024;

pub type NodeId = u32;

/// Item de uma pasta, como o sistema de arquivos o descreve.
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: OsString,
    pub kind: EntryKind,
    /// Espaço realmente ocupado. Um arquivo que só existe na nuvem ocupa zero.
    pub allocated: u64,
    /// Identificador do arquivo no volume, igual em todos os seus hard links.
    pub id: Option<u64>,
    pub created: Option<Timestamp>,
    pub modified: Option<Timestamp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Folder,
    File,
    /// Atalho para outro lugar do disco, ou pasta que só existe na nuvem.
    /// Entrar nele contaria os mesmos dados duas vezes ou baixaria arquivos.
    Skipped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NodeKind {
    /// Reúne vários discos analisados juntos.
    Computer,
    #[default]
    Folder,
    File,
    /// Soma dos arquivos pequenos de uma pasta.
    SmallFiles,
}

#[derive(Debug, Clone, Default)]
pub struct Node {
    pub name: Box<str>,
    pub kind: NodeKind,
    pub bytes: u64,
    pub files: u64,
    /// O Windows não permitiu listar a pasta.
    pub denied: bool,
    pub created: Option<Timestamp>,
    pub modified: Option<Timestamp>,
    parent: Option<NodeId>,
    children: Vec<NodeId>,
}

impl Node {
    pub fn parent(&self) -> Option<NodeId> {
        self.parent
    }

    pub fn is_container(&self) -> bool {
        matches!(self.kind, NodeKind::Computer | NodeKind::Folder)
    }
}

/// Resultado de uma análise. O primeiro nó é a raiz.
#[derive(Debug, Clone, Default)]
pub struct Tree {
    nodes: Vec<Node>,
}

impl Tree {
    pub const ROOT: NodeId = 0;

    /// Acrescenta um item. A pasta que o contém precisa já estar na árvore.
    pub fn add(
        &mut self,
        parent: Option<NodeId>,
        name: &str,
        kind: NodeKind,
        bytes: u64,
        files: u64,
    ) -> NodeId {
        let id = self.nodes.len() as NodeId;
        self.nodes.push(Node {
            name: name.into(),
            kind,
            bytes,
            files,
            denied: false,
            created: None,
            modified: None,
            parent,
            children: Vec::new(),
        });
        if let Some(parent) = parent.and_then(|p| self.nodes.get_mut(p as usize)) {
            parent.children.push(id);
        }
        id
    }

    pub fn set_dates(
        &mut self,
        id: NodeId,
        created: Option<Timestamp>,
        modified: Option<Timestamp>,
    ) {
        if let Some(node) = self.nodes.get_mut(id as usize) {
            (node.created, node.modified) = (created, modified);
        }
    }

    pub fn set_denied(&mut self, id: NodeId) {
        if let Some(node) = self.nodes.get_mut(id as usize) {
            node.denied = true;
        }
    }

    /// Soma o conteúdo de cada pasta e ordena os itens do maior para o menor.
    pub fn finish(&mut self) {
        // Um item sempre vem depois da pasta que o contém.
        for index in (1..self.nodes.len()).rev() {
            let (bytes, files) = (self.nodes[index].bytes, self.nodes[index].files);
            if let Some(parent) = self.nodes[index].parent {
                let parent = &mut self.nodes[parent as usize];
                parent.bytes += bytes;
                parent.files += files;
            }
        }
        for index in 0..self.nodes.len() {
            self.sort_children(index);
            self.nodes[index].children.shrink_to_fit();
        }
    }

    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id as usize)
    }

    /// Itens de uma pasta, do maior para o menor.
    pub fn children(&self, id: NodeId) -> impl ExactSizeIterator<Item = (NodeId, &Node)> {
        let children = self.get(id).map(|n| n.children.as_slice());
        let children = children.unwrap_or_default().iter();
        children.map(|child| (*child, &self.nodes[*child as usize]))
    }

    /// Caminho da raiz até o item, incluindo os dois.
    pub fn ancestors(&self, id: NodeId) -> Vec<(NodeId, &Node)> {
        let mut found = Vec::new();
        let mut next = Some(id);
        while let Some((id, node)) = next.and_then(|id| Some((id, self.get(id)?))) {
            found.push((id, node));
            next = node.parent;
        }
        found.reverse();
        found
    }

    /// Endereço do item no disco. A raiz que reúne os discos não tem um.
    pub fn path(&self, id: NodeId) -> PathBuf {
        let parts = self.ancestors(id);
        let parts = parts.iter().filter(|(_, n)| n.kind != NodeKind::Computer);
        parts.map(|(_, node)| &*node.name).collect()
    }

    /// Nomes das pastas entre a raiz e o item, para reencontrá-lo depois.
    pub fn names(&self, id: NodeId) -> Vec<Box<str>> {
        let below_root = self.ancestors(id).into_iter().skip(1);
        below_root.map(|(_, node)| node.name.clone()).collect()
    }

    /// A pasta com esses nomes ou, se ela não existe mais, a mais próxima que
    /// a continha.
    pub fn find(&self, names: &[Box<str>]) -> NodeId {
        let mut found = Self::ROOT;
        for name in names {
            let same = |node: &Node| node.name == *name && node.is_container();
            match self.children(found).find(|(_, node)| same(node)) {
                Some((id, _)) => found = id,
                None => break,
            }
        }
        found
    }

    /// Troca o conteúdo de uma pasta pelo de uma análise mais nova dela. Os
    /// identificadores mudam.
    pub fn replace(mut self, folder: NodeId, mut newer: Self) -> Self {
        let sizes = |tree: &Self, id| tree.get(id).map_or((0, 0), |n| (n.bytes, n.files));
        let old = sizes(&self, folder);
        let new = sizes(&newer, Self::ROOT);
        let names = self.names(folder);
        let changed: Vec<NodeId> = self.ancestors(folder).iter().map(|(id, _)| *id).collect();
        for id in changed {
            let node = &mut self.nodes[id as usize];
            node.bytes = (node.bytes + new.0).saturating_sub(old.0);
            node.files = (node.files + new.1).saturating_sub(old.1);
        }
        let mut merged = Self::default();
        // Itens a copiar: se vêm da análise nova, posição nela e pasta de destino.
        let mut pending = vec![(false, Self::ROOT, None)];
        while let Some((mut is_new, mut id, parent)) = pending.pop() {
            let mut node = self.take_node(is_new, &mut newer, id);
            if !is_new && id == folder {
                // Nome e datas continuam os da pasta; o conteúdo é o novo.
                (is_new, id) = (true, Self::ROOT);
                let root = self.take_node(is_new, &mut newer, id);
                (node.children, node.denied) = (root.children, root.denied);
            }
            let place = merged.nodes.len() as NodeId;
            let children = std::mem::take(&mut node.children);
            node.children.reserve_exact(children.len());
            node.parent = parent;
            merged.nodes.push(node);
            if let Some(parent) = parent {
                merged.nodes[parent as usize].children.push(place);
            }
            let children = children.into_iter().rev();
            pending.extend(children.map(|child| (is_new, child, Some(place))));
        }
        // Só as pastas do caminho podem ter mudado de ordem.
        let changed: Vec<NodeId> = {
            let folder = merged.find(&names);
            merged.ancestors(folder).iter().map(|(id, _)| *id).collect()
        };
        for id in changed {
            merged.sort_children(id as usize);
        }
        merged
    }

    /// Retira um item desta árvore ou da mais nova.
    fn take_node(&mut self, is_new: bool, newer: &mut Self, id: NodeId) -> Node {
        let nodes = if is_new {
            &mut newer.nodes
        } else {
            &mut self.nodes
        };
        std::mem::take(&mut nodes[id as usize])
    }

    fn sort_children(&mut self, index: usize) {
        let mut children = std::mem::take(&mut self.nodes[index].children);
        children.sort_by_key(|child| std::cmp::Reverse(self.nodes[*child as usize].bytes));
        self.nodes[index].children = children;
    }

    pub fn denied_count(&self) -> usize {
        self.nodes.iter().filter(|n| n.denied).count()
    }
}

/// Reconhece os hard links, para contar uma única vez um arquivo que aparece
/// em várias pastas.
#[derive(Debug, Default)]
pub struct Links(HashMap<usize, HashSet<u64>>);

impl Links {
    /// Se o arquivo ainda não tinha aparecido neste volume.
    pub fn is_new(&mut self, volume: usize, id: Option<u64>) -> bool {
        id.is_none_or(|id| self.0.entry(volume).or_default().insert(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_add_up_and_are_sorted_by_size() {
        let mut tree = Tree::default();
        let root = tree.add(None, "raiz", NodeKind::Folder, 0, 0);
        let small = tree.add(Some(root), "pequena", NodeKind::Folder, 0, 0);
        let large = tree.add(Some(root), "grande", NodeKind::Folder, 0, 0);
        tree.add(Some(small), "a", NodeKind::File, 10, 1);
        let deep = tree.add(Some(large), "funda", NodeKind::Folder, 0, 0);
        tree.add(Some(deep), "b", NodeKind::File, 30, 1);
        tree.add(Some(deep), "", NodeKind::SmallFiles, 5, 7);
        tree.finish();

        let node = tree.get(Tree::ROOT).unwrap();
        assert_eq!((node.bytes, node.files), (45, 9));
        let order: Vec<_> = tree.children(root).map(|(id, _)| id).collect();
        assert_eq!(order, [large, small]);
        let path: PathBuf = ["raiz", "grande", "funda"].iter().collect();
        assert_eq!(tree.path(deep), path);
    }

    #[test]
    fn replacing_a_folder_updates_totals_order_and_the_rest_stays() {
        let mut tree = Tree::default();
        let root = tree.add(None, "raiz", NodeKind::Folder, 0, 0);
        let a = tree.add(Some(root), "a", NodeKind::Folder, 0, 0);
        let b = tree.add(Some(root), "b", NodeKind::Folder, 0, 0);
        tree.add(Some(a), "antigo", NodeKind::File, 10, 1);
        tree.add(Some(b), "fica", NodeKind::File, 20, 1);
        tree.set_denied(b);
        tree.finish();

        let mut newer = Tree::default();
        let new_root = newer.add(None, r"C:\raiz\a", NodeKind::Folder, 0, 0);
        let sub = newer.add(Some(new_root), "sub", NodeKind::Folder, 0, 0);
        newer.add(Some(sub), "novo", NodeKind::File, 50, 1);
        newer.add(Some(new_root), "outro", NodeKind::File, 5, 1);
        newer.finish();

        let tree = tree.replace(a, newer);
        let root = tree.get(Tree::ROOT).unwrap();
        assert_eq!((root.bytes, root.files), (75, 3));
        let list: Vec<_> = tree.children(Tree::ROOT).collect();
        assert_eq!((&*list[0].1.name, list[0].1.bytes), ("a", 55));
        assert_eq!((&*list[1].1.name, list[1].1.bytes), ("b", 20));
        assert_eq!(tree.denied_count(), 1);
        let sub = tree.find(&["a".into(), "sub".into()]);
        let path: PathBuf = ["raiz", "a", "sub"].iter().collect();
        assert_eq!(tree.path(sub), path);
        assert_eq!(&*tree.children(sub).next().unwrap().1.name, "novo");
        assert_eq!(tree.find(&["a".into(), "sumiu".into()]), list[0].0);
    }

    #[test]
    fn hard_links_count_once_per_volume() {
        let mut links = Links::default();
        assert!(links.is_new(0, Some(7)));
        assert!(!links.is_new(0, Some(7)));
        assert!(links.is_new(1, Some(7)));
        assert!(links.is_new(0, None) && links.is_new(0, None));
    }
}
