//! Dispositivos Plug and Play: identificação, estado e hierarquia.

use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    Processor,
    Display,
    Monitor,
    UsbDevice,
    UsbController,
    UsbHub,
    Bluetooth,
    Network,
    Audio,
    StorageController,
    Disk,
    Keyboard,
    Mouse,
    Hid,
    Camera,
    Microphone,
    Printer,
    PciController,
    Input,
    Output,
    Other,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Self::Processor => "Processadores",
            Self::Display => "Adaptadores de vídeo",
            Self::Monitor => "Monitores",
            Self::UsbDevice => "Dispositivos USB",
            Self::UsbController => "Controladores USB",
            Self::UsbHub => "Hubs USB",
            Self::Bluetooth => "Dispositivos Bluetooth",
            Self::Network => "Adaptadores de rede",
            Self::Audio => "Placas de áudio",
            Self::StorageController => "Controladores de armazenamento",
            Self::Disk => "Discos",
            Self::Keyboard => "Teclados",
            Self::Mouse => "Mouses",
            Self::Hid => "Dispositivos HID",
            Self::Camera => "Câmeras",
            Self::Microphone => "Microfones e entradas de áudio",
            Self::Printer => "Impressoras",
            Self::PciController => "Controladores PCIe",
            Self::Input => "Controles e outras entradas",
            Self::Output => "Saídas de áudio",
            Self::Other => "Outros dispositivos",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    Working,
    Problem,
    Disabled,
    /// Dispositivo removível ou sem fio que já foi usado neste computador.
    Disconnected,
    /// Componente interno registrado, mas que não está mais no computador.
    Absent,
    DriverMissing,
    DriverError,
    Unknown,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Working => "Funcionando",
            Self::Problem => "Com problema",
            Self::Disabled => "Desativado",
            Self::Disconnected => "Desconectado",
            Self::Absent => "Não presente",
            Self::DriverMissing => "Driver ausente",
            Self::DriverError => "Driver com erro",
            Self::Unknown => "Estado desconhecido",
        }
    }

    pub fn is_connected(self) -> bool {
        !matches!(self, Self::Disconnected | Self::Absent)
    }

    /// Se o usuário precisa olhar. Desativado é uma escolha, não um defeito.
    pub fn needs_attention(self) -> bool {
        matches!(
            self,
            Self::Problem | Self::DriverMissing | Self::DriverError
        )
    }
}

/// Situação informada pelo sistema para um dispositivo presente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NodeStatus {
    pub problem: Option<u32>,
    /// Pareado ou registrado, mas fora de alcance ou desligado.
    pub disconnected: bool,
    pub can_disable: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Driver {
    pub provider: Option<String>,
    pub version: Option<String>,
    pub date: Option<String>,
    /// Arquivo de instalação, como `oem12.inf`.
    pub inf: Option<String>,
    pub service: Option<String>,
}

/// Dados de um dispositivo, como o sistema os entrega. Campos vazios são os
/// que ele não informou.
#[derive(Debug, Clone, Default)]
pub struct Device {
    pub id: String,
    pub parent: Option<String>,
    pub name: Option<String>,
    pub model: Option<String>,
    pub manufacturer: Option<String>,
    pub class: Option<String>,
    pub enumerator: String,
    pub hardware_ids: Vec<String>,
    pub compatible_ids: Vec<String>,
    pub location: Option<String>,
    pub location_path: Option<String>,
    pub present: bool,
    pub status: Option<NodeStatus>,
    pub removable: bool,
    /// O sistema aceita que seja desconectado sem aviso.
    pub surprise_removal_ok: bool,
    /// O fim do identificador é próprio desta unidade, como um número de série.
    pub unique_id: bool,
    pub power_state: Option<u32>,
    pub driver: Driver,
    pub installed: Option<String>,
    pub last_arrival: Option<String>,
    pub last_removal: Option<String>,
}

impl Device {
    pub fn title(&self) -> &str {
        let name = self.name.as_deref().or(self.model.as_deref());
        name.unwrap_or("Dispositivo sem nome")
    }

    fn class_is(&self, names: &[&str]) -> bool {
        let class = self.class.as_deref().unwrap_or_default();
        names.iter().any(|name| class.eq_ignore_ascii_case(name))
    }

    fn is_on_bus(&self, names: &[&str]) -> bool {
        let bus = &self.enumerator;
        names.iter().any(|name| bus.eq_ignore_ascii_case(name))
    }

    fn is_bluetooth(&self) -> bool {
        let bus = self.enumerator.to_ascii_uppercase();
        bus.starts_with("BTH")
    }

    /// Criado por um programa ou pelo próprio Windows, sem hardware.
    pub fn is_software(&self) -> bool {
        self.is_on_bus(&["ROOT", "SWD", "SW", "HTREE", "UMB", "TERMINPUT_BUS"])
    }

    /// Se os identificadores trazem número de série ou endereço Bluetooth.
    pub fn is_id_private(&self) -> bool {
        self.unique_id || self.is_bluetooth()
    }

    pub fn are_hardware_ids_private(&self) -> bool {
        self.is_bluetooth()
    }

    fn any_id(&self, test: impl Fn(&str) -> bool) -> bool {
        let ids = self.hardware_ids.iter().chain(&self.compatible_ids);
        ids.map(|id| id.to_ascii_uppercase()).any(|id| test(&id))
    }

    /// As classes têm nomes fixos em inglês, em qualquer idioma do Windows.
    pub fn category(&self) -> Category {
        let class = self.class.as_deref().unwrap_or_default();
        match class.to_ascii_lowercase().as_str() {
            "processor" => Category::Processor,
            "display" => Category::Display,
            "monitor" => Category::Monitor,
            "usb" => self.usb_category(),
            "usbdevice" => Category::UsbDevice,
            "bluetooth" => Category::Bluetooth,
            "net" => Category::Network,
            "media" => Category::Audio,
            // O identificador do Windows separa captura (1) de reprodução (0).
            "audioendpoint" if self.id.contains("{0.0.1.") => Category::Microphone,
            "audioendpoint" => Category::Output,
            "scsiadapter" | "hdc" => Category::StorageController,
            "diskdrive" => Category::Disk,
            "keyboard" => Category::Keyboard,
            "mouse" => Category::Mouse,
            "xnacomposite" | "xboxcomposite" => Category::Input,
            // Controles de jogo, telas sensíveis ao toque e canetas.
            "hidclass"
                if self.any_id(|id| {
                    id.contains("HID_DEVICE_SYSTEM_GAME") || id.contains("HID_DEVICE_UP:000D")
                }) =>
            {
                Category::Input
            }
            "hidclass" => Category::Hid,
            "camera" => Category::Camera,
            "image" if self.any_id(|id| id.starts_with("USB\\CLASS_0E")) => Category::Camera,
            "printer" | "printqueue" => Category::Printer,
            "system" if self.is_on_bus(&["PCI"]) => Category::PciController,
            "" if self.is_on_bus(&["USB"]) => Category::UsbDevice,
            _ => Category::Other,
        }
    }

    fn usb_category(&self) -> Category {
        if self.is_on_bus(&["PCI"]) {
            return Category::UsbController;
        }
        let service = self.driver.service.as_deref().unwrap_or_default();
        let hub = service.to_ascii_lowercase().starts_with("usbhub")
            || self.any_id(|id| id.contains("ROOT_HUB") || id.starts_with("USB\\CLASS_09"));
        if hub {
            Category::UsbHub
        } else {
            Category::UsbDevice
        }
    }

    pub fn state(&self) -> State {
        if !self.present {
            let external = self.removable
                || self.is_bluetooth()
                || self.is_on_bus(&["USB", "USBSTOR", "HID", "DISPLAY", "SWD"]);
            return if external {
                State::Disconnected
            } else {
                State::Absent
            };
        }
        let Some(status) = self.status else {
            return State::Unknown;
        };
        match status.problem {
            _ if status.disconnected => State::Disconnected,
            None => State::Working,
            Some(22 | 29) => State::Disabled,
            Some(1 | 28) => State::DriverMissing,
            Some(3 | 18 | 19 | 31 | 32 | 34 | 37..=41 | 48 | 49 | 52) => State::DriverError,
            Some(45) => State::Disconnected,
            Some(_) => State::Problem,
        }
    }

    /// Explicação do código de problema, o mesmo do Gerenciador de
    /// Dispositivos.
    pub fn problem(&self) -> Option<String> {
        let code = self.status?.problem?;
        let text = match code {
            1 => "o dispositivo não está configurado",
            3 => "o driver pode estar corrompido, ou falta memória",
            10 => "o dispositivo não pode ser iniciado",
            12 => "faltam recursos livres para o dispositivo",
            14 => "é preciso reiniciar o computador",
            18 => "o driver precisa ser reinstalado",
            19 => "a configuração do driver está corrompida no Registro",
            21 => "o Windows está removendo o dispositivo",
            22 => "o dispositivo foi desativado",
            24 => "o dispositivo não está presente ou não funciona corretamente",
            28 => "não há driver instalado",
            29 => "o firmware desativou o dispositivo",
            31 => "o Windows não conseguiu carregar o driver",
            32 => "o serviço do driver está desativado",
            37 => "o driver falhou ao iniciar",
            39 => "o driver está corrompido ou ausente",
            43 => "o dispositivo informou uma falha e foi interrompido",
            45 => "o dispositivo não está conectado",
            47 => "o dispositivo foi ejetado e espera ser retirado",
            48 => "o Windows bloqueou o driver por ser incompatível",
            52 => "a assinatura do driver não pôde ser verificada",
            _ => "o Windows informou um problema",
        };
        Some(format!("Código {code}: {text}"))
    }

    pub fn bus(&self) -> &str {
        let bus = self.enumerator.as_str();
        match bus.to_ascii_uppercase().as_str() {
            "PCI" => "PCI ou PCI Express",
            "USB" => "USB",
            "USBSTOR" => "USB (armazenamento)",
            "HID" => "HID",
            "ACPI" => "ACPI",
            "DISPLAY" => "Saída de vídeo",
            "HDAUDIO" => "Áudio HD",
            "SCSI" => "SCSI, SATA ou NVMe",
            "STORAGE" => "Volumes",
            _ if self.is_bluetooth() => "Bluetooth",
            _ if self.is_software() => "Nenhum (software)",
            _ => bus,
        }
    }

    pub fn power(&self) -> Option<&'static str> {
        match self.power_state? {
            1 => Some("D0 (ligado)"),
            2 => Some("D1 (economia leve)"),
            3 => Some("D2 (economia)"),
            4 => Some("D3 (suspenso ou desligado)"),
            _ => None,
        }
    }

    /// Identificadores do fabricante e do produto, em hexadecimal.
    pub fn vendor_and_product(&self) -> (Option<String>, Option<String>) {
        // Nestes barramentos os campos são nomes, não identificadores.
        if self.is_on_bus(&["SCSI", "USBSTOR", "STORAGE"]) {
            return (None, None);
        }
        let ids = self.hardware_ids.iter().chain([&self.id]);
        ids.map(|id| {
            let id = id.to_ascii_uppercase();
            let vendor = code(&id, &["VEN_", "VID_", "VID&"]);
            // `DEV_` sozinho pode ser um endereço Bluetooth.
            let product = vendor.as_ref();
            let product = product.and_then(|_| code(&id, &["DEV_", "PID_", "PID&"]));
            (vendor, product)
        })
        .find(|(vendor, _)| vendor.is_some())
        .unwrap_or_default()
    }
}

/// O código que segue um dos marcadores. No Bluetooth ele vem precedido da
/// origem do identificador, então só os quatro últimos dígitos valem.
fn code(id: &str, markers: &[&str]) -> Option<String> {
    let mut found = markers.iter().filter_map(|marker| {
        let rest = &id[id.find(marker)? + marker.len()..];
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric());
        let value = &rest[..end.unwrap_or(rest.len())];
        (3..=8)
            .contains(&value.len())
            .then(|| value[value.len().saturating_sub(4)..].to_owned())
    });
    found.next()
}

/// Mudança pedida pelo usuário.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    /// Volta sozinho quando o computador reinicia.
    DisableUntilRestart,
    Disable,
    Enable,
    Eject,
}

/// Todos os dispositivos de um momento, com sua hierarquia.
#[derive(Debug, Clone, Default)]
pub struct Inventory {
    devices: Vec<Device>,
    index: HashMap<String, usize>,
    children: Vec<Vec<usize>>,
    roots: Vec<usize>,
}

impl Inventory {
    pub fn new(mut devices: Vec<Device>) -> Self {
        devices.sort_by_cached_key(|device| device.title().to_lowercase());
        let index: HashMap<_, _> = devices
            .iter()
            .enumerate()
            .map(|(at, device)| (device.id.to_ascii_uppercase(), at))
            .collect();
        let mut children = vec![Vec::new(); devices.len()];
        let mut roots = Vec::new();
        for (at, device) in devices.iter().enumerate() {
            let parent = device.parent.as_deref().map(str::to_ascii_uppercase);
            match parent.and_then(|id| index.get(&id)) {
                Some(&parent) if parent != at => children[parent].push(at),
                _ => roots.push(at),
            }
        }
        Self {
            devices,
            index,
            children,
            roots,
        }
    }

    pub fn devices(&self) -> &[Device] {
        &self.devices
    }

    pub fn get(&self, id: &str) -> Option<&Device> {
        self.devices.get(self.position(id)?)
    }

    pub fn position(&self, id: &str) -> Option<usize> {
        self.index.get(&id.to_ascii_uppercase()).copied()
    }

    /// Posições dos dispositivos sem pai conhecido.
    pub fn roots(&self) -> &[usize] {
        &self.roots
    }

    pub fn children(&self, at: usize) -> &[usize] {
        self.children.get(at).map_or(&[], Vec::as_slice)
    }

    pub fn parent(&self, device: &Device) -> Option<&Device> {
        self.get(device.parent.as_deref()?)
    }

    /// O dispositivo e tudo o que depende dele.
    fn family(&self, at: usize) -> Vec<&Device> {
        let (mut pending, mut seen) = (vec![at], HashSet::new());
        let mut family = Vec::new();
        while let Some(at) = pending.pop() {
            if let Some(device) = self.devices.get(at).filter(|_| seen.insert(at)) {
                family.push(device);
                pending.extend(self.children(at));
            }
        }
        family
    }

    /// Dispositivos conectados que param junto com este.
    pub fn dependents(&self, device: &Device) -> Vec<&Device> {
        let family = self.position(&device.id).map(|at| self.family(at));
        let others = family.into_iter().flatten().skip(1);
        others.filter(|d| d.state().is_connected()).collect()
    }

    /// O que de fato é ejetado: o próprio dispositivo ou, em um disco, a
    /// unidade removível em que ele está.
    pub fn ejectable<'a>(&'a self, device: &'a Device) -> Option<&'a Device> {
        let ejects = |device: &Device| {
            let holds_disk = || {
                let mut inside = self.dependents(device).into_iter().chain([device]);
                inside.any(|d| d.category() == Category::Disk)
            };
            device.present && device.removable && (!device.surprise_removal_ok || holds_disk())
        };
        if ejects(device) {
            return Some(device);
        }
        let parent = self.parent(device)?;
        (device.category() == Category::Disk && ejects(parent)).then_some(parent)
    }

    /// Motivo para não permitir a operação, ou `Ok` quando ela é aceitável.
    pub fn check(&self, device: &Device, operation: Operation) -> Result<(), String> {
        let state = device.state();
        match operation {
            Operation::Enable if state == State::Disabled => return Ok(()),
            Operation::Enable => return Err("O dispositivo não está desativado.".into()),
            _ if !device.present => return Err("O dispositivo não está conectado.".into()),
            Operation::Eject => {
                if self.ejectable(device).is_none_or(|d| d.id != device.id) {
                    return Err("O Windows não oferece remoção segura para ele.".into());
                }
            }
            Operation::Disable | Operation::DisableUntilRestart => {
                if state == State::Disabled {
                    return Err("O dispositivo já está desativado.".into());
                }
                if !device.status.is_some_and(|status| status.can_disable) {
                    return Err("O Windows não permite desativar este dispositivo.".into());
                }
            }
        }
        self.protect(device, operation)
    }

    /// Itens sem os quais o computador pode não iniciar ou ficar sem controle.
    fn protect(&self, device: &Device, operation: Operation) -> Result<(), String> {
        const ESSENTIAL: &[&str] = &["System", "Computer", "Processor", "Firmware", "Battery"];
        const SECURITY: &[&str] = &["SecurityDevices", "SecurityAccelerator"];
        const STORAGE: &[&str] = &[
            "DiskDrive",
            "SCSIAdapter",
            "HDC",
            "Volume",
            "VolumeSnapshot",
            "CDROM",
        ];
        let blocked = |reason: &str| Err(format!("Protegido: {reason}."));
        if device.class_is(ESSENTIAL) {
            return blocked("faz parte do funcionamento básico do computador");
        }
        let affected = self.position(&device.id).map(|at| self.family(at));
        let affected = affected.unwrap_or_default();
        if affected.iter().any(|d| d.class_is(SECURITY)) {
            return blocked("é um componente de segurança, usado por recursos como o BitLocker");
        }
        // Ejetar é a forma segura de soltar um disco. O próprio Windows recusa
        // quando ele está em uso.
        if operation != Operation::Eject && affected.iter().any(|d| d.class_is(STORAGE)) {
            return blocked("dá acesso a discos, e o Windows ou seus arquivos podem estar neles");
        }
        let lost: HashSet<&str> = affected.iter().map(|d| d.id.as_str()).collect();
        for (category, name) in [
            (Category::Display, "a única placa de vídeo ativa"),
            (Category::Keyboard, "o único teclado ativo"),
            (Category::Mouse, "o único mouse ativo"),
        ] {
            let active = |d: &&Device| {
                d.category() == category && d.state() == State::Working && !d.is_software()
            };
            let mut all = self.devices.iter().filter(active).peekable();
            if all.peek().is_some() && all.all(|d| lost.contains(d.id.as_str())) {
                let verb = if device.category() == category {
                    "é"
                } else {
                    "controla"
                };
                return blocked(&format!("{verb} {name}"));
            }
        }
        Ok(())
    }

    /// Quantidades por estado e por categoria, sem nomes nem identificadores.
    pub fn summary(&self) -> String {
        let mut states: BTreeMap<_, usize> = BTreeMap::new();
        let mut categories: BTreeMap<_, usize> = BTreeMap::new();
        let mut codes: BTreeMap<u32, usize> = BTreeMap::new();
        for device in &self.devices {
            let state = device.state();
            *states.entry(state).or_default() += 1;
            if state.is_connected() {
                *categories.entry(device.category()).or_default() += 1;
            }
            if let Some(code) = device.status.and_then(|status| status.problem) {
                *codes.entry(code).or_default() += 1;
            }
        }
        let join = |items: Vec<String>| items.join(", ");
        let states = states.iter().map(|(s, n)| format!("{n} {}", s.label()));
        let categories = categories.iter().map(|(c, n)| format!("{n} {}", c.label()));
        let codes = codes.iter().map(|(code, n)| format!("código {code}: {n}"));
        let mut text = join(states.collect()).to_lowercase();
        for (title, items) in [
            ("problemas", join(codes.collect())),
            ("conectados", join(categories.collect())),
        ] {
            if !items.is_empty() {
                text += &format!("; {title}: {items}");
            }
        }
        text
    }
}

/// O que mudou em um dispositivo entre duas leituras.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Connected,
    Disconnected,
    State(State),
}

/// Mudanças entre duas leituras. Um aparelho costuma criar vários
/// dispositivos; só o que contém os outros é relatado.
pub fn changes(before: &Inventory, after: &Inventory) -> Vec<(Device, Change)> {
    let connected = |inventory: &Inventory, id: &str| {
        let device = inventory.get(id);
        device.is_some_and(|device| device.state().is_connected())
    };
    let arrived = |id: &str| connected(after, id) && !connected(before, id);
    let left = |id: &str| connected(before, id) && !connected(after, id);
    let mut changes = Vec::new();
    for device in after.devices.iter().filter(|d| !d.is_software()) {
        let parent = device.parent.as_deref();
        let previous = before.get(&device.id).map(Device::state);
        if arrived(&device.id) {
            if !parent.is_some_and(arrived) {
                changes.push((device.clone(), Change::Connected));
            }
        } else if connected(after, &device.id) && previous != Some(device.state()) {
            changes.push((device.clone(), Change::State(device.state())));
        }
    }
    // Quem saiu pode nem constar mais da leitura nova.
    for device in before.devices.iter().filter(|d| !d.is_software()) {
        if left(&device.id) && !device.parent.as_deref().is_some_and(left) {
            changes.push((device.clone(), Change::Disconnected));
        }
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, class: &str, parent: &str) -> Device {
        Device {
            id: id.into(),
            parent: Some(parent.into()),
            name: Some(id.into()),
            class: Some(class.into()),
            enumerator: id.split('\\').next().unwrap_or_default().into(),
            present: true,
            status: Some(NodeStatus {
                can_disable: true,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    /// Dois controladores USB: um com teclado e mouse, outro com um pendrive.
    fn computer() -> Vec<Device> {
        let mut stick = device("USB\\STICK", "USB", "PCI\\XHCI2");
        stick.removable = true;
        vec![
            device("HTREE\\ROOT", "", ""),
            device("PCI\\GPU", "Display", "HTREE\\ROOT"),
            device("PCI\\XHCI1", "USB", "HTREE\\ROOT"),
            device("HID\\KEYBOARD", "Keyboard", "PCI\\XHCI1"),
            device("HID\\MOUSE", "Mouse", "pci\\xhci1"),
            device("PCI\\XHCI2", "USB", "HTREE\\ROOT"),
            stick,
            device("USBSTOR\\DISK", "DiskDrive", "USB\\STICK"),
            device("USB\\CAMERA", "Camera", "PCI\\XHCI2"),
            device("ACPI\\TPM", "SecurityDevices", "HTREE\\ROOT"),
        ]
    }

    fn check(inventory: &Inventory, id: &str, operation: Operation) -> Result<(), String> {
        inventory.check(inventory.get(id).unwrap(), operation)
    }

    #[test]
    fn essential_devices_cannot_be_disabled() {
        let inventory = Inventory::new(computer());
        for id in [
            "PCI\\GPU",
            "HID\\KEYBOARD",
            "HID\\MOUSE",
            // Controla o único teclado.
            "PCI\\XHCI1",
            // Contém um disco.
            "PCI\\XHCI2",
            "USB\\STICK",
            "USBSTOR\\DISK",
            "ACPI\\TPM",
        ] {
            let result = check(&inventory, id, Operation::Disable);
            assert!(result.is_err_and(|e| e.starts_with("Protegido")), "{id}");
        }
        assert_eq!(check(&inventory, "USB\\CAMERA", Operation::Disable), Ok(()));
    }

    #[test]
    fn a_second_keyboard_releases_the_first() {
        let mut devices = computer();
        devices.push(device("HID\\KEYBOARD2", "Keyboard", "HTREE\\ROOT"));
        let inventory = Inventory::new(devices);
        let result = check(&inventory, "HID\\KEYBOARD", Operation::DisableUntilRestart);
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn windows_refusal_and_current_state_are_respected() {
        let mut devices = computer();
        let camera = devices.iter_mut().find(|d| d.id == "USB\\CAMERA").unwrap();
        camera.status = Some(NodeStatus::default());
        let inventory = Inventory::new(devices.clone());
        assert!(check(&inventory, "USB\\CAMERA", Operation::Disable).is_err());
        assert!(check(&inventory, "USB\\CAMERA", Operation::Enable).is_err());

        let camera = devices.iter_mut().find(|d| d.id == "USB\\CAMERA").unwrap();
        camera.status = Some(NodeStatus {
            problem: Some(22),
            can_disable: true,
            ..Default::default()
        });
        let inventory = Inventory::new(devices);
        assert_eq!(check(&inventory, "USB\\CAMERA", Operation::Enable), Ok(()));
        assert!(check(&inventory, "USB\\CAMERA", Operation::Disable).is_err());
    }

    #[test]
    fn a_disk_is_ejected_with_its_unit() {
        let inventory = Inventory::new(computer());
        let disk = inventory.get("USBSTOR\\DISK").unwrap();
        let unit = inventory.ejectable(disk).unwrap();
        assert_eq!(unit.id, "USB\\STICK");
        assert_eq!(inventory.check(unit, Operation::Eject), Ok(()));
        let camera = inventory.get("USB\\CAMERA").unwrap();
        assert!(inventory.ejectable(camera).is_none());
    }

    #[test]
    fn states_follow_presence_and_problem_code() {
        let mut camera = device("USB\\CAMERA", "Camera", "");
        let mut state = |problem| {
            camera.status = Some(NodeStatus {
                problem,
                ..Default::default()
            });
            camera.state()
        };
        assert_eq!(state(None), State::Working);
        assert_eq!(state(Some(10)), State::Problem);
        assert_eq!(state(Some(22)), State::Disabled);
        assert_eq!(state(Some(28)), State::DriverMissing);
        assert_eq!(state(Some(39)), State::DriverError);
        camera.status = None;
        assert_eq!(camera.state(), State::Unknown);
        camera.present = false;
        assert_eq!(camera.state(), State::Disconnected);
        let mut board = device("PCI\\OLD", "Net", "");
        board.present = false;
        assert_eq!(board.state(), State::Absent);
    }

    #[test]
    fn vendor_and_product_come_from_the_identifiers() {
        let codes = |id: &str| {
            let (vendor, product) = device(id, "", "").vendor_and_product();
            (vendor.unwrap_or_default(), product.unwrap_or_default())
        };
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(
            codes("PCI\\VEN_10DE&DEV_2206&SUBSYS_1"),
            pair("10DE", "2206")
        );
        assert_eq!(codes("USB\\VID_046D&PID_C52B\\6&1"), pair("046D", "C52B"));
        assert_eq!(
            codes("BTHENUM\\{1124}_VID&0002046D_PID&B342\\7"),
            pair("046D", "B342")
        );
        // Endereço Bluetooth, não produto.
        assert_eq!(codes("BTHENUM\\DEV_A1B2C3D4E5F6\\7"), pair("", ""));
    }

    #[test]
    fn categories_separate_controllers_hubs_and_audio_directions() {
        let category = |id: &str, class: &str| device(id, class, "").category();
        assert_eq!(category("PCI\\X", "USB"), Category::UsbController);
        assert_eq!(category("USB\\X", "USB"), Category::UsbDevice);
        let mut hub = device("USB\\ROOT_HUB30\\4", "USB", "");
        hub.driver.service = Some("USBHUB3".into());
        assert_eq!(hub.category(), Category::UsbHub);
        let endpoint = "SWD\\MMDEVAPI\\{0.0.1.00000000}.{A}";
        assert_eq!(category(endpoint, "AudioEndpoint"), Category::Microphone);
        assert_eq!(category("PCI\\X", "System"), Category::PciController);
        assert_eq!(category("ACPI\\X", "System"), Category::Other);
    }

    #[test]
    fn plugging_one_unit_is_reported_once() {
        let with = Inventory::new(computer());
        let mut devices = computer();
        devices.retain(|d| !d.id.contains("STICK") && !d.id.contains("DISK"));
        let without = Inventory::new(devices);
        let names = |changes: Vec<(Device, Change)>| -> Vec<_> {
            changes.into_iter().map(|(d, c)| (d.id, c)).collect()
        };
        let stick = || "USB\\STICK".to_owned();
        assert_eq!(
            names(changes(&without, &with)),
            [(stick(), Change::Connected)]
        );
        assert_eq!(
            names(changes(&with, &without)),
            [(stick(), Change::Disconnected)]
        );
        assert!(changes(&with, &with).is_empty());
    }
}
