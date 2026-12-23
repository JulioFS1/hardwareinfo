//! Montagem de leituras de um mesmo componente.

use crate::core::{
    hardware::{Field, provided},
    metrics::{DeviceId, Metric, MetricSample, Origin, Source, Unit},
};

/// Acumula leituras. Componente, fonte e natureza valem para as chamadas
/// seguintes, até serem trocados.
pub struct Batch {
    device: DeviceId,
    source: Source,
    origin: Origin,
    samples: Vec<MetricSample>,
}

impl Batch {
    pub fn new(device: DeviceId, source: Source) -> Self {
        Self {
            device,
            source,
            origin: Origin::Detected,
            samples: Vec::new(),
        }
    }

    pub fn device(&mut self, device: DeviceId) -> &mut Self {
        self.device = device;
        self
    }

    pub fn from(&mut self, source: Source, origin: Origin) -> &mut Self {
        self.source = source;
        self.origin = origin;
        self
    }

    pub fn text<T: ToString>(&mut self, metric: Metric, value: Field<T>) -> &mut Self {
        self.push(metric, Unit::None, value.map(|v| v.to_string()))
    }

    pub fn number<T: Into<f64>>(&mut self, metric: Metric, unit: Unit, v: Field<T>) -> &mut Self {
        self.push(metric, unit, v.map(Into::into))
    }

    /// Quantidade de bytes. Acima de 2^53 há arredondamento, irrelevante aqui.
    pub fn bytes(&mut self, metric: Metric, value: Field<u64>) -> &mut Self {
        self.push(metric, Unit::Bytes, value.map(|v| v as f64))
    }

    pub fn yes_no(&mut self, metric: Metric, value: Field<bool>) -> &mut Self {
        self.text(metric, value.map(|v| if v { "Sim" } else { "Não" }))
    }

    /// Campo opcional: ausente significa que a fonte não o informou.
    pub fn optional<T: ToString>(&mut self, metric: Metric, value: Option<T>) -> &mut Self {
        self.text(metric, provided(value))
    }

    fn push<V: Into<crate::core::metrics::Value>>(
        &mut self,
        metric: Metric,
        unit: Unit,
        value: Field<V>,
    ) -> &mut Self {
        self.samples.push(MetricSample::from_result(
            self.device.clone(),
            metric,
            unit,
            self.source,
            self.origin,
            value,
        ));
        self
    }

    pub fn finish(self) -> Vec<MetricSample> {
        self.samples
    }
}
