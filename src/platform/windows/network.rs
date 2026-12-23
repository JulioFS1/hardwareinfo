//! Adaptadores de rede e totais de tráfego de cada um.

use std::net::{Ipv4Addr, Ipv6Addr};

use windows::{
    Win32::{
        Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_NO_DATA, WIN32_ERROR},
        NetworkManagement::{
            IpHelper::{
                GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_MULTICAST,
                GetAdaptersAddresses, GetIfEntry2, IP_ADAPTER_ADDRESSES_LH, MIB_IF_ROW2,
            },
            Ndis::IfOperStatusUp,
        },
        Networking::WinSock::{
            AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6, SOCKET_ADDRESS,
        },
    },
    core::PWSTR,
};

use super::collector_error;
use crate::core::{hardware::Field, telemetry::NetworkAdapter};

const ETHERNET: u32 = 6;
const PPP: u32 = 23;
const LOOPBACK: u32 = 24;
const WIFI: u32 = 71;
const TUNNEL: u32 = 131;
const MOBILE: [u32; 2] = [243, 244];

pub fn network() -> Field<Vec<NetworkAdapter>> {
    let mut size = 16 * 1024;
    let mut buffer: Vec<IP_ADAPTER_ADDRESSES_LH> = Vec::new();
    // A lista pode crescer entre as chamadas, daí as tentativas.
    for _ in 0..4 {
        let length = (size as usize).div_ceil(size_of::<IP_ADAPTER_ADDRESSES_LH>());
        buffer = vec![IP_ADAPTER_ADDRESSES_LH::default(); length];
        // SAFETY: o buffer é alinhado e tem ao menos `size` bytes.
        let code = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC.0.into(),
                GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST,
                None,
                Some(buffer.as_mut_ptr()),
                &mut size,
            )
        };
        match WIN32_ERROR(code) {
            ERROR_BUFFER_OVERFLOW => continue,
            ERROR_NO_DATA => return Ok(Vec::new()),
            code => {
                code.ok().map_err(|e| collector_error(&e))?;
                break;
            }
        }
    }
    let mut found = Vec::new();
    let mut next = buffer.as_ptr();
    // SAFETY: a lista encadeada aponta para dentro do buffer, que vive até o
    // fim da função; uma lista vazia vem zerada, e não nula.
    while let Some(adapter) = unsafe { next.as_ref() } {
        if ![0, LOOPBACK, TUNNEL].contains(&adapter.IfType) {
            // SAFETY: mesmos ponteiros, ainda válidos.
            found.push(unsafe { describe(adapter) });
        }
        next = adapter.Next;
    }
    Ok(found)
}

/// SAFETY: `adapter` deve vir de `GetAdaptersAddresses`, com o buffer vivo.
unsafe fn describe(adapter: &IP_ADAPTER_ADDRESSES_LH) -> NetworkAdapter {
    let speed = |bits: u64| (bits > 0 && bits != u64::MAX).then_some(bits);
    let connected = adapter.OperStatus == IfOperStatusUp;
    let mut result = NetworkAdapter {
        kind: match adapter.IfType {
            ETHERNET => "Ethernet",
            WIFI => "Wi-Fi",
            PPP => "VPN ou discada",
            other if MOBILE.contains(&other) => "Rede móvel",
            _ => "Outro",
        },
        connected,
        // Sem conexão, o driver repete a última velocidade negociada.
        receive_speed: speed(adapter.ReceiveLinkSpeed).filter(|_| connected),
        transmit_speed: speed(adapter.TransmitLinkSpeed).filter(|_| connected),
        ..NetworkAdapter::default()
    };
    let mac = adapter
        .PhysicalAddress
        .get(..adapter.PhysicalAddressLength as usize);
    result.mac = mac.filter(|mac| !mac.is_empty()).map(|mac| {
        let parts: Vec<String> = mac.iter().map(|b| format!("{b:02X}")).collect();
        parts.join("-")
    });
    // SAFETY: textos e listas encadeadas do mesmo buffer.
    unsafe {
        result.index = adapter.Anonymous1.Anonymous.IfIndex;
        result.name = text(adapter.FriendlyName);
        result.description = text(adapter.Description);
        let mut unicast = adapter.FirstUnicastAddress;
        while let Some(item) = unicast.as_ref() {
            match address(&item.Address) {
                Some(Address::V4(ip)) => result.ipv4.push(ip.to_string()),
                Some(Address::V6(ip)) => result.ipv6.push(ip.to_string()),
                None => {}
            }
            unicast = item.Next;
        }
        let mut gateway = adapter.FirstGatewayAddress;
        while let Some(item) = gateway.as_ref() {
            result
                .gateways
                .extend(address(&item.Address).map(|a| a.to_string()));
            gateway = item.Next;
        }
        let mut dns = adapter.FirstDnsServerAddress;
        while let Some(item) = dns.as_ref() {
            result
                .dns
                .extend(address(&item.Address).map(|a| a.to_string()));
            dns = item.Next;
        }
    }
    let mut row = MIB_IF_ROW2 {
        InterfaceLuid: adapter.Luid,
        ..MIB_IF_ROW2::default()
    };
    // SAFETY: estrutura válida, com a interface identificada pelo LUID.
    if unsafe { GetIfEntry2(&mut row) }.is_ok() {
        result.received = row.InOctets;
        result.sent = row.OutOctets;
    }
    result
}

/// SAFETY: `text` deve ser nulo ou um texto terminado em zero.
unsafe fn text(text: PWSTR) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: garantido por quem chama.
    unsafe { text.to_string() }.unwrap_or_default()
}

enum Address {
    V4(Ipv4Addr),
    V6(Ipv6Addr),
}

impl std::fmt::Display for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::V4(ip) => ip.fmt(f),
            Self::V6(ip) => ip.fmt(f),
        }
    }
}

/// SAFETY: o ponteiro deve ser nulo ou um endereço do tipo que ele declara.
unsafe fn address(socket: &SOCKET_ADDRESS) -> Option<Address> {
    // SAFETY: garantido por quem chama; a família diz qual estrutura é.
    unsafe {
        match socket.lpSockaddr.as_ref()?.sa_family {
            AF_INET => {
                let v4 = socket.lpSockaddr.cast::<SOCKADDR_IN>().read_unaligned();
                let bits = u32::from_be(v4.sin_addr.S_un.S_addr);
                Some(Address::V4(Ipv4Addr::from_bits(bits)))
            }
            AF_INET6 => {
                let v6 = socket.lpSockaddr.cast::<SOCKADDR_IN6>().read_unaligned();
                Some(Address::V6(Ipv6Addr::from(v6.sin6_addr.u.Byte)))
            }
            _ => None,
        }
    }
}
