//! Mudanças em dispositivos, sempre conferidas de novo antes de aplicar.

use crate::{
    core::{
        devices::{Inventory, Operation},
        error::CollectorError,
        hardware::Field,
    },
    platform::{self, Applied},
};

/// Opção que pede uma única operação, sem abrir a janela. É como este programa
/// se executa com direitos de administrador.
pub const FLAG: &str = "--dispositivo";

const NAMES: [(Operation, &str); 4] = [
    (Operation::DisableUntilRestart, "desativar-ate-reiniciar"),
    (Operation::Disable, "desativar"),
    (Operation::Enable, "reativar"),
    (Operation::Eject, "ejetar"),
];

// Códigos de saída do processo com direitos de administrador.
const DONE: u8 = 0;
const NEEDS_RESTART: u8 = 10;
const BLOCKED: u8 = 11;
const FAILED: u8 = 12;

/// Aplica a operação. Só ativar e desativar pedem administrador.
pub fn apply(id: &str, operation: Operation) -> Field<Applied> {
    if operation == Operation::Eject || platform::is_elevated() {
        return apply_here(id, operation);
    }
    let name = NAMES.iter().find(|(other, _)| *other == operation);
    let name = name.map_or("", |(_, name)| *name);
    match u8::try_from(platform::run_elevated(&[FLAG, name, id])?) {
        Ok(DONE) => Ok(Applied::Done),
        Ok(NEEDS_RESTART) => Ok(Applied::NeedsRestart),
        Ok(BLOCKED) => Err(CollectorError::Unsupported(
            "a situação do dispositivo mudou, e a operação deixou de ser permitida".into(),
        )),
        _ => Err(CollectorError::Query(
            "o Windows recusou a operação; o motivo está no log do aplicativo".into(),
        )),
    }
}

/// Aplica neste processo. A lista é lida de novo porque o pedido pode ter
/// esperado a autorização do usuário por muito tempo.
fn apply_here(id: &str, operation: Operation) -> Field<Applied> {
    let inventory = Inventory::new(platform::devices()?);
    let missing = || CollectorError::Temporary("o dispositivo não está mais na lista".into());
    let device = inventory.get(id).ok_or_else(missing)?;
    inventory
        .check(device, operation)
        .map_err(CollectorError::Unsupported)?;
    match operation {
        Operation::DisableUntilRestart => platform::disable_device(id, false),
        Operation::Disable => platform::disable_device(id, true),
        Operation::Enable => platform::enable_device(id),
        Operation::Eject => platform::eject_device(id),
    }
}

/// Atende à opção [`FLAG`]. Devolve o código de saída.
pub fn run_command(name: &str, id: &str) -> u8 {
    let operation = NAMES.iter().find(|(_, other)| *other == name);
    let Some((operation, _)) = operation else {
        tracing::error!(name, "operação desconhecida");
        return FAILED;
    };
    match apply_here(id, *operation) {
        Ok(Applied::Done) => DONE,
        Ok(Applied::NeedsRestart) => NEEDS_RESTART,
        Err(error) => {
            tracing::error!(name, %error, "operação em dispositivo não concluída");
            match error {
                CollectorError::Unsupported(_) => BLOCKED,
                _ => FAILED,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_commands_change_nothing() {
        assert_eq!(run_command("apagar", "PCI\\X"), FAILED);
    }
}
