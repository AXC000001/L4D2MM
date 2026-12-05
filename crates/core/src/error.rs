use std::fmt;
use std::io;
use std::path::PathBuf;

use crate::tr;
use crate::vpk::VpkError;

/// Error general de l4d2mm. Los mensajes están pensados para el usuario (en su idioma, ver `i18n`).
#[derive(Debug)]
pub enum Error {
    Vpk(VpkError),
    Io { path: PathBuf, source: io::Error },
    GameNotFound(String),
    GameRunning,
    GameInfo(String),
    Profile { path: PathBuf, source: serde_json::Error },
    Other(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Error::Vpk(e) => return e.fmt(f),
            Error::Io { path, source } => {
                let path = path.display();
                tr!("error de lectura/escritura en {path}: {source}", "read/write error in {path}: {source}")
            }
            Error::GameNotFound(why) => tr!("no se encontró Left 4 Dead 2: {why}", "Left 4 Dead 2 not found: {why}"),
            Error::GameRunning => tr!(
                "Left 4 Dead 2 está abierto; ciérralo antes de aplicar o restaurar",
                "Left 4 Dead 2 is running; close it before applying or restoring"
            ),
            Error::GameInfo(why) => format!("gameinfo.txt: {why}"),
            Error::Profile { path, source } => {
                let path = path.display();
                tr!("perfil inválido en {path}: {source}", "invalid profile in {path}: {source}")
            }
            Error::Other(msg) => msg.clone(),
        };
        f.write_str(&msg)
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Vpk(e) => e.source(),
            Error::Io { source, .. } => Some(source),
            Error::Profile { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<VpkError> for Error {
    fn from(e: VpkError) -> Self {
        Error::Vpk(e)
    }
}

impl Error {
    pub(crate) fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io { path: path.into(), source }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
