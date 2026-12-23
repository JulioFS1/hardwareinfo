//! Adaptadores de rede desta máquina.

use eframe::egui::Ui;

use super::widgets::{GAP, empty, panel, properties, trend_panel};
use crate::{
    app::{state::AppState, watch::device_name},
    core::metrics::{Metric, metric},
};

const STATE: &[(&str, Metric)] = &[
    ("Adaptador", metric::NET_DESCRIPTION),
    ("Tipo", metric::NET_KIND),
    ("Estado", metric::NET_STATE),
    ("Link de recepção", metric::NET_DOWN_SPEED),
    ("Link de envio", metric::NET_UP_SPEED),
    ("Ocupação do link", metric::NET_USAGE),
    ("Recebidos", metric::NET_RECEIVED),
    ("Enviados", metric::NET_SENT),
];

const ADDRESSES: &[(&str, Metric)] = &[
    ("Endereço MAC", metric::NET_MAC),
    ("IPv4", metric::NET_IPV4),
    ("IPv6", metric::NET_IPV6),
    ("Gateway", metric::NET_GATEWAY),
    ("DNS", metric::NET_DNS),
];

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    let mut adapters = state.store.devices("net");
    if adapters.is_empty() {
        return empty(ui, state, "network", "Nenhum adaptador de rede encontrado.");
    }
    // Os conectados primeiro; a ordem entre iguais não muda.
    let connected = |device: &_| {
        let speed = state.store.latest(device, metric::NET_DOWN_SPEED);
        speed.is_some_and(|speed| speed.number().is_some())
    };
    adapters.sort_by_key(|device| !connected(device));
    for adapter in adapters {
        let name = device_name(&state.store, &adapter);
        if connected(&adapter) {
            ui.spacing_mut().item_spacing.x = GAP;
            ui.columns_const(|[left, right]| {
                let title = format!("{name}: download");
                trend_panel(left, state, &title, &adapter, metric::NET_DOWN, 110.0);
                let title = format!("{name}: upload");
                trend_panel(right, state, &title, &adapter, metric::NET_UP, 110.0);
            });
        }
        panel(ui, &name, |ui| {
            ui.spacing_mut().item_spacing.x = 28.0;
            ui.columns_const(|[left, right]| {
                properties(left, state, &adapter, STATE, false);
                properties(right, state, &adapter, ADDRESSES, false);
            });
        });
    }
}
