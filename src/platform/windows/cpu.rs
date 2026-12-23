//! Tempos de processador.
//!
//! Lidos direto do kernel, e não por contadores de desempenho: estes podem
//! estar desativados ou corrompidos, e a `sysinfo` devolve 0 % nesse caso.

use windows::{
    Wdk::System::SystemInformation::{
        NtQuerySystemInformation, SystemProcessorPerformanceInformation,
    },
    Win32::System::WindowsProgramming::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION as Performance,
};

use crate::{core::error::CollectorError, platform::CpuTimes};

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
