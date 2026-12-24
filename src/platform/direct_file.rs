//! Arquivo lido e gravado sem passar pelo cache do sistema, para medir o disco
//! e não a memória. Os blocos precisam ser múltiplos de 4 KiB e alinhados.

use std::{
    fs::{File, OpenOptions},
    io,
    path::Path,
};

pub struct DirectFile(File);

#[cfg(windows)]
mod flags {
    use std::{fs::OpenOptions, os::windows::fs::OpenOptionsExt};

    const NO_BUFFERING: u32 = 0x2000_0000;
    const DELETE_ON_CLOSE: u32 = 0x0400_0000;

    pub fn direct(options: &mut OpenOptions) {
        options.custom_flags(NO_BUFFERING);
    }

    /// O arquivo some ao fechar, mesmo se o programa for encerrado à força.
    pub fn temporary(options: &mut OpenOptions) {
        options.custom_flags(NO_BUFFERING | DELETE_ON_CLOSE);
    }
}

#[cfg(not(windows))]
mod flags {
    use std::fs::OpenOptions;

    // Aqui o cache do sistema participa. Falta fazer na versão para Linux.
    pub fn direct(_: &mut OpenOptions) {}
    pub fn temporary(_: &mut OpenOptions) {}
}

impl DirectFile {
    /// Cria um arquivo temporário. Recusa um que já exista.
    pub fn create(path: &Path) -> io::Result<Self> {
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        flags::temporary(&mut options);
        options.open(path).map(Self)
    }

    /// Abre de novo o arquivo criado por [`Self::create`].
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut options = OpenOptions::new();
        options.read(true).write(true);
        flags::direct(&mut options);
        options.open(path).map(Self)
    }

    pub fn write(&self, bytes: &[u8], offset: u64) -> io::Result<()> {
        #[cfg(windows)]
        let written = std::os::windows::fs::FileExt::seek_write(&self.0, bytes, offset)?;
        #[cfg(unix)]
        let written = std::os::unix::fs::FileExt::write_at(&self.0, bytes, offset)?;
        complete(written, bytes.len())
    }

    pub fn read(&self, bytes: &mut [u8], offset: u64) -> io::Result<()> {
        #[cfg(windows)]
        let read = std::os::windows::fs::FileExt::seek_read(&self.0, bytes, offset)?;
        #[cfg(unix)]
        let read = std::os::unix::fs::FileExt::read_at(&self.0, bytes, offset)?;
        complete(read, bytes.len())
    }

    /// Espera o disco confirmar o que recebeu.
    pub fn flush(&self) -> io::Result<()> {
        self.0.sync_all()
    }
}

fn complete(done: usize, wanted: usize) -> io::Result<()> {
    if done == wanted {
        return Ok(());
    }
    Err(io::Error::other("o disco atendeu só parte do pedido"))
}
