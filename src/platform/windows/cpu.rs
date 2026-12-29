//! Tempos, topologia e dados do Registro sobre o processador.
//!
//! Os tempos são lidos direto do kernel, e não por contadores de desempenho: estes podem
//! estar desativados ou corrompidos, e a `sysinfo` devolve 0 % nesse caso.

use windows::{
    Wdk::System::SystemInformation::{
        NtQuerySystemInformation, SystemProcessorPerformanceInformation,
    },
    Win32::System::{
        SystemInformation::{
            CACHE_RELATIONSHIP, CacheData, CacheInstruction, GetLogicalProcessorInformationEx,
            LOGICAL_PROCESSOR_RELATIONSHIP, PROCESSOR_RELATIONSHIP, RelationCache,
            RelationProcessorCore,
        },
        WindowsProgramming::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION as Performance,
    },
};

use super::{collector_error, registry};
use crate::{
    core::{
        error::CollectorError,
        hardware::{CpuTopology, Field, provided},
    },
    platform::CpuTimes,
};

const REGISTRY_KEY: &str = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";

/// Esta consulta cobre o grupo de processadores do processo, de até 64.
const MAX_THREADS: usize = 64;

pub fn cpu_times() -> Result<Vec<CpuTimes>, CollectorError> {
    let mut buffer = [Performance::default(); MAX_THREADS];
    let mut returned = 0;
    // SAFETY: o buffer é válido e o tamanho informado é o dele.
    let status = unsafe {
        NtQuerySystemInformation(
            SystemProcessorPerformanceInformation,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            &mut returned,
        )
    };
    if status.is_err() {
        let code = status.0.cast_unsigned();
        return Err(CollectorError::Query(format!(
            "código NTSTATUS 0x{code:08X}"
        )));
    }
    let count = returned as usize / size_of::<Performance>();
    let times = buffer.iter().take(count).map(|p| CpuTimes {
        idle: p.IdleTime.cast_unsigned(),
        // O tempo de kernel já inclui o ocioso.
        total: (p.KernelTime + p.UserTime).cast_unsigned(),
    });
    Ok(times.collect())
}

pub fn cpu_nominal_mhz() -> Field<u32> {
    provided(registry::dword(REGISTRY_KEY, "~MHz")?)
}

/// Revisão do microcódigo em uso. O valor tem oito bytes, com a revisão nos
/// quatro mais altos em processadores Intel e nos mais baixos em alguns AMD.
/// Máquinas virtuais o preenchem com zeros ou uns.
pub fn cpu_microcode() -> Field<u32> {
    let bytes = registry::binary(REGISTRY_KEY, "Update Revision")?;
    let words = bytes.as_chunks::<4>().0.iter().rev();
    provided(
        words
            .map(|b| u32::from_le_bytes(*b))
            .find(|w| ![0, u32::MAX].contains(w)),
    )
}

pub fn physical_cores() -> Field<Vec<PROCESSOR_RELATIONSHIP>> {
    // SAFETY: o tipo é o da relação pedida.
    unsafe { relations(RelationProcessorCore) }
}

pub fn cpu_topology() -> Field<CpuTopology> {
    let mut topology = CpuTopology::default();
    // SAFETY: o tipo é o da relação pedida.
    let caches = unsafe { relations::<CACHE_RELATIONSHIP>(RelationCache)? };
    let cores = physical_cores()?;
    let top = cores.iter().map(|c| c.EfficiencyClass).max().unwrap_or(0);
    let performance = cores.iter().filter(|c| c.EfficiencyClass == top).count();
    if performance < cores.len() {
        topology.hybrid = Some((performance, cores.len() - performance));
    }
    for cache in caches {
        let total = match cache.Level {
            1 if cache.Type == CacheData => &mut topology.l1_data,
            1 if cache.Type == CacheInstruction => &mut topology.l1_instruction,
            2 => &mut topology.l2,
            3 => &mut topology.l3,
            _ => continue,
        };
        *total += u64::from(cache.CacheSize);
    }
    Ok(topology)
}

/// Registros de `GetLogicalProcessorInformationEx`, que têm tamanho variável.
///
/// SAFETY: `T` deve ser a estrutura que o Windows usa para `relation`.
unsafe fn relations<T: Copy>(relation: LOGICAL_PROCESSOR_RELATIONSHIP) -> Field<Vec<T>> {
    /// Campos `Relationship` e `Size`, antes dos dados.
    const HEADER: usize = 8;
    let mut size = 0;
    // SAFETY: a primeira chamada só pede o tamanho e a segunda respeita o
    // buffer, alinhado em oito bytes como o Windows exige.
    let buffer = unsafe {
        // Falha com ERROR_INSUFFICIENT_BUFFER, por definição.
        let _ = GetLogicalProcessorInformationEx(relation, None, &mut size);
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        GetLogicalProcessorInformationEx(relation, Some(buffer.as_mut_ptr().cast()), &mut size)
            .map_err(|e| collector_error(&e))?;
        buffer
    };
    let bytes: Vec<u8> = buffer.iter().flat_map(|w| w.to_le_bytes()).collect();
    let mut rest = bytes.get(..size as usize).unwrap_or_default();
    let mut found = Vec::new();
    while let Some(length) = rest.get(4..HEADER) {
        let length = u32::from_le_bytes([length[0], length[1], length[2], length[3]]) as usize;
        let Some(record) = rest.get(..length).filter(|r| r.len() >= HEADER) else {
            break;
        };
        // SAFETY: garantido por quem chama; o tamanho é conferido em `read`.
        found.extend(unsafe { super::read::<T>(&record[HEADER..]) });
        rest = &rest[length..];
    }
    Ok(found)
}
