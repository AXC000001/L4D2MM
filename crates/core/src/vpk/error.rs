use std::fmt;
use std::io;
use std::path::PathBuf;

use crate::tr;

/// Errores al leer o extraer un VPK. Los mensajes están pensados para mostrarse al usuario.
#[derive(Debug)]
pub enum VpkError {
    Io { path: PathBuf, source: io::Error },
    BadSignature(PathBuf, u32),
    UnsupportedVersion(PathBuf, u32),
    Truncated(PathBuf, String),
    BadTree(PathBuf, String),
    MissingChunk(PathBuf),
    UnsafePath(String),
    InvalidName(String),
    TooLarge(String),
    Cancelled,
}

impl fmt::Display for VpkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            VpkError::Io { path, source } => {
                let path = path.display();
                tr!("error de lectura/escritura en {path}: {source}", "read/write error in {path}: {source}")
            }
            VpkError::BadSignature(p, sig) => {
                let p = p.display();
                tr!(
                    "{p} no es un VPK válido (firma incorrecta 0x{sig:08X})",
                    "{p} is not a valid VPK (bad signature 0x{sig:08X})"
                )
            }
            VpkError::UnsupportedVersion(p, v) => {
                let p = p.display();
                tr!("{p} usa una versión de VPK no soportada ({v})", "{p} uses an unsupported VPK version ({v})")
            }
            VpkError::Truncated(p, why) => {
                let p = p.display();
                tr!("{p} está incompleto o corrupto: {why}", "{p} is incomplete or corrupt: {why}")
            }
            VpkError::BadTree(p, why) => {
                let p = p.display();
                tr!("índice corrupto en {p}: {why}", "corrupt index in {p}: {why}")
            }
            VpkError::MissingChunk(p) => {
                let p = p.display();
                tr!("falta el chunk {p} (el addon está incompleto)", "chunk {p} is missing (the addon is incomplete)")
            }
            VpkError::UnsafePath(p) => {
                tr!("ruta peligrosa o inválida dentro del VPK: {p:?}", "unsafe or invalid path inside the VPK: {p:?}")
            }
            VpkError::InvalidName(n) => tr!(
                "nombre de VPK inválido {n:?} (solo letras, números, '_' y '-')",
                "invalid VPK name {n:?} (only letters, numbers, '_' and '-')"
            ),
            VpkError::TooLarge(what) => tr!("demasiado grande para un VPK: {what}", "too large for a VPK: {what}"),
            VpkError::Cancelled => tr!("cancelado por el usuario", "cancelled by the user"),
        };
        f.write_str(&msg)
    }
}

impl std::error::Error for VpkError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            VpkError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl VpkError {
    pub(crate) fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io { path: path.into(), source }
    }
}
