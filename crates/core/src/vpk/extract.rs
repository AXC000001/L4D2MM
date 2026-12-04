use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Component, Path, PathBuf};

use super::{VpkArchive, VpkError};

/// Resultado de extraer un VPK.
#[derive(Debug, Default, Clone)]
pub struct ExtractReport {
    pub files: usize,
    pub bytes: u64,
    /// Archivos cuyo CRC32 no coincide con el índice (se extraen igual, pero se avisa).
    pub crc_mismatches: Vec<String>,
}

/// Convierte una ruta interna del VPK en una ruta relativa segura
/// (sin `..`, sin raíz, sin letras de unidad).
pub fn safe_relative_path(vpk_path: &str) -> Result<PathBuf, VpkError> {
    let normalized = vpk_path.replace('\\', "/");
    let mut out = PathBuf::new();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        let comp = Path::new(part).components().next();
        match comp {
            Some(Component::Normal(_)) if !part.contains(':') => out.push(part),
            _ => return Err(VpkError::UnsafePath(vpk_path.to_string())),
        }
    }
    if out.as_os_str().is_empty() {
        return Err(VpkError::UnsafePath(vpk_path.to_string()));
    }
    Ok(out)
}

/// Extrae todos los archivos de `archive` dentro de `dest`.
/// `on_progress(hechos, total, ruta)` se llama antes de cada archivo.
pub fn extract_all(
    archive: &VpkArchive,
    dest: &Path,
    mut on_progress: impl FnMut(usize, usize, &str),
) -> Result<ExtractReport, VpkError> {
    let total = archive.entries().len();
    let mut reader = archive.reader();
    let mut report = ExtractReport::default();

    for (i, entry) in archive.entries().iter().enumerate() {
        on_progress(i, total, &entry.path);
        let target = dest.join(safe_relative_path(&entry.path)?);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| VpkError::io(parent, e))?;
        }
        let file = File::create(&target).map_err(|e| VpkError::io(&target, e))?;
        let mut out = BufWriter::new(file);
        let crc = reader.copy_to(entry, &mut out)?;
        out.flush().map_err(|e| VpkError::io(&target, e))?;

        if crc != entry.crc32 {
            report.crc_mismatches.push(entry.path.clone());
        }
        report.files += 1;
        report.bytes += entry.size();
    }
    on_progress(total, total, "");
    Ok(report)
}
