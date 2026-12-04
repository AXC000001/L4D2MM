use std::io;
use std::path::PathBuf;

/// Errores al leer o extraer un VPK. Los mensajes están pensados para mostrarse al usuario.
#[derive(Debug, thiserror::Error)]
pub enum VpkError {
    #[error("error de lectura/escritura en {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error("{0} no es un VPK válido (firma incorrecta 0x{1:08X})")]
    BadSignature(PathBuf, u32),

    #[error("{0} usa una versión de VPK no soportada ({1})")]
    UnsupportedVersion(PathBuf, u32),

    #[error("{0} está incompleto o corrupto: {1}")]
    Truncated(PathBuf, String),

    #[error("índice corrupto en {0}: {1}")]
    BadTree(PathBuf, String),

    #[error("falta el chunk {0} (el addon está incompleto)")]
    MissingChunk(PathBuf),

    #[error("ruta peligrosa o inválida dentro del VPK: {0:?}")]
    UnsafePath(String),

    #[error("nombre de VPK inválido {0:?} (solo letras, números, '_' y '-')")]
    InvalidName(String),

    #[error("demasiado grande para un VPK: {0}")]
    TooLarge(String),

    #[error("cancelado por el usuario")]
    Cancelled,
}

impl VpkError {
    pub(crate) fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}
