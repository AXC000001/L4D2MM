//! Compartir un perfil con otra persona: solo addons del Steam Workshop (los demás no se
//! pueden volver a descargar). Se comparte como **código** (`L4D2MM-1.` + JSON comprimido en
//! base64) o como **archivo** `.json`.
//!
//! Lo que viaja: el orden, activado/desactivado, grupo, título, archivos excluidos y
//! decisiones de conflicto. Nunca rutas de tu PC.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::profile::Profile;
use crate::steam::GameInstall;

const CODE_PREFIX: &str = "L4D2MM-1.";
/// Prefijo de cuando la app se llamaba MML4D2 (se sigue aceptando).
const OLD_PREFIX: &str = "MML4D2-1.";
const SHARE_VERSION: u32 = 1;

fn yes() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedAddon {
    /// ID del Workshop.
    #[serde(rename = "w")]
    pub workshop_id: String,
    #[serde(rename = "t", default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(rename = "on", default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(rename = "g", default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(rename = "x", default, skip_serializing_if = "BTreeSet::is_empty")]
    pub excluded: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedProfile {
    #[serde(rename = "v")]
    pub version: u32,
    #[serde(rename = "a")]
    pub addons: Vec<SharedAddon>,
    /// Ruta interna → ID del Workshop que gana.
    #[serde(rename = "o", default, skip_serializing_if = "BTreeMap::is_empty")]
    pub overrides: BTreeMap<String, String>,
}

/// Si el nombre del archivo es un número largo, es el ID del Workshop (`123456789.vpk`).
pub fn workshop_id(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    (stem.len() >= 6 && stem.bytes().all(|b| b.is_ascii_digit())).then(|| stem.to_string())
}

impl SharedProfile {
    /// Toma la lista del perfil. Devuelve también los nombres de los addons que no son del
    /// Workshop (no se pueden compartir).
    pub fn from_profile(p: &Profile) -> (Self, Vec<String>) {
        let mut addons = Vec::new();
        let mut skipped = Vec::new();
        let mut wid_of: BTreeMap<&str, String> = BTreeMap::new();
        for r in &p.addons {
            match workshop_id(&r.source) {
                Some(w) if !addons.iter().any(|a: &SharedAddon| a.workshop_id == w) => {
                    wid_of.insert(&r.id, w.clone());
                    addons.push(SharedAddon {
                        workshop_id: w,
                        title: r.title.clone(),
                        enabled: r.enabled,
                        group: r.group.clone(),
                        excluded: r.excluded.clone(),
                    });
                }
                Some(_) => {}
                None => skipped.push(r.display_name().to_string()),
            }
        }
        let overrides = p
            .overrides
            .iter()
            .filter_map(|(path, id)| Some((path.clone(), wid_of.get(id.as_str())?.clone())))
            .collect();
        (Self { version: SHARE_VERSION, addons, overrides }, skipped)
    }

    /// Código para pegar en un chat.
    pub fn to_code(&self) -> String {
        let json = serde_json::to_vec(self).expect("siempre se puede serializar");
        let packed = miniz_oxide::deflate::compress_to_vec(&json, 9);
        format!("{CODE_PREFIX}{}", b64_encode(&packed))
    }

    /// Texto para guardar como archivo.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("siempre se puede serializar")
    }

    /// Lee un código o el contenido de un archivo compartido.
    pub fn parse(text: &str) -> Result<Self> {
        let bad =
            |why: &str| Error::Other(crate::tr!("el código no es válido ({why})", "the code is not valid ({why})"));
        let t: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let shared: Self = if let Some(body) = t.strip_prefix(CODE_PREFIX).or_else(|| t.strip_prefix(OLD_PREFIX)) {
            let packed = b64_decode(body)
                .ok_or_else(|| bad(crate::t!("está cortado o mal copiado", "it is cut off or badly copied")))?;
            let json = miniz_oxide::inflate::decompress_to_vec_with_limit(&packed, 8 * 1024 * 1024)
                .map_err(|_| bad(crate::t!("está cortado o mal copiado", "it is cut off or badly copied")))?;
            serde_json::from_slice(&json).map_err(|_| bad(crate::t!("no es un perfil", "it is not a profile")))?
        } else if t.starts_with('{') {
            serde_json::from_str(text.trim()).map_err(|_| bad(crate::t!("no es un perfil", "it is not a profile")))?
        } else if t.starts_with("L4D2MM-") || t.starts_with("MML4D2-") {
            return Err(bad(crate::t!(
                "es de una versión más nueva de la app",
                "it comes from a newer version of the app"
            )));
        } else {
            return Err(bad(crate::t!("debe empezar con L4D2MM-1.", "it must start with L4D2MM-1.")));
        };
        if shared.version > SHARE_VERSION {
            return Err(bad(crate::t!(
                "es de una versión más nueva de la app",
                "it comes from a newer version of the app"
            )));
        }
        if shared.addons.iter().any(|a| workshop_id(Path::new(&format!("{}.vpk", a.workshop_id))).is_none()) {
            return Err(bad(crate::t!("trae un ID del Workshop inválido", "it has an invalid Workshop ID")));
        }
        Ok(shared)
    }

    /// Dónde está cada addon en esta PC (`None` = falta suscribirse).
    /// Busca primero en el perfil actual y luego en `addons/workshop` y `addons` del juego.
    pub fn locate(&self, current: &Profile, game: Option<&GameInstall>) -> Vec<Option<PathBuf>> {
        self.addons
            .iter()
            .map(|a| {
                if let Some(r) = current.addons.iter().find(|r| workshop_id(&r.source).as_ref() == Some(&a.workshop_id))
                {
                    return Some(r.source.clone());
                }
                let file = format!("{}.vpk", a.workshop_id);
                game.into_iter()
                    .flat_map(|g| [g.workshop_dir(), g.addons_dir()])
                    .map(|d| d.join(&file))
                    .find(|p| p.is_file())
            })
            .collect()
    }

    /// Crea un perfil con los addons encontrados (`found`, de [`Self::locate`]), en el orden
    /// compartido. Carpeta del juego, carpeta de mods y tamaño de chunk se toman de `base`.
    /// Devuelve el perfil y los addons que no se pudieron agregar.
    pub fn to_profile(&self, found: &[Option<PathBuf>], base: &Profile) -> (Profile, Vec<String>) {
        let mut p = Profile {
            game_root: base.game_root.clone(),
            mods_folder: base.mods_folder.clone(),
            chunk_mb: base.chunk_mb,
            ..Profile::default()
        };
        let mut failed = Vec::new();
        let mut id_of: BTreeMap<&str, String> = BTreeMap::new();
        for (a, path) in self.addons.iter().zip(found) {
            let Some(path) = path else { continue };
            match p.add(path) {
                Ok(crate::profile::AddOutcome::Added(id)) => {
                    let r = p.addons.last_mut().expect("recién agregado");
                    r.enabled = a.enabled;
                    r.group = a.group.clone();
                    r.excluded = a.excluded.clone();
                    if r.title.is_none() {
                        r.title = a.title.clone();
                    }
                    id_of.insert(&a.workshop_id, id);
                }
                Ok(_) => {}
                Err(e) => failed.push(format!("{}: {e}", a.title.as_deref().unwrap_or(&a.workshop_id))),
            }
        }
        p.overrides = self
            .overrides
            .iter()
            .filter_map(|(path, w)| Some((path.clone(), id_of.get(w.as_str())?.clone())))
            .collect();
        (p, failed)
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Base64 "url" sin relleno (se puede pegar en cualquier chat sin que se rompa).
fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | (u32::from(b) << (16 - 8 * i)));
        for i in 0..=chunk.len() {
            out.push(B64[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

fn b64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in text.bytes() {
        let v = B64.iter().position(|&x| x == c)? as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::AddonRecord;

    fn rec(id: &str, file: &str) -> AddonRecord {
        AddonRecord {
            id: id.into(),
            source: PathBuf::from(format!("C:/privado/{file}")),
            title: Some(format!("Titulo {id}")),
            author: None,
            enabled: true,
            files: 1,
            size: 1,
            group: None,
            excluded: Default::default(),
        }
    }

    #[test]
    fn base64_ida_y_vuelta() {
        for n in 0..20 {
            let data: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
            assert_eq!(b64_decode(&b64_encode(&data)).unwrap(), data);
        }
        assert!(b64_decode("no+válido").is_none());
    }

    #[test]
    fn codigo_ida_y_vuelta_sin_rutas_privadas() {
        let mut p = Profile::default();
        p.addons.push(rec("123456789", "123456789.vpk"));
        p.addons.push(rec("mio", "mi_mod.vpk"));
        let mut b = rec("987654321", "987654321.vpk");
        b.enabled = false;
        b.group = Some("Armas".into());
        b.excluded.insert("sound/x.wav".into());
        p.addons.push(b);
        p.overrides.insert("models/a.mdl".into(), "987654321".into());
        p.overrides.insert("models/b.mdl".into(), "mio".into());

        let (s, skipped) = SharedProfile::from_profile(&p);
        assert_eq!(skipped, ["Titulo mio"]);
        assert_eq!(s.addons.len(), 2);
        assert_eq!(s.overrides.len(), 1, "la decisión a favor de un addon local no viaja");
        let code = s.to_code();
        assert!(code.starts_with(CODE_PREFIX));
        assert!(!code.contains("privado"));
        assert!(!s.to_json().contains("privado"), "nunca rutas de la PC");
        // Pegado con saltos de línea y espacios, sigue valiendo.
        let messy = format!("  {}\n{}  ", &code[..20], &code[20..]);
        assert_eq!(SharedProfile::parse(&messy).unwrap(), s);
        assert_eq!(SharedProfile::parse(&s.to_json()).unwrap(), s);
        // Los códigos con el nombre viejo siguen valiendo.
        let old = code.replacen(CODE_PREFIX, OLD_PREFIX, 1);
        assert_eq!(SharedProfile::parse(&old).unwrap(), s);
    }

    #[test]
    fn codigos_malos_dan_error() {
        assert!(SharedProfile::parse("hola").is_err());
        assert!(SharedProfile::parse("L4D2MM-1.xyz").is_err());
        assert!(SharedProfile::parse("L4D2MM-9.abc").is_err());
        assert!(SharedProfile::parse(r#"{"v":1,"a":[{"w":"../x"}]}"#).is_err());
    }
}
