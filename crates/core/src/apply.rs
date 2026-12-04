//! Aplicar el perfil al juego (generar pak01 + gameinfo.txt) y restaurar.

use std::fs;
use std::path::PathBuf;

use crate::error::{Error, Result};
use crate::gameinfo::{self, GameInfoChange};
use crate::kv;
use crate::merge::{self, MergePlan, Source};
use crate::profile::Profile;
use crate::steam::{GameInstall, is_game_running};
use crate::vpk::{VpkArchive, WriteReport, remove_set};

/// Nombre del set de VPK que generamos.
pub const PAK_NAME: &str = "pak01";

/// Addons activos del perfil, abiertos y en orden de prioridad.
pub struct LoadedAddons {
    pub ids: Vec<String>,
    pub archives: Vec<VpkArchive>,
}

impl LoadedAddons {
    pub fn load(profile: &Profile) -> Result<Self> {
        let mut ids = Vec::new();
        let mut archives = Vec::new();
        for r in profile.addons.iter().filter(|r| r.enabled) {
            let a = VpkArchive::open(&r.source).map_err(|e| {
                Error::Other(format!("no se pudo abrir el addon {} ({}): {e}", r.display_name(), r.id))
            })?;
            ids.push(r.id.clone());
            archives.push(a);
        }
        Ok(Self { ids, archives })
    }

    pub fn sources(&self) -> Vec<Source<'_>> {
        self.ids
            .iter()
            .zip(&self.archives)
            .map(|(id, archive)| Source { id, archive })
            .collect()
    }

    pub fn plan(&self, profile: &Profile) -> Result<MergePlan> {
        Ok(merge::plan(&self.sources(), &profile.overrides)?)
    }
}

fn check_folder_name(folder: &str) -> Result<()> {
    let ok = !folder.is_empty()
        && folder.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && !["left4dead2", "update", "hl2", "bin", "platform"].contains(&folder.to_ascii_lowercase().as_str())
        && !folder.to_ascii_lowercase().starts_with("left4dead2");
    if ok {
        Ok(())
    } else {
        Err(Error::Other(format!(
            "nombre de carpeta inválido {folder:?}: usa letras, números, '_' o '-' y no una carpeta del juego"
        )))
    }
}

#[derive(Debug)]
pub struct ApplyReport {
    pub plan: MergePlan,
    pub write: WriteReport,
    pub gameinfo: GameInfoChange,
    pub mods_dir: PathBuf,
    /// Addons del perfil que siguen activos en el menú de complementos del juego.
    pub double_loaded: Vec<String>,
}

/// Genera el pak01 con los addons activos, lo pone en la carpeta del juego y registra
/// la carpeta en `gameinfo.txt`.
pub fn apply(game: &GameInstall, profile: &Profile) -> Result<ApplyReport> {
    check_folder_name(&profile.mods_folder)?;
    if is_game_running() {
        return Err(Error::GameRunning);
    }
    let loaded = LoadedAddons::load(profile)?;
    if loaded.ids.is_empty() {
        return Err(Error::Other("no hay addons activos en el perfil".into()));
    }
    let plan = loaded.plan(profile)?;
    let sources = loaded.sources();
    let builder = plan.builder(&sources, profile.chunk_size())?;

    let mods_dir = game.mods_dir(&profile.mods_folder);
    let write = builder.write(&mods_dir, PAK_NAME, |_, _, _| {})?;
    let gameinfo = gameinfo::ensure(&game.gameinfo_path(), &profile.mods_folder)?;
    let double_loaded = enabled_in_game(game, profile);

    Ok(ApplyReport { plan, write, gameinfo, mods_dir, double_loaded })
}

#[derive(Debug, Default)]
pub struct RestoreReport {
    pub line_removed: bool,
    pub deleted: Vec<PathBuf>,
}

/// Quita nuestra línea de `gameinfo.txt` y, si se pide, borra el pak01 generado.
pub fn restore(game: &GameInstall, folder: &str, delete_paks: bool) -> Result<RestoreReport> {
    check_folder_name(folder)?;
    if is_game_running() {
        return Err(Error::GameRunning);
    }
    let mut report = RestoreReport {
        line_removed: gameinfo::remove(&game.gameinfo_path(), folder)?,
        ..Default::default()
    };
    if delete_paks {
        let dir = game.mods_dir(folder);
        report.deleted = remove_set(&dir, PAK_NAME)?;
        // Borrar la carpeta solo si quedó vacía.
        let _ = fs::remove_dir(&dir);
    }
    Ok(report)
}

/// Ids de addons del perfil (activos) que también están activados en `addonlist.txt`:
/// en partidas locales se cargarían dos veces.
pub fn enabled_in_game(game: &GameInstall, profile: &Profile) -> Vec<String> {
    let Ok(bytes) = fs::read(game.addonlist_path()) else {
        return Vec::new();
    };
    let pairs = kv::pairs(&kv::decode_text(&bytes));
    let on: Vec<String> = pairs
        .iter()
        .filter(|(_, v)| v.trim() == "1")
        .filter_map(|(k, _)| {
            k.replace('\\', "/")
                .rsplit('/')
                .next()
                .map(|f| f.to_ascii_lowercase())
        })
        .collect();
    profile
        .addons
        .iter()
        .filter(|r| r.enabled)
        .filter(|r| {
            r.source
                .file_name()
                .is_some_and(|f| on.contains(&f.to_string_lossy().to_ascii_lowercase()))
        })
        .map(|r| r.id.clone())
        .collect()
}

/// Estado actual de la instalación.
#[derive(Debug)]
pub struct Status {
    pub game_root: PathBuf,
    pub gameinfo_line: bool,
    pub backup_exists: bool,
    pub pak_present: bool,
    pub running: bool,
    pub double_loaded: Vec<String>,
}

pub fn status(game: &GameInstall, profile: &Profile) -> Result<Status> {
    let gi = game.gameinfo_path();
    let text = fs::read(&gi).map_err(|e| Error::io(&gi, e))?;
    Ok(Status {
        game_root: game.root.clone(),
        gameinfo_line: gameinfo::has_line(&String::from_utf8_lossy(&text), &profile.mods_folder),
        backup_exists: gameinfo::backup_path(&gi).exists(),
        pak_present: game.mods_dir(&profile.mods_folder).join(format!("{PAK_NAME}_dir.vpk")).is_file(),
        running: is_game_running(),
        double_loaded: enabled_in_game(game, profile),
    })
}
