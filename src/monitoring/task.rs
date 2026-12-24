//! Trabalho avulso em segundo plano, para a interface continuar respondendo.

use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

use super::scheduler::Notify;
use crate::core::{error::CollectorError, hardware::Field};

pub struct Task<T>(Receiver<Field<T>>);

impl<T: Send + 'static> Task<T> {
    pub fn start(
        name: &str,
        notify: Notify,
        run: impl FnOnce() -> Field<T> + Send + 'static,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        let spawned = thread::Builder::new().name(name.into()).spawn(move || {
            // Quem pediu pode ter desistido de esperar.
            let _ = sender.send(run());
            notify();
        });
        // Sem a thread, o canal fecha e `poll` devolve a falha.
        if let Err(error) = spawned {
            tracing::error!(tarefa = name, %error, "não foi possível criar a thread");
        }
        Self(receiver)
    }

    /// O resultado, uma única vez, quando o trabalho termina.
    pub fn poll(&self) -> Option<Field<T>> {
        match self.0.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(CollectorError::Query(
                "a tarefa foi interrompida por uma falha interna".into(),
            ))),
        }
    }
}
