//! Consulta HTTP a um programa deste computador. Só acessa 127.0.0.1.

use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::{Duration, Instant},
};

use crate::core::error::CollectorError;

/// O Windows insiste por 2 s antes de dizer que a porta está fechada.
const CONNECT: Duration = Duration::from_millis(400);
const TOTAL: Duration = Duration::from_secs(2);
const MAX_BYTES: usize = 4 << 20;

/// Corpo da resposta de `GET /path`.
pub fn get(port: u16, path: &str) -> Result<Vec<u8>, CollectorError> {
    let failed = |error: std::io::Error| CollectorError::Temporary(error.to_string());
    let deadline = Instant::now() + TOTAL;
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&address, CONNECT).map_err(failed)?;
    stream.set_write_timeout(Some(TOTAL)).map_err(failed)?;
    let request = format!("GET /{path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\n\r\n");
    stream.write_all(request.as_bytes()).map_err(failed)?;

    let mut response = Vec::new();
    let mut buffer = [0; 16 << 10];
    while !is_complete(&response) {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(CollectorError::Temporary("a resposta demorou".into()));
        }
        stream.set_read_timeout(Some(left)).map_err(failed)?;
        let read = stream.read(&mut buffer).map_err(failed)?;
        if read == 0 {
            break;
        }
        response.extend_from_slice(&buffer[..read]);
        if response.len() > MAX_BYTES {
            return Err(CollectorError::Query("resposta grande demais".into()));
        }
    }
    body(&response)
}

struct Head<'a> {
    status: u16,
    length: Option<usize>,
    body: &'a [u8],
}

fn split(response: &[u8]) -> Option<Head<'_>> {
    let end = response.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&response[..end]);
    let mut lines = head.lines();
    let status = lines.next()?.split(' ').nth(1)?.parse().ok()?;
    let length = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"));
    Some(Head {
        status,
        length: length.and_then(|(_, value)| value.trim().parse().ok()),
        body: &response[end + 4..],
    })
}

fn is_complete(response: &[u8]) -> bool {
    let head = split(response);
    head.is_some_and(|head| head.length.is_some_and(|length| head.body.len() >= length))
}

fn body(response: &[u8]) -> Result<Vec<u8>, CollectorError> {
    let query = |text: &str| Err(CollectorError::Query(text.into()));
    let Some(head) = split(response) else {
        return query("a resposta não é HTTP");
    };
    match head.status {
        200 if head.length.is_some_and(|length| head.body.len() < length) => {
            query("a resposta veio incompleta")
        }
        200 => Ok(head.body.to_vec()),
        401 => Err(CollectorError::PermissionDenied(
            "o programa pede usuário e senha".into(),
        )),
        status => query(&format!("o programa respondeu com o código {status}")),
    }
}

#[cfg(test)]
mod tests {
    use std::{net::TcpListener, thread};

    use super::*;

    /// Atende uma única consulta com a resposta dada.
    fn serve(response: &'static str) -> std::io::Result<u16> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        thread::spawn(move || -> std::io::Result<()> {
            let (mut stream, _) = listener.accept()?;
            let mut request = [0; 512];
            let _ = stream.read(&mut request)?;
            stream.write_all(response.as_bytes())
        });
        Ok(port)
    }

    #[test]
    fn reads_the_body_and_explains_failures() -> std::io::Result<()> {
        let port = serve("HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n{}")?;
        assert_eq!(get(port, "data.json"), Ok(b"{}".to_vec()));
        let port = serve("HTTP/1.1 401 Unauthorized\r\n\r\n")?;
        let denied = get(port, "data.json");
        assert!(matches!(denied, Err(CollectorError::PermissionDenied(_))));
        let port = serve("HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n{}")?;
        assert!(matches!(get(port, "x"), Err(CollectorError::Query(_))));
        Ok(())
    }

    #[test]
    fn a_closed_port_fails_quickly() -> std::io::Result<()> {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
            .local_addr()?
            .port();
        let start = Instant::now();
        assert!(matches!(get(port, "x"), Err(CollectorError::Temporary(_))));
        assert!(start.elapsed() < TOTAL);
        Ok(())
    }
}
