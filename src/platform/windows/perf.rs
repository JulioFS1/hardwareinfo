//! Contadores de desempenho (PDH).

use windows::{
    Win32::System::Performance::{
        PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData,
        PdhOpenQueryW,
    },
    core::{PCWSTR, w},
};

use crate::core::compat::ProbeResult;

struct Query(PDH_HQUERY);

impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: o identificador veio de `PdhOpenQueryW` e só é fechado aqui.
        unsafe { PdhCloseQuery(self.0) };
    }
}

/// Abre o contador e faz uma coleta. O erro é o código do PDH.
fn check(path: PCWSTR) -> Result<(), u32> {
    let check = |code: u32| if code == 0 { Ok(()) } else { Err(code) };
    // SAFETY: os ponteiros de saída são válidos e `path` é uma literal.
    unsafe {
        let mut handle = PDH_HQUERY::default();
        check(PdhOpenQueryW(PCWSTR::null(), 0, &mut handle))?;
        let query = Query(handle);
        let mut counter = PDH_HCOUNTER::default();
        check(PdhAddEnglishCounterW(query.0, path, 0, &mut counter))?;
        check(PdhCollectQueryData(query.0))
    }
}

fn result(path: PCWSTR, ok: &str) -> ProbeResult {
    /// Contador, objeto ou instância inexistente, ou coleta sem dados.
    const ABSENT: [u32; 5] = [
        0xC000_0BB8,
        0xC000_0BB9,
        0x8000_07D0,
        0x8000_07D1,
        0x8000_07D5,
    ];
    match check(path) {
        Ok(()) => ProbeResult::ok(ok),
        Err(code) if ABSENT.contains(&code) => {
            ProbeResult::unsupported("contador não existe neste Windows")
        }
        Err(code) => ProbeResult::error(format!("código PDH 0x{code:08X}")),
    }
}

pub fn cpu_counters() -> ProbeResult {
    result(
        w!(r"\Processor Information(_Total)\% Processor Performance"),
        "clock efetivo disponível",
    )
}

pub fn gpu_counters() -> ProbeResult {
    result(
        w!(r"\GPU Engine(*)\Utilization Percentage"),
        "uso por motor disponível",
    )
}
