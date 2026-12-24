//! Hardware Monitor: identificação, telemetria e diagnóstico de hardware.
//!
//! As dependências apontam sempre para `core`:
//!
//! ```text
//! ui -> app -> monitoring -> collectors -> platform -> core
//! ```
//!
//! A interface só lê o estado mantido em `app`; ela nunca consulta o hardware.

pub mod app;
mod assets;
pub mod collectors;
pub mod core;
pub mod monitoring;
pub mod platform;
pub mod ui;
