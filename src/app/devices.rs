//! Página de dispositivos: visão, seleção, mudanças recentes e operações.

use std::collections::{HashMap, HashSet, VecDeque};

use chrono::{DateTime, Local};

use crate::{
    core::{
        devices::{self, Category, Change, Device, Inventory, Operation, State},
        hardware::Field,
    },
    monitoring::{device_control, device_monitor::DeviceMonitor, scheduler::Notify, task::Task},
    platform::{self, Applied},
};

/// Mudanças guardadas até o aplicativo fechar.
const EVENTS: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Categories,
    Tree,
}

/// Mudança percebida enquanto o aplicativo estava aberto.
pub struct Event {
    pub at: DateTime<Local>,
    pub id: String,
    pub name: String,
    pub change: Change,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Category(Category),
    /// Posição do dispositivo no inventário.
    Device(usize),
}

/// Linha visível da lista ou da árvore.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub depth: usize,
    pub item: Item,
    /// `None` quando não há o que abrir.
    pub open: Option<bool>,
    /// Dispositivos dentro de uma categoria e quantos pedem atenção.
    pub count: usize,
    pub attention: usize,
}

/// Preferências de exibição. Valem até o aplicativo fechar.
pub struct Listing {
    pub view: View,
    pub query: String,
    pub show_absent: bool,
    pub only_attention: bool,
    /// Categorias e dispositivos cujo estado inicial foi invertido.
    toggled: HashSet<String>,
}

/// Operação que espera a confirmação do usuário.
pub struct Request {
    pub id: String,
    pub name: String,
    pub operation: Operation,
    /// Outros dispositivos que param junto.
    pub dependents: Vec<String>,
    pub impact: &'static str,
}

pub struct Devices {
    /// `None` até a primeira leitura terminar.
    pub inventory: Option<Field<Inventory>>,
    pub listing: Listing,
    pub selected: Option<String>,
    pub events: VecDeque<Event>,
    pub request: Option<Request>,
    /// Resultado da última operação.
    pub message: Option<String>,
    running: Option<(Request, Task<Applied>)>,
    window: Option<Task<()>>,
    monitor: DeviceMonitor,
    notify: Notify,
}

impl Devices {
    pub fn new(notify: Notify) -> Self {
        Self {
            inventory: None,
            listing: Listing::default(),
            selected: None,
            events: VecDeque::new(),
            request: None,
            message: None,
            running: None,
            window: None,
            monitor: DeviceMonitor::start(notify.clone()),
            notify,
        }
    }

    pub fn refresh(&self) {
        self.monitor.refresh();
    }

    pub fn is_busy(&self) -> bool {
        self.running.is_some()
    }

    pub fn poll(&mut self) {
        let received: Vec<_> = self.monitor.try_inventories().collect();
        for new in received {
            if let (Some(Ok(before)), Ok(after)) = (&self.inventory, &new) {
                let at = Local::now();
                for (device, change) in devices::changes(before, after) {
                    self.events.push_front(Event {
                        at,
                        name: device.title().to_owned(),
                        id: device.id,
                        change,
                    });
                }
                self.events.truncate(EVENTS);
            }
            // Uma falha passageira não apaga a última lista lida.
            if new.is_ok() || !matches!(self.inventory, Some(Ok(_))) {
                self.inventory = Some(new);
            }
        }
        if let Some(result) = self.running.as_ref().and_then(|(_, task)| task.poll())
            && let Some((request, _)) = self.running.take()
        {
            self.message = Some(match result {
                Ok(applied) => done(&request, applied),
                Err(error) => format!("{}: {error}.", request.name),
            });
            self.refresh();
        }
        if let Some(result) = self.window.as_ref().and_then(Task::poll) {
            self.window = None;
            if let Err(error) = result {
                self.message = Some(error.to_string());
            }
        }
    }

    /// Prepara uma operação. Nada muda até [`Self::confirm`].
    pub fn ask(&mut self, id: &str, operation: Operation) {
        let Some(Ok(inventory)) = &self.inventory else {
            return;
        };
        let Some(device) = inventory.get(id) else {
            return;
        };
        let dependents = match operation {
            Operation::Enable => Vec::new(),
            _ => names(&inventory.dependents(device)),
        };
        self.message = None;
        self.request = Some(Request {
            id: device.id.clone(),
            name: device.title().to_owned(),
            operation,
            dependents,
            impact: impact(device.category(), operation),
        });
    }

    pub fn confirm(&mut self) {
        let Some(request) = self.request.take().filter(|_| !self.is_busy()) else {
            return;
        };
        let (id, operation) = (request.id.clone(), request.operation);
        tracing::info!(?operation, "operação em dispositivo confirmada");
        let run = move || device_control::apply(&id, operation);
        let task = Task::start("dispositivo", self.notify.clone(), run);
        self.running = Some((request, task));
    }

    /// Abre as propriedades de um dispositivo no Windows ou, sem um, o
    /// Gerenciador de Dispositivos.
    pub fn open_in_windows(&mut self, id: Option<&str>) {
        let id = id.map(str::to_owned);
        let run = move || match id {
            Some(id) => platform::show_device_properties(&id),
            None => platform::show_device_manager(),
        };
        self.window = Some(Task::start("janela-do-windows", self.notify.clone(), run));
    }
}

/// Nomes sem repetição, na ordem em que aparecem.
fn names(devices: &[&Device]) -> Vec<String> {
    let mut seen = HashSet::new();
    let titles = devices.iter().map(|device| device.title());
    titles
        .filter(|title| seen.insert(*title))
        .map(str::to_owned)
        .collect()
}

fn done(request: &Request, applied: Applied) -> String {
    let name = &request.name;
    let what = match request.operation {
        Operation::DisableUntilRestart => "desativado até o computador reiniciar",
        Operation::Disable => "desativado",
        Operation::Enable => "reativado",
        Operation::Eject => "pronto para ser retirado",
    };
    match applied {
        Applied::Done => format!("{name}: {what}."),
        Applied::NeedsRestart => {
            format!("{name}: a mudança só termina quando você reiniciar o computador.")
        }
    }
}

/// O que o usuário pode perder com a operação.
fn impact(category: Category, operation: Operation) -> &'static str {
    match operation {
        Operation::Enable => return "O dispositivo volta a funcionar normalmente.",
        Operation::Eject => {
            return "Os arquivos abertos nele precisam ser fechados antes. Para usar de novo, \
                    retire e conecte outra vez.";
        }
        Operation::Disable | Operation::DisableUntilRestart => {}
    }
    match category {
        Category::Display => {
            "A tela pode piscar, apagar ou ficar em baixa resolução, e programas que usam a \
             placa podem fechar."
        }
        Category::Network => "O computador pode ficar sem rede e sem internet.",
        Category::Bluetooth => {
            "Fones, teclados, mouses e controles conectados por Bluetooth param de responder."
        }
        Category::UsbController | Category::UsbHub => {
            "Tudo o que está ligado a estas portas USB para de funcionar."
        }
        Category::Keyboard | Category::Mouse | Category::Hid => {
            "Você pode perder o controle do computador se este for o teclado ou mouse que usa. \
             Tenha outro conectado."
        }
        Category::Audio | Category::Output => "O computador pode ficar sem som.",
        Category::Microphone => "Programas de chamada e gravação deixam de captar som por ele.",
        Category::Camera => "Programas de chamada e o desbloqueio facial deixam de usar a câmera.",
        Category::Monitor => "O Windows deixa de aplicar o perfil e as funções deste monitor.",
        Category::Printer => "Não será possível imprimir por ela.",
        _ => "Programas e recursos que dependem dele param de funcionar.",
    }
}

impl Default for Listing {
    fn default() -> Self {
        Self {
            view: View::Categories,
            query: String::new(),
            show_absent: false,
            only_attention: false,
            toggled: HashSet::new(),
        }
    }
}

impl Listing {
    fn is_filtering(&self) -> bool {
        self.only_attention || !self.query.trim().is_empty()
    }

    fn matches(&self, device: &Device) -> bool {
        let state = device.state();
        if !self.show_absent && !state.is_connected()
            || self.only_attention && !state.needs_attention()
        {
            return false;
        }
        let query = self.query.trim().to_lowercase();
        let fields = [
            device.name.as_deref(),
            device.model.as_deref(),
            device.manufacturer.as_deref(),
            device.driver.provider.as_deref(),
            Some(&device.id),
        ];
        let mut texts = fields
            .into_iter()
            .flatten()
            .chain(device.hardware_ids.iter().map(String::as_str));
        query.is_empty() || texts.any(|text| text.to_lowercase().contains(&query))
    }

    pub fn toggle(&mut self, row: &Row, inventory: &Inventory) {
        let Some(key) = key(row.item, inventory) else {
            return;
        };
        if !self.toggled.remove(&key) {
            self.toggled.insert(key);
        }
    }

    /// Com um filtro, tudo aparece aberto para o resultado ficar à vista.
    fn is_open(&self, item: Item, inventory: &Inventory, initially: bool) -> bool {
        let toggled = key(item, inventory).is_some_and(|key| self.toggled.contains(&key));
        self.is_filtering() || initially != toggled
    }

    pub fn rows(&self, inventory: &Inventory) -> Vec<Row> {
        match self.view {
            View::Categories => self.category_rows(inventory),
            View::Tree => self.tree_rows(inventory),
        }
    }

    fn category_rows(&self, inventory: &Inventory) -> Vec<Row> {
        let mut groups: HashMap<Category, Vec<usize>> = HashMap::new();
        for (at, device) in inventory.devices().iter().enumerate() {
            if self.matches(device) {
                groups.entry(device.category()).or_default().push(at);
            }
        }
        let mut groups: Vec<_> = groups.into_iter().collect();
        groups.sort_unstable_by_key(|(category, _)| *category);
        let mut rows = Vec::new();
        for (category, members) in groups {
            let item = Item::Category(category);
            let open = self.is_open(item, inventory, false);
            let states = members.iter().filter_map(|at| inventory.devices().get(*at));
            rows.push(Row {
                depth: 0,
                item,
                open: Some(open),
                count: members.len(),
                attention: states.filter(|d| d.state().needs_attention()).count(),
            });
            if open {
                rows.extend(members.into_iter().map(|at| Row::device(1, at, None)));
            }
        }
        rows
    }

    fn tree_rows(&self, inventory: &Inventory) -> Vec<Row> {
        let mut visible = HashSet::new();
        for (at, device) in inventory.devices().iter().enumerate() {
            if !self.matches(device) {
                continue;
            }
            // Os pais de um resultado aparecem, para situá-lo.
            let mut next = Some(at);
            while let Some(at) = next.filter(|at| visible.insert(*at)) {
                let parent = inventory
                    .devices()
                    .get(at)
                    .and_then(|d| inventory.parent(d));
                next = parent.and_then(|parent| inventory.position(&parent.id));
            }
        }
        let mut rows = Vec::new();
        // Pilha em ordem inversa, para sair na ordem da tela.
        let mut pending: Vec<_> = inventory.roots().iter().rev().map(|at| (*at, 0)).collect();
        while let Some((at, depth)) = pending.pop() {
            if !visible.contains(&at) {
                continue;
            }
            let children = inventory.children(at).iter();
            let children: Vec<_> = children.filter(|at| visible.contains(at)).collect();
            // A raiz e o barramento principal pouco dizem sozinhos.
            let open = self.is_open(Item::Device(at), inventory, depth < 3);
            rows.push(Row::device(
                depth,
                at,
                (!children.is_empty()).then_some(open),
            ));
            if open {
                pending.extend(children.into_iter().rev().map(|at| (*at, depth + 1)));
            }
        }
        rows
    }
}

impl Row {
    fn device(depth: usize, at: usize, open: Option<bool>) -> Self {
        Self {
            depth,
            item: Item::Device(at),
            open,
            count: 0,
            attention: 0,
        }
    }
}

fn key(item: Item, inventory: &Inventory) -> Option<String> {
    match item {
        Item::Category(category) => Some(category.label().to_owned()),
        Item::Device(at) => inventory.devices().get(at).map(|d| d.id.clone()),
    }
}

/// Quantidade de dispositivos conectados, ausentes e que pedem atenção.
pub fn totals(inventory: &Inventory) -> (usize, usize, usize) {
    let states: Vec<State> = inventory.devices().iter().map(Device::state).collect();
    let connected = states.iter().filter(|s| s.is_connected()).count();
    let attention = states.iter().filter(|s| s.needs_attention()).count();
    (connected, states.len() - connected, attention)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::devices::NodeStatus;

    fn inventory() -> Inventory {
        let device = |id: &str, class: &str, parent: &str, present: bool| Device {
            id: id.into(),
            name: Some(id.into()),
            class: Some(class.into()),
            parent: Some(parent.into()),
            enumerator: "USB".into(),
            present,
            status: present.then(NodeStatus::default),
            ..Default::default()
        };
        Inventory::new(vec![
            device("root", "System", "", true),
            device("bus", "System", "root", true),
            device("ctrl", "System", "bus", true),
            device("hub", "System", "ctrl", true),
            device("mouse", "Mouse", "hub", true),
            device("old mouse", "Mouse", "hub", false),
        ])
    }

    fn names(listing: &Listing, inventory: &Inventory) -> Vec<String> {
        let rows = listing.rows(inventory).into_iter();
        rows.map(|row| match row.item {
            Item::Category(category) => format!("[{} {}]", category.label(), row.count),
            Item::Device(at) => format!("{}{}", ">".repeat(row.depth), inventory.devices()[at].id),
        })
        .collect()
    }

    #[test]
    fn categories_start_closed_and_open_on_demand() {
        let inventory = inventory();
        let mut listing = Listing::default();
        assert_eq!(
            names(&listing, &inventory),
            ["[Mouses 1]", "[Outros dispositivos 4]"]
        );
        let first = listing.rows(&inventory)[0];
        listing.toggle(&first, &inventory);
        assert_eq!(names(&listing, &inventory)[1], ">mouse");
        listing.show_absent = true;
        assert_eq!(names(&listing, &inventory)[0], "[Mouses 2]");
    }

    #[test]
    fn search_in_the_tree_keeps_the_path_to_the_result() {
        let inventory = inventory();
        let mut listing = Listing {
            view: View::Tree,
            ..Default::default()
        };
        assert_eq!(
            names(&listing, &inventory),
            ["root", ">bus", ">>ctrl", ">>>hub"]
        );
        listing.query = " MOUSE ".into();
        assert_eq!(
            names(&listing, &inventory),
            ["root", ">bus", ">>ctrl", ">>>hub", ">>>>mouse"]
        );
        listing.query = "nada".into();
        assert!(names(&listing, &inventory).is_empty());
    }
}
