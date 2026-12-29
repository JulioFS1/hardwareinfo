//! Memória da última abertura, para trocar o modo gráfico quando ela falha.
//!
//! Um driver de vídeo pode travar sem devolver um erro. Por isso a tentativa é
//! gravada antes de começar e só é apagada quando a janela funciona.

use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

use crate::core::trial;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Graphics {
    OpenGl,
    DirectX,
}

const TRYING_OPENGL: &str = "tentando opengl";
const TRYING_DIRECTX: &str = "tentando directx";
const DIRECTX_WORKS: &str = "directx";

/// Uma tentativa de abrir a janela.
pub struct Opening {
    path: Option<PathBuf>,
    pub graphics: Graphics,
}

impl Opening {
    /// Escolhe o modo pelo resultado da vez anterior e registra a tentativa.
    pub fn begin(folder: Option<&Path>) -> Self {
        let path = folder.map(|folder| folder.join("abertura.txt"));
        let last = path.as_ref().and_then(|path| fs::read_to_string(path).ok());
        let innocent = trial::explains_last_failure();
        let graphics = match last.as_deref().map(str::trim) {
            Some(TRYING_DIRECTX) if innocent && cfg!(windows) => Graphics::DirectX,
            Some(TRYING_OPENGL) if innocent => Graphics::OpenGl,
            Some(TRYING_OPENGL | DIRECTX_WORKS) if cfg!(windows) => Graphics::DirectX,
            _ => Graphics::OpenGl,
        };
        tracing::info!(anterior = last, ?graphics, "modo gráfico");
        let opening = Self { path, graphics };
        opening.note(match graphics {
            Graphics::OpenGl => TRYING_OPENGL,
            Graphics::DirectX => TRYING_DIRECTX,
        });
        opening
    }

    /// A janela funcionou: o próximo início repete este modo.
    pub fn succeeded(&self) {
        match (self.graphics, &self.path) {
            (Graphics::DirectX, _) => self.note(DIRECTX_WORKS),
            (Graphics::OpenGl, Some(path)) => {
                if let Err(error) = fs::remove_file(path) {
                    tracing::debug!(%error, "registro da abertura não apagado");
                }
            }
            (Graphics::OpenGl, None) => {}
        }
    }

    fn note(&self, text: &str) {
        let Some(path) = &self.path else { return };
        // Sem esperar o disco, a anotação se perderia se o Windows travasse.
        let write = || -> io::Result<()> {
            let mut file = File::create(path)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()
        };
        if let Err(error) = write() {
            tracing::warn!(%error, "registro da abertura não gravado");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_opening_changes_the_graphics() {
        let folder = std::env::temp_dir().join(format!("hm-abertura-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let begin = || Opening::begin(Some(&folder));
        let other = if cfg!(windows) {
            Graphics::DirectX
        } else {
            Graphics::OpenGl
        };

        begin().succeeded();
        assert_eq!(begin().graphics, Graphics::OpenGl);
        // A anterior não terminou.
        let second = begin();
        assert_eq!(second.graphics, other);
        second.succeeded();
        // O que funcionou continua, e o que falhou volta ao primeiro.
        assert_eq!(begin().graphics, other);
        assert_eq!(begin().graphics, Graphics::OpenGl);
        fs::remove_dir_all(&folder).unwrap();
    }
}
