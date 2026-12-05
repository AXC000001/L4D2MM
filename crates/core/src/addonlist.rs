//! `left4dead2/addonlist.txt`: qué addons tiene activados el menú Complementos del juego.
//! Solo se cambia el valor `"1"` → `"0"` de las líneas pedidas; el resto queda byte a byte igual.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::steam::{GameInstall, is_game_running};

const BACKUP_NAME: &str = "addonlist.txt.l4d2mm.bak";

/// Strings entre comillas de una línea (sin comentarios).
fn quoted(line: &str) -> Vec<&str> {
    let code = line.split("//").next().unwrap_or("");
    code.split('"').skip(1).step_by(2).collect()
}

/// `workshop\123.vpk` → `123.vpk` (en minúsculas).
pub fn file_key(entry: &str) -> String {
    entry.replace('\\', "/").rsplit('/').next().unwrap_or(entry).to_ascii_lowercase()
}

/// Devuelve el texto con las entradas cuyo archivo está en `files` (nombres en minúsculas)
/// desactivadas, y las entradas que cambiaron.
pub fn with_disabled(text: &str, files: &[String]) -> (String, Vec<String>) {
    let mut changed = Vec::new();
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let q = quoted(line);
        if q.len() == 2 && q[1].trim() == "1" && files.contains(&file_key(q[0])) {
            // El valor es el último "1" entre comillas de la línea.
            if let Some(pos) = line.rfind("\"1\"") {
                out.push_str(&line[..pos]);
                out.push_str("\"0\"");
                out.push_str(&line[pos + 3..]);
                changed.push(q[0].to_string());
                continue;
            }
        }
        out.push_str(line);
    }
    (out, changed)
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DisableReport {
    /// Entradas desactivadas (tal como aparecen en el archivo).
    pub changed: Vec<String>,
    /// Copia de seguridad creada (solo la primera vez).
    pub backup_created: Option<PathBuf>,
}

pub fn backup_path(addonlist: &Path) -> PathBuf {
    addonlist.with_file_name(BACKUP_NAME)
}

/// Desactiva en el menú Complementos los addons cuyos archivos (`123.vpk`) se indican.
/// El juego debe estar cerrado: al salir reescribe este archivo.
pub fn disable(game: &GameInstall, files: &[String]) -> Result<DisableReport> {
    if is_game_running() {
        return Err(Error::GameRunning);
    }
    let path = game.addonlist_path();
    let bytes = fs::read(&path).map_err(|e| Error::io(&path, e))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| Error::Other(format!("{} no es texto UTF-8; no se toca", path.display())))?;
    let files: Vec<String> = files.iter().map(|f| f.to_ascii_lowercase()).collect();
    let (new_text, changed) = with_disabled(&text, &files);
    let mut report = DisableReport { changed, backup_created: None };
    if report.changed.is_empty() {
        return Ok(report);
    }
    let backup = backup_path(&path);
    if !backup.exists() {
        fs::write(&backup, &text).map_err(|e| Error::io(&backup, e))?;
        report.backup_created = Some(backup);
    }
    let tmp = path.with_file_name("addonlist.txt.l4d2mm.tmp");
    fs::write(&tmp, new_text).map_err(|e| Error::io(&tmp, e))?;
    fs::rename(&tmp, &path).map_err(|e| Error::io(&path, e))?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "\"AddonList\"\n{\n\t\"workshop\\111.vpk\"\t\t\"1\"\n\t\"workshop\\222.vpk\"\t\t\"1\"\n\t\"mi_mod.vpk\"\t\t\"0\"\n\t\"otro.vpk\"\t\t\"1\"\n}\n";

    #[test]
    fn desactiva_solo_los_pedidos() {
        let (out, changed) =
            with_disabled(LIST, &["222.vpk".into(), "mi_mod.vpk".into(), "OTRO.VPK".to_ascii_lowercase()]);
        assert_eq!(changed, ["workshop\\222.vpk", "otro.vpk"]);
        assert_eq!(
            out,
            LIST.replace("\"workshop\\222.vpk\"\t\t\"1\"", "\"workshop\\222.vpk\"\t\t\"0\"")
                .replace("\"otro.vpk\"\t\t\"1\"", "\"otro.vpk\"\t\t\"0\"")
        );
        // Nada que hacer: el texto queda igual.
        let (same, none) = with_disabled(&out, &["222.vpk".into()]);
        assert!(none.is_empty());
        assert_eq!(same, out);
    }

    #[test]
    fn respeta_crlf_y_nombres_con_1() {
        let list = "\"AddonList\"\r\n{\r\n\t\"workshop\\1.vpk\"\t\t\"1\"\r\n}\r\n";
        let (out, changed) = with_disabled(list, &["1.vpk".into()]);
        assert_eq!(changed.len(), 1);
        assert_eq!(out, "\"AddonList\"\r\n{\r\n\t\"workshop\\1.vpk\"\t\t\"0\"\r\n}\r\n");
    }
}
