//! Suporte mínimo a Linux, usado no desenvolvimento. A coleta completa é da
//! Fase 7.

use std::{fs, io, os::unix::fs::MetadataExt, path::Path, time::SystemTime};

use crate::{
    core::{
        compat::{Probe, ProbeId, ProbeResult},
        disk_usage::{Entry, EntryKind},
        error::CollectorError,
    },
    platform::CpuTimes,
};

pub fn cpu_times() -> Result<Vec<CpuTimes>, CollectorError> {
    let stat =
        fs::read_to_string("/proc/stat").map_err(|e| CollectorError::Query(e.to_string()))?;
    Ok(parse_stat(&stat))
}

/// Linhas `cpuN user nice system idle iowait irq softirq steal ...`.
fn parse_stat(stat: &str) -> Vec<CpuTimes> {
    stat.lines()
        .filter(|line| line.starts_with("cpu") && !line.starts_with("cpu "))
        .map(|line| {
            let fields = line.split_whitespace().skip(1).take(8);
            let values: Vec<u64> = fields.filter_map(|v| v.parse().ok()).collect();
            CpuTimes {
                idle: values.iter().skip(3).take(2).sum(),
                total: values.iter().sum(),
            }
        })
        .collect()
}

pub fn list_dir(path: &Path) -> Result<Vec<Entry>, CollectorError> {
    let failed = |error: io::Error| match error.kind() {
        io::ErrorKind::PermissionDenied => CollectorError::PermissionDenied(error.to_string()),
        _ => CollectorError::Query(error.to_string()),
    };
    let entries = fs::read_dir(path).map_err(failed)?;
    // Um item que some durante a leitura não invalida os demais.
    Ok(entries
        .flatten()
        .filter_map(|entry| {
            let data = entry.metadata().ok()?;
            let kind = match data.file_type() {
                t if t.is_dir() => EntryKind::Folder,
                t if t.is_file() => EntryKind::File,
                _ => EntryKind::Skipped,
            };
            let seconds = |time: io::Result<SystemTime>| {
                let since = time.ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()?;
                since.as_secs().try_into().ok()
            };
            Some(Entry {
                name: entry.file_name(),
                kind,
                allocated: data.blocks() * 512,
                id: Some(data.ino()),
                created: seconds(data.created()),
                modified: seconds(data.modified()),
            })
        })
        .collect())
}

pub fn probes() -> Vec<Probe> {
    vec![Probe {
        id: ProbeId::Hwmon,
        name: "hwmon",
        purpose: "Temperaturas, tensões e ventoinhas",
        run: hwmon,
    }]
}

fn hwmon() -> ProbeResult {
    let names: Vec<String> = match fs::read_dir("/sys/class/hwmon") {
        Ok(entries) => entries
            .flatten()
            .filter_map(|e| fs::read_to_string(e.path().join("name")).ok())
            .map(|name| name.trim().to_owned())
            .collect(),
        Err(_) => Vec::new(),
    };
    if names.is_empty() {
        ProbeResult::unsupported("nenhum sensor exposto pelo kernel")
    } else {
        ProbeResult::ok(names.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_lists_each_thread_and_skips_the_total() {
        let stat = "cpu  9 9 9 9 9 9 9 9 0 0\ncpu0 10 0 5 80 5 0 0 0 0 0\ncpu1 1 1 1 1 1 1 1 1 7 7\nintr 5\n";
        let expected = [
            CpuTimes {
                idle: 85,
                total: 100,
            },
            CpuTimes { idle: 2, total: 8 },
        ];
        assert_eq!(parse_stat(stat), expected);
    }
}
