//! Inventário de dispositivos, refeito a cada conexão ou desconexão.

use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};

use super::scheduler::Notify;
use crate::{
    core::{devices::Inventory, error::CollectorError, hardware::Field, trial},
    platform::{self, DeviceWatch},
};

/// Um aparelho cria vários dispositivos em sequência; espera todos.
const SETTLE: Duration = Duration::from_millis(700);
/// Mudanças que o Windows não avisa, como um fone Bluetooth fora de alcance.
const REFRESH: Duration = Duration::from_secs(60);
/// Intervalo quando o Windows não oferece aviso algum.
const REFRESH_WITHOUT_WATCH: Duration = Duration::from_secs(10);

/// Espera até perguntar de novo ao modo seguro.
const ADMISSION_RETRY: Duration = Duration::from_secs(1);

enum Signal {
    Changed,
    Stop,
}

pub struct DeviceMonitor {
    signals: Sender<Signal>,
    inventories: Receiver<Field<Inventory>>,
}

impl DeviceMonitor {
    pub fn start(notify: Notify) -> Self {
        let (signals, inbox) = mpsc::channel();
        let (sender, inventories) = mpsc::channel();
        let on_change = signals.clone();
        let spawned = thread::Builder::new()
            .name("dispositivos".into())
            .spawn(move || run(on_change, &inbox, &sender, &notify));
        if let Err(error) = spawned {
            tracing::error!(%error, "não foi possível acompanhar os dispositivos");
        }
        Self {
            signals,
            inventories,
        }
    }

    pub fn refresh(&self) {
        // Só falha se a thread já terminou, por falta de suporte.
        let _ = self.signals.send(Signal::Changed);
    }

    pub fn try_inventories(&self) -> impl Iterator<Item = Field<Inventory>> + '_ {
        self.inventories.try_iter()
    }
}

impl Drop for DeviceMonitor {
    fn drop(&mut self) {
        let _ = self.signals.send(Signal::Stop);
    }
}

fn run(
    changed: Sender<Signal>,
    inbox: &Receiver<Signal>,
    inventories: &Sender<Field<Inventory>>,
    notify: &Notify,
) {
    // Espera o modo seguro liberar esta consulta.
    let pass = loop {
        match trial::enter("Lista de dispositivos") {
            Ok(pass) => break pass,
            Err(refusal) => {
                let _ = inventories.send(Err(refusal.into()));
                notify();
            }
        }
        match inbox.recv_timeout(ADMISSION_RETRY) {
            Ok(Signal::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Ok(Signal::Changed) | Err(RecvTimeoutError::Timeout) => {}
        }
    };
    let mut pass = Some(pass);
    let watch = DeviceWatch::open(Box::new(move || {
        let _ = changed.send(Signal::Changed);
    }));
    let interval = match &watch {
        Ok(_) => REFRESH,
        Err(error) => {
            tracing::warn!(%error, "sem aviso de conexão de dispositivos");
            REFRESH_WITHOUT_WATCH
        }
    };
    loop {
        let result = platform::devices().map(Inventory::new);
        let unsupported = matches!(result, Err(CollectorError::Unsupported(_)));
        if inventories.send(result).is_err() || unsupported {
            return notify();
        }
        notify();
        pass.take();
        match inbox.recv_timeout(interval) {
            Ok(Signal::Changed) => {}
            Err(RecvTimeoutError::Timeout) => continue,
            Ok(Signal::Stop) | Err(RecvTimeoutError::Disconnected) => return,
        }
        thread::sleep(SETTLE);
        if inbox
            .try_iter()
            .any(|signal| matches!(signal, Signal::Stop))
        {
            return;
        }
    }
}
