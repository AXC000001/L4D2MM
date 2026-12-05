//! Plan de fusión: decide, solo con los índices de los VPK, qué archivo de qué addon
//! entra al pak final. No lee ni copia datos (eso lo hace [`MergePlan::builder`] + el escritor).
//!
//! Reglas (PLAN.md 3.3):
//! - Se ignoran `addoninfo.txt` / `addonimage.*` y los archivos que el usuario excluyó.
//! - Misma ruta + mismo contenido (CRC32 y tamaño) = duplicado idéntico, sin conflicto.
//! - Conflicto real: gana el addon con más prioridad (el primero de la lista),
//!   salvo que el usuario haya elegido otro para esa ruta.
//! - Elegir un ganador para una pieza de modelo (.mdl/.vvd/.vtx/.phy/.ani) aplica a todo el modelo.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::addon::is_addon_metadata;
use crate::vpk::{VpkArchive, VpkBuilder, VpkError, normalize_path};

/// Un addon de entrada, en orden de prioridad.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub id: &'a str,
    pub archive: &'a VpkArchive,
    /// Rutas normalizadas de este addon que se dejan fuera.
    pub excluded: &'a BTreeSet<String>,
}

static NOTHING: BTreeSet<String> = BTreeSet::new();

impl<'a> Source<'a> {
    pub fn new(id: &'a str, archive: &'a VpkArchive) -> Self {
        Self { id, archive, excluded: &NOTHING }
    }

    pub fn excluding(mut self, excluded: &'a BTreeSet<String>) -> Self {
        self.excluded = excluded;
        self
    }
}

/// Un archivo de un addon que quiere ocupar una ruta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    /// Índice del addon en `sources`.
    pub addon: usize,
    /// Índice de la entrada dentro de su VPK.
    pub entry: usize,
    pub crc32: u32,
    pub size: u64,
}

/// Una ruta que dos o más addons traen con contenido distinto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub path: String,
    /// Addons que traen la ruta, en orden de prioridad.
    pub addons: Vec<usize>,
    /// Addon que gana.
    pub winner: usize,
    /// `true` si ganó por una decisión del usuario y no por prioridad.
    pub by_override: bool,
}

#[derive(Debug, Default, Clone)]
pub struct MergePlan {
    /// Ruta normalizada → archivo ganador.
    pub files: BTreeMap<String, Candidate>,
    /// Copias idénticas que se omitieron.
    pub identical: usize,
    pub conflicts: Vec<Conflict>,
    /// Rutas en conflicto que son archivos "combinables": reemplazar uno rompe al otro.
    pub mergeable: Vec<String>,
    /// Modelos (carpeta/nombre) cuyas piezas quedaron repartidas entre addons distintos.
    pub split_models: Vec<String>,
    /// Decisiones guardadas que ya no aplican (la ruta ya no está en conflicto o el addon no está).
    pub unused_overrides: Vec<String>,
}

impl MergePlan {
    pub fn total_size(&self) -> u64 {
        self.files.values().map(|c| c.size).sum()
    }

    /// Prepara el escritor con los archivos ganadores (copia directa desde los VPK originales).
    pub fn builder<'a>(&self, sources: &[Source<'a>], chunk_size: u64) -> Result<VpkBuilder<'a>, VpkError> {
        let mut b = VpkBuilder::new().chunk_size(chunk_size);
        for c in self.files.values() {
            b.add_archive_entry(sources[c.addon].archive, c.entry)?;
        }
        Ok(b)
    }

    /// Conflictos agrupados por (ganador, perdedores): cuántos archivos en cada caso.
    pub fn conflict_summary(&self) -> BTreeMap<(usize, Vec<usize>), usize> {
        let mut m = BTreeMap::new();
        for c in &self.conflicts {
            let losers: Vec<usize> = c.addons.iter().copied().filter(|&a| a != c.winner).collect();
            *m.entry((c.winner, losers)).or_insert(0) += 1;
        }
        m
    }
}

/// Calcula el plan. `overrides`: ruta → id del addon que debe ganar.
pub fn plan(sources: &[Source], overrides: &BTreeMap<String, String>) -> Result<MergePlan, VpkError> {
    let mut by_path: BTreeMap<String, Vec<Candidate>> = BTreeMap::new();
    for (ai, s) in sources.iter().enumerate() {
        for (ei, e) in s.archive.entries().iter().enumerate() {
            if is_addon_metadata(&e.path) {
                continue;
            }
            let key = normalize_path(&e.path)?;
            if s.excluded.contains(&key) {
                continue;
            }
            let list = by_path.entry(key).or_default();
            // Un mismo addon con la ruta repetida (distinto uso de mayúsculas): vale la primera.
            if list.last().is_some_and(|c| c.addon == ai) {
                continue;
            }
            list.push(Candidate { addon: ai, entry: ei, crc32: e.crc32, size: e.size() });
        }
    }

    // Decisiones sobre piezas de modelo aplican a todo el modelo.
    let group_overrides: HashMap<String, (&str, &str)> =
        overrides.iter().filter_map(|(p, id)| model_group(p).map(|g| (g, (p.as_str(), id.as_str())))).collect();

    let mut plan = MergePlan::default();
    let mut used_overrides: HashSet<&str> = HashSet::new();
    let mut group_winners: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    let mut group_conflicted: BTreeSet<String> = BTreeSet::new();

    for (path, cands) in by_path {
        let first = cands[0];
        let mut winner = first;
        let all_same = cands.iter().all(|c| c.crc32 == first.crc32 && c.size == first.size);

        if cands.len() > 1 && all_same {
            plan.identical += cands.len() - 1;
        } else if cands.len() > 1 {
            let group = model_group(&path);
            let wanted = overrides
                .get_key_value(&path)
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .or_else(|| group.as_ref().and_then(|g| group_overrides.get(g).copied()));
            let mut by_override = false;
            if let Some((key, id)) = wanted
                && let Some(c) = cands.iter().find(|c| sources[c.addon].id == id)
            {
                winner = *c;
                by_override = true;
                used_overrides.insert(key);
            }
            if let Some(g) = &group {
                group_conflicted.insert(g.clone());
            }
            if is_mergeable(&path) {
                plan.mergeable.push(path.clone());
            }
            plan.conflicts.push(Conflict {
                path: path.clone(),
                addons: cands.iter().map(|c| c.addon).collect(),
                winner: winner.addon,
                by_override,
            });
        }

        if let Some(g) = model_group(&path) {
            group_winners.entry(g).or_default().insert(winner.addon);
        }
        plan.files.insert(path, winner);
    }

    plan.split_models =
        group_conflicted.into_iter().filter(|g| group_winners.get(g).is_some_and(|w| w.len() > 1)).collect();
    plan.unused_overrides = overrides.keys().filter(|k| !used_overrides.contains(k.as_str())).cloned().collect();
    Ok(plan)
}

const MODEL_EXTS: [&str; 5] = ["mdl", "vvd", "vtx", "phy", "ani"];

/// `models/v_models/v_rifle_ak47.dx90.vtx` → `Some("models/v_models/v_rifle_ak47")`.
pub fn model_group(path: &str) -> Option<String> {
    let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
    let ext = file.rsplit_once('.')?.1;
    if !MODEL_EXTS.contains(&ext) {
        return None;
    }
    let stem = file.split('.').next()?;
    Some(if dir.is_empty() { stem.to_string() } else { format!("{dir}/{stem}") })
}

/// Archivos que el juego combina de varias fuentes en lugar de reemplazar.
pub fn is_mergeable(path: &str) -> bool {
    let p = path;
    p == "particles/particles_manifest.txt"
        || p == "scripts/soundmixers.txt"
        || p == "scripts/soundscapes_manifest.txt"
        || p == "scripts/game_sounds_manifest.txt"
        || (p.starts_with("scripts/game_sounds") && p.ends_with(".txt"))
        || (p.starts_with("missions/") && p.ends_with(".txt"))
        || (p.starts_with("resource/") && p.ends_with(".txt") && !p[9..].contains('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grupos_de_modelo() {
        assert_eq!(model_group("models/v/ak.dx90.vtx").as_deref(), Some("models/v/ak"));
        assert_eq!(model_group("models/v/ak.mdl").as_deref(), Some("models/v/ak"));
        assert_eq!(model_group("models/v/ak.vmt"), None);
        assert_eq!(model_group("ak.phy").as_deref(), Some("ak"));
    }

    #[test]
    fn combinables() {
        assert!(is_mergeable("particles/particles_manifest.txt"));
        assert!(is_mergeable("scripts/game_sounds_weapons.txt"));
        assert!(is_mergeable("missions/campaign1.txt"));
        assert!(is_mergeable("resource/left4dead2_english.txt"));
        assert!(!is_mergeable("resource/ui/hud/x.res"));
        assert!(!is_mergeable("scripts/hudlayout.res"));
    }
}
