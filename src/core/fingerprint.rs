//! Assinatura de hardware: a configuração normalizada, seu hash e a comparação
//! entre duas delas. Nunca inclui número de série, endereço MAC ou UUID.

use std::{collections::BTreeMap, fmt::Write};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Muda quando o conteúdo da assinatura muda de forma. Duas assinaturas de
/// formatos diferentes têm hashes diferentes mesmo no mesmo computador.
pub const FORMAT: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Cpu,
    Board,
    Firmware,
    Memory,
    Gpu,
    Storage,
    Pci,
}

impl Kind {
    pub const ALL: [Self; 7] = [
        Self::Cpu,
        Self::Board,
        Self::Firmware,
        Self::Memory,
        Self::Gpu,
        Self::Storage,
        Self::Pci,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cpu => "Processador",
            Self::Board => "Placa-mãe",
            Self::Firmware => "BIOS/UEFI",
            Self::Memory => "Memória",
            Self::Gpu => "Placa de vídeo",
            Self::Storage => "Armazenamento",
            Self::Pci => "Dispositivo PCI",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Component {
    pub kind: Kind,
    pub name: String,
    /// Dados por identificador de leitura.
    pub details: BTreeMap<String, String>,
    /// Nome que depende do driver ou do idioma do Windows. Fica fora do hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl Component {
    pub fn title(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.name)
    }

    /// O que identifica o componente, sem o título.
    fn identity(&self) -> (Kind, &str, &BTreeMap<String, String>) {
        (self.kind, &self.name, &self.details)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fingerprint {
    pub format: u32,
    pub created_at: DateTime<Utc>,
    pub app_version: String,
    pub sha256: String,
    pub components: Vec<Component>,
    /// Tipos que não puderam ser lidos. Eles não entram na comparação, para uma
    /// falha de leitura não parecer uma peça retirada.
    #[serde(default)]
    pub unread: Vec<Kind>,
}

impl Fingerprint {
    pub fn new(mut components: Vec<Component>, unread: Vec<Kind>) -> Self {
        components.retain(|component| !unread.contains(&component.kind));
        components.sort_by(|a, b| a.identity().cmp(&b.identity()));
        Self {
            format: FORMAT,
            created_at: Utc::now(),
            app_version: env!("CARGO_PKG_VERSION").into(),
            sha256: hash(FORMAT, &components),
            components,
            unread,
        }
    }

    pub fn is_complete(&self) -> bool {
        self.unread.is_empty()
    }

    /// Se o conteúdo ainda corresponde ao hash gravado com ele.
    pub fn is_intact(&self) -> bool {
        hash(self.format, &self.components) == self.sha256
    }
}

/// SHA-256 da lista ordenada, em uma forma sem ambiguidade entre os campos.
fn hash(format: u32, components: &[Component]) -> String {
    let mut identities: Vec<_> = components.iter().map(Component::identity).collect();
    identities.sort();
    let mut hasher = Sha256::new();
    let mut add = |text: &str| {
        hasher.update((text.len() as u64).to_le_bytes());
        hasher.update(text);
    };
    add(&format.to_string());
    for (kind, name, details) in identities {
        add(&(kind as u32).to_string());
        add(name);
        add(&details.len().to_string());
        for (key, value) in details {
            add(key);
            add(value);
        }
    }
    let mut text = String::new();
    for byte in hasher.finalize() {
        // Escrever em uma `String` não falha.
        let _ = write!(text, "{byte:02x}");
    }
    text
}

#[derive(Debug, Clone, PartialEq)]
pub enum Difference {
    Added(Component),
    Removed(Component),
    /// Outra peça do mesmo tipo no lugar da anterior.
    Replaced(Component, Component),
    /// A mesma peça com algum dado diferente, como a versão do firmware.
    Altered(Component, Component),
}

impl Difference {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Added(_) => "Adicionado",
            Self::Removed(_) => "Removido",
            Self::Replaced(..) => "Substituído",
            Self::Altered(..) => "Alterado",
        }
    }

    pub fn kind(&self) -> Kind {
        match self {
            Self::Added(c) | Self::Removed(c) | Self::Replaced(c, _) | Self::Altered(c, _) => {
                c.kind
            }
        }
    }
}

/// O que mudou de `before` para `after`.
pub fn compare(before: &Fingerprint, after: &Fingerprint) -> Vec<Difference> {
    let mut found = Vec::new();
    for kind in Kind::ALL {
        if before.unread.contains(&kind) || after.unread.contains(&kind) {
            continue;
        }
        let of_kind = |list: &[Component]| -> Vec<Component> {
            list.iter().filter(|c| c.kind == kind).cloned().collect()
        };
        let mut old = of_kind(&before.components);
        let mut new = of_kind(&after.components);
        let same = |a: &Component, b: &Component| a.identity() == b.identity();
        take_pairs(&mut old, &mut new, same);
        let same_name = |a: &Component, b: &Component| a.name == b.name;
        let altered = take_pairs(&mut old, &mut new, same_name);
        found.extend(altered.into_iter().map(|(a, b)| Difference::Altered(a, b)));
        // Entre dezenas de dispositivos PCI, dizer qual entrou no lugar de qual
        // seria um palpite.
        if kind != Kind::Pci {
            let replaced = take_pairs(&mut old, &mut new, |_, _| true);
            let replaced = replaced.into_iter();
            found.extend(replaced.map(|(a, b)| Difference::Replaced(a, b)));
        }
        found.extend(old.into_iter().map(Difference::Removed));
        found.extend(new.into_iter().map(Difference::Added));
    }
    found
}

/// Retira das duas listas os pares que satisfazem a condição.
fn take_pairs(
    old: &mut Vec<Component>,
    new: &mut Vec<Component>,
    matches: impl Fn(&Component, &Component) -> bool,
) -> Vec<(Component, Component)> {
    let mut pairs = Vec::new();
    let mut index = 0;
    while let Some(component) = old.get(index) {
        if let Some(other) = new.iter().position(|b| matches(component, b)) {
            pairs.push((old.remove(index), new.remove(other)));
        } else {
            index += 1;
        }
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn component(kind: Kind, name: &str, detail: &str) -> Component {
        Component {
            kind,
            name: name.into(),
            details: BTreeMap::from([("versao".into(), detail.into())]),
            title: None,
        }
    }

    fn base() -> Vec<Component> {
        vec![
            component(Kind::Memory, "Módulo A", "8"),
            component(Kind::Memory, "Módulo A", "8"),
            component(Kind::Gpu, "Placa 1", "x"),
            component(Kind::Firmware, "BIOS", "1.0"),
        ]
    }

    fn labels(before: Vec<Component>, after: Vec<Component>) -> Vec<&'static str> {
        let before = Fingerprint::new(before, Vec::new());
        let after = Fingerprint::new(after, Vec::new());
        let found = compare(&before, &after);
        found.iter().map(Difference::label).collect()
    }

    #[test]
    fn the_hash_ignores_order_and_titles_but_not_content() {
        let first = Fingerprint::new(base(), Vec::new());
        let mut shuffled = base();
        shuffled.reverse();
        shuffled[0].title = Some("Nome do driver".into());
        let second = Fingerprint::new(shuffled, Vec::new());
        assert_eq!(first.sha256, second.sha256);
        assert_eq!(first.sha256.len(), 64);
        assert!(compare(&first, &second).is_empty());
        let mut other = base();
        other[2].details.insert("versao".into(), "y".into());
        assert_ne!(first.sha256, Fingerprint::new(other, Vec::new()).sha256);
    }

    #[test]
    fn an_edited_file_is_noticed() {
        let mut saved = Fingerprint::new(base(), Vec::new());
        assert!(saved.is_intact());
        saved.components.pop();
        assert!(!saved.is_intact());
    }

    #[test]
    fn each_kind_of_change_is_named() {
        let mut after = base();
        after.remove(0);
        assert_eq!(labels(base(), after), ["Removido"]);
        let mut after = base();
        after.push(component(Kind::Memory, "Módulo B", "16"));
        assert_eq!(labels(base(), after), ["Adicionado"]);
        let mut after = base();
        after[2] = component(Kind::Gpu, "Placa 2", "x");
        after[3] = component(Kind::Firmware, "BIOS", "1.1");
        assert_eq!(labels(base(), after), ["Alterado", "Substituído"]);
        let pci = |name| vec![component(Kind::Pci, name, "")];
        assert_eq!(labels(pci("a"), pci("b")), ["Removido", "Adicionado"]);
    }

    #[test]
    fn a_failed_reading_is_not_a_removed_part() {
        let before = Fingerprint::new(base(), Vec::new());
        let after = Fingerprint::new(base(), vec![Kind::Memory]);
        assert!(!after.is_complete());
        assert!(compare(&before, &after).is_empty());
    }
}
