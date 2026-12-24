//! Processos em execução e o uso de GPU de cada um.
//!
//! A lista vem de uma única consulta ao kernel, que informa todos os processos
//! sem exigir permissão para abri-los.

use std::collections::HashMap;

use windows::{
    Wdk::System::SystemInformation::{
        NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS, SystemProcessInformation,
    },
    Win32::{
        Foundation::{STATUS_INFO_LENGTH_MISMATCH, UNICODE_STRING},
        Storage::FileSystem::{
            GetFileVersionInfoSizeW, GetFileVersionInfoW, QueryDosDeviceW, VerQueryValueW,
        },
        System::{
            SystemInformation::GetSystemWindowsDirectoryW,
            WindowsProgramming::SYSTEM_PROCESS_INFORMATION as Info,
        },
    },
    core::{HSTRING, PWSTR, w},
};

use super::{perf::Counters, read, wide_to_string};
use crate::core::{
    compat::ProbeResult,
    error::CollectorError,
    hardware::Field,
    telemetry::{Process, ProcessReadings},
};

/// Início de `SYSTEM_PROCESS_INFORMATION`, que o SDK declara só como reservado.
#[repr(C)]
#[derive(Clone, Copy)]
struct Times {
    private_working_set: i64,
    hard_faults: u32,
    peak_threads: u32,
    cycles: u64,
    created: i64,
    user: i64,
    kernel: i64,
}

const _: () = assert!(size_of::<Times>() == 48);

/// O que se sabe de um executável. Não muda enquanto o processo existe.
#[derive(Debug, Clone, Default)]
struct Image {
    description: Option<String>,
    is_system: bool,
}

/// Lista de processos, com o que já se sabe de cada um.
pub struct ProcessList {
    buffer: Vec<u64>,
    /// Por número e instante de criação do processo.
    images: HashMap<(u32, i64), Image>,
    /// Dispositivo de cada unidade, como `\Device\HarddiskVolume3` e `C:`.
    drives: Vec<(String, String)>,
    windows_dir: String,
}

pub struct ProcessSensors {
    counters: Field<Counters>,
    list: ProcessList,
}

const ENGINES: usize = 0;
const MEMORY: usize = 1;

impl ProcessSensors {
    pub fn open() -> Self {
        let counters = Counters::open(&[
            w!(r"\GPU Engine(*)\Utilization Percentage"),
            w!(r"\GPU Process Memory(*)\Dedicated Usage"),
        ]);
        if let Ok(counters) = &counters {
            // Uma falha aqui se repete, e é informada, na primeira leitura.
            let _ = counters.collect();
        }
        Self {
            counters,
            list: ProcessList::new(),
        }
    }

    pub fn read(&mut self) -> Field<ProcessReadings> {
        let processes = self.list.read()?;
        let counters = self.counters.as_ref().map_err(Clone::clone);
        let counters = counters.and_then(|c| c.collect().map(|()| c));
        Ok(ProcessReadings {
            processes,
            gpu_engines: counters.clone().and_then(|c| c.values(ENGINES)),
            gpu_memory: counters.and_then(|c| c.values(MEMORY)),
        })
    }
}

impl ProcessList {
    pub fn new() -> Self {
        let mut directory = [0; 260];
        // SAFETY: o tamanho do buffer vai junto com ele.
        unsafe { GetSystemWindowsDirectoryW(Some(&mut directory)) };
        Self {
            buffer: vec![0; 64 * 1024],
            images: HashMap::new(),
            drives: drives(),
            windows_dir: format!("{}\\", wide_to_string(&directory)).to_lowercase(),
        }
    }

    pub fn read(&mut self) -> Field<Vec<Process>> {
        self.query()?;
        let size = size_of_val(self.buffer.as_slice());
        // SAFETY: qualquer padrão de bits é válido para `u8`.
        let bytes = unsafe { std::slice::from_raw_parts(self.buffer.as_ptr().cast::<u8>(), size) };
        let mut found = Vec::new();
        let mut offset = 0;
        while let Some(item) = bytes.get(offset..) {
            // SAFETY: as duas estruturas só têm números e ponteiros, e `read`
            // confere o tamanho.
            let Some((info, times)) =
                (unsafe { read::<Info>(item).zip(read::<Times>(&item[size_of::<u64>()..])) })
            else {
                break;
            };
            let id = info.UniqueProcessId.0 as usize as u32;
            // O número zero é o tempo ocioso, e não um processo.
            if id != 0 {
                // SAFETY: o nome aponta para dentro do buffer, ainda intacto.
                let executable = unsafe { text(&info.ImageName) };
                found.push(Process {
                    id,
                    created: times.created,
                    executable,
                    description: None,
                    is_system: false,
                    cpu_time: (times.user + times.kernel).max(0).cast_unsigned(),
                    memory: times.private_working_set.max(0).cast_unsigned(),
                });
            }
            if info.NextEntryOffset == 0 {
                break;
            }
            offset += info.NextEntryOffset as usize;
        }
        self.identify(&mut found);
        Ok(found)
    }

    /// Preenche o buffer, aumentando-o conforme a quantidade de processos.
    fn query(&mut self) -> Field<()> {
        loop {
            let size = size_of_val(self.buffer.as_slice()) as u32;
            let mut needed = 0;
            // SAFETY: o buffer é válido e o tamanho informado é o dele.
            let status = unsafe {
                NtQuerySystemInformation(
                    SystemProcessInformation,
                    self.buffer.as_mut_ptr().cast(),
                    size,
                    &mut needed,
                )
            };
            if status.is_ok() {
                return Ok(());
            }
            if status != STATUS_INFO_LENGTH_MISMATCH || size > 256 * 1024 * 1024 {
                let code = status.0.cast_unsigned();
                let detail = format!("código NTSTATUS 0x{code:08X}");
                return Err(CollectorError::Query(detail));
            }
            // A folga cobre processos criados entre uma chamada e outra.
            let words = needed.max(size) as usize / size_of::<u64>();
            self.buffer.resize(words + 16 * 1024, 0);
        }
    }

    /// Nome do aplicativo e origem de cada processo. Só consulta os novos.
    fn identify(&mut self, processes: &mut [Process]) {
        let key = |process: &Process| (process.id, process.created);
        let mut known = std::mem::take(&mut self.images);
        for process in processes {
            let image = known
                .remove(&key(process))
                .unwrap_or_else(|| self.image(process));
            process.description.clone_from(&image.description);
            process.is_system = image.is_system;
            self.images.insert(key(process), image);
        }
    }

    fn image(&self, process: &Process) -> Image {
        // O kernel e seus processos auxiliares não têm um arquivo executável.
        if !process.executable.contains('.') {
            return Image {
                description: None,
                is_system: true,
            };
        }
        let Some(path) = native_path(process.id).and_then(|p| drive_path(&self.drives, &p)) else {
            return Image::default();
        };
        Image {
            description: description(&path),
            is_system: path.to_lowercase().starts_with(&self.windows_dir),
        }
    }
}

/// Troca o nome do dispositivo pela letra da unidade.
pub fn drive_path(drives: &[(String, String)], native: &str) -> Option<String> {
    drives.iter().find_map(|(device, letter)| {
        let rest = native.strip_prefix(device.as_str())?;
        rest.starts_with('\\').then(|| format!("{letter}{rest}"))
    })
}

/// SAFETY: o ponteiro precisa ser nulo ou válido pelo comprimento informado.
unsafe fn text(name: &UNICODE_STRING) -> String {
    if name.Buffer.is_null() {
        return "System".into();
    }
    let length = usize::from(name.Length) / size_of::<u16>();
    // SAFETY: garantido por quem chama.
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(name.Buffer.0, length) })
}

/// Nome de dispositivo e letra de cada unidade.
pub fn drives() -> Vec<(String, String)> {
    ('A'..='Z')
        .filter_map(|letter| {
            let drive = format!("{letter}:");
            let mut device = [0; 512];
            // SAFETY: o tamanho do buffer vai junto com ele.
            let length = unsafe { QueryDosDeviceW(&HSTRING::from(&drive), Some(&mut device)) };
            (length > 0).then(|| (wide_to_string(&device), drive))
        })
        .collect()
}

/// Caminho do executável, na forma `\Device\HarddiskVolume3\...`. Esta consulta
/// vale também para os serviços que um usuário comum não pode abrir.
fn native_path(id: u32) -> Option<String> {
    const SYSTEM_PROCESS_ID_INFORMATION: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(88);
    #[repr(C)]
    struct ProcessImage {
        id: usize,
        name: UNICODE_STRING,
    }
    let mut buffer = vec![0u16; 32 * 1024 - 1];
    let mut query = ProcessImage {
        id: id as usize,
        name: UNICODE_STRING {
            Length: 0,
            MaximumLength: size_of_val(buffer.as_slice()) as u16,
            Buffer: PWSTR(buffer.as_mut_ptr()),
        },
    };
    // SAFETY: a estrutura e o buffer apontado por ela vivem durante a chamada.
    let status = unsafe {
        NtQuerySystemInformation(
            SYSTEM_PROCESS_ID_INFORMATION,
            (&raw mut query).cast(),
            size_of::<ProcessImage>() as u32,
            &mut 0,
        )
    };
    // SAFETY: o Windows preencheu o comprimento do que escreveu no buffer.
    status.is_ok().then(|| unsafe { text(&query.name) })
}

/// Descrição gravada pelo desenvolvedor no executável, como "Google Chrome".
fn description(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    // SAFETY: os tamanhos são os informados pelo Windows, e os textos são
    // copiados antes de `data` ser liberado.
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        let mut data = vec![0u8; size as usize];
        if size == 0 || GetFileVersionInfoW(&path, None, size, data.as_mut_ptr().cast()).is_err() {
            return None;
        }
        let value = |key: &str| {
            let (mut start, mut length) = (std::ptr::null_mut(), 0);
            let key = HSTRING::from(key);
            VerQueryValueW(data.as_ptr().cast(), &key, &mut start, &mut length)
                .as_bool()
                .then_some((start.cast::<u16>().cast_const(), length as usize))
                .filter(|(start, length)| !start.is_null() && *length > 0)
        };
        // Dois números: idioma e página de código. O comprimento vem em bytes.
        let (translation, _) = value(r"\VarFileInfo\Translation").filter(|(_, n)| *n >= 4)?;
        let (language, page) = (
            translation.read_unaligned(),
            translation.add(1).read_unaligned(),
        );
        let key = format!(r"\StringFileInfo\{language:04x}{page:04x}\FileDescription");
        // Nos textos, o comprimento vem em caracteres.
        let (start, length) = value(&key)?;
        let text = wide_to_string(std::slice::from_raw_parts(start, length));
        (!text.is_empty()).then_some(text)
    }
}

/// Só quantidades: os nomes revelariam o que a pessoa usa.
pub fn probe() -> ProbeResult {
    let mut sensors = ProcessSensors::open();
    // O uso de GPU é uma taxa: a primeira coleta serve só de referência.
    std::thread::sleep(std::time::Duration::from_millis(250));
    let readings = match sensors.read() {
        Ok(readings) => readings,
        Err(error) => return ProbeResult::error(error.to_string()),
    };
    let count = |list: Field<Vec<(String, f64)>>| match list {
        Ok(list) => list.len().to_string(),
        Err(error) => error.to_string(),
    };
    let processes = &readings.processes;
    let named = processes.iter().filter(|p| p.description.is_some()).count();
    let system = processes.iter().filter(|p| p.is_system).count();
    let detail = format!(
        "{} processos, {named} com nome do aplicativo, {system} do Windows; motores de GPU: {}; \
         memória de vídeo: {}",
        processes.len(),
        count(readings.gpu_engines),
        count(readings.gpu_memory),
    );
    if named == 0 {
        return ProbeResult::partial(detail);
    }
    ProbeResult::ok(detail)
}
