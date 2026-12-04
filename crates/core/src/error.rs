use std::io;
use std::path::PathBuf;

use crate::vpk::VpkError;

/// Error general de l4d2mm. Los mensajes están pensados para el usuario.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Vpk(#[from] VpkError),

    #[error("error de lectura/escritura en {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error("no se encontró Left 4 Dead 2: {0}")]
    GameNotFound(String),

    #[error("Left 4 Dead 2 está abierto; ciérralo antes de aplicar o restaurar")]
    GameRunning,

    #[error("gameinfo.txt: {0}")]
    GameInfo(String),

    #[error("perfil inválido en {path}: {source}")]
    Profile {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },

    #[error("{0}")]
    Other(String),
}

impl Error {
    pub(crate) fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
