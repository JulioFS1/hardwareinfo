//! Informações gerais do sistema operacional.

use std::time::Duration;

use sysinfo::System;

use super::{Collector, CollectorInfo, SampleResult, os_error};
use crate::core::metrics::{DeviceId, Metric, MetricSample, Origin, Source, Unit, metric};

pub struct SystemCollector;

fn text(name: Metric, value: Result<String, sysinfo::Error>) -> MetricSample {
    MetricSample::from_result(
        DeviceId::SYSTEM,
        name,
        Unit::None,
        Source::OperatingSystem,
        Origin::Detected,
        value.map_err(os_error),
    )
}

impl Collector for SystemCollector {
    fn info(&self) -> CollectorInfo {
        CollectorInfo {
            id: "system",
            name: "Sistema",
            min_interval: Duration::from_secs(1),
            default_interval: Some(Duration::from_secs(5)),
        }
    }

    fn inventory(&mut self) -> SampleResult {
        Ok(vec![
            text(metric::HOST_NAME, System::host_name()),
            text(metric::OS_NAME, System::long_os_version()),
            text(metric::OS_KERNEL, System::kernel_version()),
            text(metric::ARCH, Ok(System::cpu_arch())),
        ])
    }

    fn sample(&mut self) -> SampleResult {
        Ok(vec![MetricSample::from_result(
            DeviceId::SYSTEM,
            metric::UPTIME,
            Unit::Seconds,
            Source::OperatingSystem,
            Origin::Measured,
            System::uptime().map(|s| s as f64).map_err(os_error),
        )])
    }
}
