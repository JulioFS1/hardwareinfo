//! Auxiliar que lê os sensores do processador como administrador.
//!
//! A janela continua sem direitos de administrador: o programa executa a si
//! mesmo com [`FLAG`], e os dois conversam por uma conexão em 127.0.0.1. O
//! auxiliar não aceita comandos, só responde cada byte recebido com uma
//! leitura, e termina quando a conexão fecha.

use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::{
    core::{cpu_sensor::CpuSample, error::CollectorError, hardware::Field},
    platform::{self, CoreSensors},
};

pub const FLAG: &str = "--sensores-cpu";

/// Espera pela conexão depois que a pessoa autoriza.
const CONNECT: Duration = Duration::from_secs(15);
const ANSWER: Duration = Duration::from_secs(3);
const MAX_LINE: u64 = 64 << 10;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Reply {
    Sample(CpuSample),
    Denied(String),
    Unavailable(String),
    Unsupported(String),
    Failed(String),
}

impl From<Field<CpuSample>> for Reply {
    fn from(result: Field<CpuSample>) -> Self {
        match result {
            Ok(sample) => Self::Sample(sample),
            Err(CollectorError::PermissionDenied(text)) => Self::Denied(text),
            Err(CollectorError::DriverUnavailable(text)) => Self::Unavailable(text),
            Err(CollectorError::Unsupported(text)) => Self::Unsupported(text),
            Err(error) => Self::Failed(error.to_string()),
        }
    }
}

impl From<Reply> for Field<CpuSample> {
    fn from(reply: Reply) -> Self {
        Err(match reply {
            Reply::Sample(sample) => return Ok(sample),
            Reply::Denied(text) => CollectorError::PermissionDenied(text),
            Reply::Unavailable(text) => CollectorError::DriverUnavailable(text),
            Reply::Unsupported(text) => CollectorError::Unsupported(text),
            Reply::Failed(text) => CollectorError::Query(text),
        })
    }
}

/// Conexão com o auxiliar, do lado da janela. Descartá-la o encerra.
pub struct CpuHelper {
    stream: BufReader<TcpStream>,
}

impl CpuHelper {
    /// Pede a autorização ao Windows. Espera a resposta da pessoa.
    pub fn start() -> Field<Self> {
        Self::start_with(|port, token| platform::start_elevated(&[FLAG, port, token]))
    }

    fn start_with(launch: impl FnOnce(&str, &str) -> Field<()>) -> Field<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(failed)?;
        listener.set_nonblocking(true).map_err(failed)?;
        let port = listener.local_addr().map_err(failed)?.port();
        let token = token();
        launch(&port.to_string(), &token)?;
        let deadline = Instant::now() + CONNECT;
        while Instant::now() < deadline {
            match listener.accept() {
                // Outro programa pode achar a porta, mas não conhece a senha.
                Ok((stream, _)) => {
                    if let Some(helper) = Self::greet(stream, &token) {
                        return Ok(helper);
                    }
                }
                Err(_) => thread::sleep(Duration::from_millis(30)),
            }
        }
        let detail = "o auxiliar de leitura não respondeu";
        Err(CollectorError::Temporary(detail.into()))
    }

    fn greet(stream: TcpStream, token: &str) -> Option<Self> {
        stream.set_nonblocking(false).ok()?;
        stream.set_read_timeout(Some(ANSWER)).ok()?;
        stream.set_write_timeout(Some(ANSWER)).ok()?;
        let mut helper = Self {
            stream: BufReader::new(stream),
        };
        (helper.line().ok()?.trim_end() == token).then_some(helper)
    }

    fn line(&mut self) -> io::Result<String> {
        let mut line = String::new();
        let read = (&mut self.stream).take(MAX_LINE).read_line(&mut line)?;
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(line)
    }

    /// Uma leitura. O erro de fora indica que o auxiliar parou.
    pub fn read(&mut self) -> io::Result<Field<CpuSample>> {
        self.stream.get_mut().write_all(b"\n")?;
        let reply: Reply = serde_json::from_str(&self.line()?)?;
        Ok(reply.into())
    }
}

fn failed(error: io::Error) -> CollectorError {
    CollectorError::Temporary(error.to_string())
}

/// 128 bits das chaves aleatórias que o sistema dá a cada `RandomState`.
fn token() -> String {
    let word = || RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", word(), word())
}

/// Atende à opção [`FLAG`], no processo com direitos de administrador.
pub fn run_command(port: &str, token: &str) -> io::Result<()> {
    let port: u16 = port.parse().map_err(io::Error::other)?;
    let sensors = CoreSensors::open();
    if let Err(error) = &sensors {
        tracing::warn!(%error, "sensores do processador indisponíveis");
    }
    serve(port, token, || match &sensors {
        Ok(sensors) => sensors.read(),
        Err(error) => Err(error.clone()),
    })
}

fn serve(port: u16, token: &str, mut read: impl FnMut() -> Field<CpuSample>) -> io::Result<()> {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    writeln!(stream, "{token}")?;
    let mut request = [0];
    // Zero bytes: a janela fechou a conexão.
    while stream.read(&mut request)? == 1 {
        let reply = serde_json::to_string(&Reply::from(read()))?;
        stream.write_all(format!("{reply}\n").as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn answers_each_request_and_ends_with_the_connection() {
        let (done, ended) = mpsc::channel();
        let launch = |port: &str, token: &str| {
            let (port, token) = (port.parse().unwrap_or_default(), token.to_owned());
            thread::spawn(move || {
                let mut count = 0;
                let result = serve(port, &token, || {
                    count += 1;
                    if count > 1 {
                        return Err(CollectorError::Unsupported("teste".into()));
                    }
                    Ok(CpuSample {
                        package: Some(55.0),
                        ..Default::default()
                    })
                });
                let _ = done.send(result.is_ok());
            });
            Ok(())
        };
        let mut helper = CpuHelper::start_with(launch).ok();
        let mut read = || helper.as_mut().and_then(|helper| helper.read().ok());
        let package = read().and_then(|r| r.ok()).and_then(|s| s.package);
        assert_eq!(package, Some(55.0));
        assert!(matches!(read(), Some(Err(CollectorError::Unsupported(_)))));
        drop(helper);
        assert_eq!(ended.recv_timeout(ANSWER), Ok(true));
    }

    #[test]
    fn a_stranger_is_refused() -> io::Result<()> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let mut stranger = TcpStream::connect(listener.local_addr()?)?;
        stranger.write_all(b"outra senha\n")?;
        let (stream, _) = listener.accept()?;
        assert!(CpuHelper::greet(stream, &token()).is_none());
        Ok(())
    }

    #[test]
    fn a_refusal_is_reported_at_once() {
        let refused = || CollectorError::PermissionDenied("teste".into());
        let result = CpuHelper::start_with(|_, _| Err(refused()));
        assert_eq!(result.err(), Some(refused()));
    }
}
