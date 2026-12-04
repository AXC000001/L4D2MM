//! Formato VPK de Valve (v1 y v2). Ver PLAN.md sección 3.1.

mod error;
mod extract;
mod read;
mod write;

pub use error::VpkError;
pub use extract::{ExtractReport, extract_all, safe_relative_path};
pub use read::{VpkArchive, VpkReader};
pub use write::{DEFAULT_CHUNK_SIZE, VpkBuilder, WriteReport, normalize_path, remove_set};

/// Firma al inicio de todo archivo VPK.
pub const VPK_SIGNATURE: u32 = 0x55AA_1234;

/// `ArchiveIndex` que indica que los datos están dentro del propio archivo `_dir.vpk`.
pub const EMBEDDED_ARCHIVE: u16 = 0x7FFF;

/// Un archivo dentro de un VPK, tal como lo describe el índice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VpkEntry {
    /// Ruta completa con `/`, tal como viene en el VPK (no se normaliza a minúsculas).
    pub path: String,
    /// CRC32 del archivo completo (preload + datos).
    pub crc32: u32,
    /// Chunk donde están los datos (`EMBEDDED_ARCHIVE` = dentro del `_dir.vpk`).
    pub archive_index: u16,
    /// Offset de los datos dentro del chunk (o tras el árbol si es embebido).
    pub offset: u32,
    /// Bytes de datos fuera del preload.
    pub length: u32,
    /// Primeros bytes del archivo guardados dentro del árbol (casi siempre vacío).
    pub preload: Vec<u8>,
}

impl VpkEntry {
    /// Tamaño real del archivo extraído.
    pub fn size(&self) -> u64 {
        self.preload.len() as u64 + u64::from(self.length)
    }

    pub fn is_embedded(&self) -> bool {
        self.archive_index == EMBEDDED_ARCHIVE
    }
}
