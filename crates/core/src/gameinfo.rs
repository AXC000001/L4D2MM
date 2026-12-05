//! Edición quirúrgica de `gameinfo.txt`: solo se agrega/quita UNA línea
//! (`Game <carpeta>`), el resto del archivo queda byte a byte igual.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};

/// Comentario que marca la línea como nuestra.
pub const MARKER: &str = "// l4d2mm";
const BACKUP_NAME: &str = "gameinfo.txt.l4d2mm.bak";

/// Tokens de una línea, sin comentario y sin comillas.
fn tokens(line: &str) -> Vec<&str> {
    let code = line.split("//").next().unwrap_or("");
    code.split_whitespace().map(|t| t.trim_matches('"')).collect()
}

fn is_mods_line(line: &str, folder: &str) -> bool {
    let t = tokens(line);
    t.len() >= 2 && t[0].eq_ignore_ascii_case("game") && t[1].eq_ignore_ascii_case(folder)
}

/// ¿Está ya la línea `Game <folder>`? (la nuestra o una puesta a mano)
pub fn has_line(text: &str, folder: &str) -> bool {
    text.lines().any(|l| is_mods_line(l, folder))
}

/// Devuelve el texto con la línea insertada antes del primer `Game` de `SearchPaths`,
/// o `None` si ya estaba.
pub fn with_line(text: &str, folder: &str) -> Result<Option<String>> {
    if has_line(text, folder) {
        return Ok(None);
    }
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = text.split_inclusive('\n').collect();

    let search = lines
        .iter()
        .position(|l| tokens(l).first().is_some_and(|t| t.eq_ignore_ascii_case("searchpaths")))
        .ok_or_else(|| {
            Error::GameInfo(
                crate::t!("no se encontró el bloque SearchPaths", "the SearchPaths block was not found").into(),
            )
        })?;
    let first_game = lines[search + 1..]
        .iter()
        .position(|l| tokens(l).first().is_some_and(|t| t.to_ascii_lowercase().starts_with("game")))
        .map(|i| i + search + 1)
        .ok_or_else(|| {
            Error::GameInfo(crate::t!("SearchPaths no tiene ninguna línea Game", "SearchPaths has no Game line").into())
        })?;

    let line = lines[first_game];
    let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let new_line = format!("{indent}Game\t\t\t\t{folder}\t{MARKER}{eol}");

    let mut out = String::with_capacity(text.len() + new_line.len());
    for (i, l) in lines.iter().enumerate() {
        if i == first_game {
            out.push_str(&new_line);
        }
        out.push_str(l);
    }
    Ok(Some(out))
}

/// Devuelve el texto sin la línea `Game <folder>`, o `None` si no estaba.
pub fn without_line(text: &str, folder: &str) -> Option<String> {
    let mut removed = false;
    let out: String = text
        .split_inclusive('\n')
        .filter(|l| {
            let ours = is_mods_line(l, folder);
            removed |= ours;
            !ours
        })
        .collect();
    removed.then_some(out)
}

/// Cambio hecho por [`ensure`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GameInfoChange {
    /// Se agregó la línea (no estaba).
    pub changed: bool,
    /// Se creó la copia de seguridad (solo la primera vez).
    pub backup_created: Option<PathBuf>,
}

pub fn backup_path(gameinfo: &Path) -> PathBuf {
    gameinfo.with_file_name(BACKUP_NAME)
}

fn read_text(path: &Path) -> Result<String> {
    let bytes = fs::read(path).map_err(|e| Error::io(path, e))?;
    String::from_utf8(bytes).map_err(|_| {
        Error::GameInfo(crate::tr!(
            "{} no es texto UTF-8; no se toca",
            "{} is not UTF-8 text; left untouched",
            path.display()
        ))
    })
}

fn write_atomic(path: &Path, text: &str) -> Result<()> {
    let tmp = path.with_file_name("gameinfo.txt.l4d2mm.tmp");
    fs::write(&tmp, text).map_err(|e| Error::io(&tmp, e))?;
    fs::rename(&tmp, path).map_err(|e| Error::io(path, e))
}

/// Se asegura de que `gameinfo.txt` tenga la línea. La primera vez guarda una copia
/// de seguridad del archivo sin nuestra línea.
pub fn ensure(path: &Path, folder: &str) -> Result<GameInfoChange> {
    let text = read_text(path)?;
    let mut change = GameInfoChange::default();

    let backup = backup_path(path);
    if !backup.exists() {
        let vanilla = without_line(&text, folder).unwrap_or_else(|| text.clone());
        fs::write(&backup, vanilla).map_err(|e| Error::io(&backup, e))?;
        change.backup_created = Some(backup);
    }
    if let Some(new_text) = with_line(&text, folder)? {
        write_atomic(path, &new_text)?;
        change.changed = true;
    }
    Ok(change)
}

/// Quita la línea si está. Devuelve `true` si se quitó.
pub fn remove(path: &Path, folder: &str) -> Result<bool> {
    let text = read_text(path)?;
    match without_line(&text, folder) {
        Some(new_text) => {
            write_atomic(path, &new_text)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const L4D2: &str = "\"GameInfo\"\r\n{\r\n\tgame\t\"Left 4 Dead 2\"\t// Window title\r\n\tFileSystem\r\n\t{\r\n\t\tSteamAppId\t\t\t\t550\r\n\t\t// For each \"Game\" search path, it adds...\r\n\t\tSearchPaths\r\n\t\t{\r\n\t\t\tGame\t\t\t\tupdate\r\n\t\t\tGame\t\t\t\tleft4dead2_dlc3\r\n\t\t\tGame\t\t\t\t|gameinfo_path|.\r\n\t\t\tGame\t\t\t\thl2\r\n\t\t}\r\n\t}\r\n}\r\n";

    #[test]
    fn inserta_antes_de_update_y_respeta_crlf() {
        let out = with_line(L4D2, "custom_mods").unwrap().unwrap();
        assert!(out.contains("\t\t{\r\n\t\t\tGame\t\t\t\tcustom_mods\t// l4d2mm\r\n\t\t\tGame\t\t\t\tupdate\r\n"));
        // "game "Left 4 Dead 2"" (título) no cuenta como línea Game de SearchPaths.
        assert!(out.starts_with("\"GameInfo\"\r\n{\r\n\tgame\t\"Left 4 Dead 2\""));
        assert_eq!(out.len(), L4D2.len() + "\t\t\tGame\t\t\t\tcustom_mods\t// l4d2mm\r\n".len());
    }

    #[test]
    fn idempotente_y_reversible() {
        let out = with_line(L4D2, "custom_mods").unwrap().unwrap();
        assert!(with_line(&out, "custom_mods").unwrap().is_none());
        assert_eq!(without_line(&out, "custom_mods").unwrap(), L4D2);
        assert!(without_line(L4D2, "custom_mods").is_none());
    }

    #[test]
    fn reconoce_linea_puesta_a_mano() {
        let manual =
            L4D2.replace("\t\t\tGame\t\t\t\tupdate", "\t\t\tGame\t\t\t\tcustom_mods\r\n\t\t\tGame\t\t\t\tupdate");
        assert!(has_line(&manual, "custom_mods"));
        assert!(with_line(&manual, "custom_mods").unwrap().is_none());
        assert_eq!(without_line(&manual, "custom_mods").unwrap(), L4D2);
    }

    #[test]
    fn sin_searchpaths_es_error() {
        assert!(with_line("\"GameInfo\" { }", "custom_mods").is_err());
    }

    #[test]
    fn archivo_con_backup() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("gameinfo.txt");
        fs::write(&p, L4D2).unwrap();
        let c = ensure(&p, "custom_mods").unwrap();
        assert!(c.changed);
        assert_eq!(fs::read_to_string(c.backup_created.unwrap()).unwrap(), L4D2);
        let c2 = ensure(&p, "custom_mods").unwrap();
        assert_eq!(c2, GameInfoChange::default());
        assert!(remove(&p, "custom_mods").unwrap());
        assert_eq!(fs::read_to_string(&p).unwrap(), L4D2);
        assert!(!remove(&p, "custom_mods").unwrap());
    }
}
