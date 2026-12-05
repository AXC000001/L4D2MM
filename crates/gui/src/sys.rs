//! Abrir carpetas y enlaces con el programa del sistema.

use std::path::Path;
use std::process::Command;

/// Quita el prefijo `\?\` que deja `canonicalize` en Windows (el Explorador no lo entiende).
fn plain(path: &Path) -> String {
    let s = path.display().to_string();
    s.strip_prefix(r"\?\").map(str::to_string).unwrap_or(s)
}

/// Abre el explorador de archivos con `path` seleccionado.
pub fn reveal(path: &Path) -> std::io::Result<()> {
    if cfg!(windows) {
        // explorer devuelve código 1 aunque funcione: no se revisa.
        Command::new("explorer").arg(format!("/select,{}", plain(path))).spawn().map(|_| ())
    } else {
        let dir = path.parent().unwrap_or(path);
        Command::new("xdg-open").arg(dir).spawn().map(|_| ())
    }
}

/// Abre una carpeta.
pub fn open_dir(path: &Path) -> std::io::Result<()> {
    let program = if cfg!(windows) { "explorer" } else { "xdg-open" };
    Command::new(program).arg(plain(path)).spawn().map(|_| ())
}

/// Abre un enlace (https:// o steam://) con el programa predeterminado.
pub fn open_url(url: &str) -> std::io::Result<()> {
    if cfg!(windows) {
        Command::new("explorer").arg(url).spawn().map(|_| ())
    } else {
        Command::new("xdg-open").arg(url).spawn().map(|_| ())
    }
}

/// Si el nombre del archivo es un número (ID del Workshop), su página en Steam.
pub fn workshop_id(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    (stem.len() >= 6 && stem.bytes().all(|b| b.is_ascii_digit())).then(|| stem.to_string())
}

pub fn workshop_url(id: &str) -> String {
    format!("steam://url/CommunityFilePage/{id}")
}
