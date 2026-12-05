//! Aplicar el perfil al juego (generar pak01 + gameinfo.txt) y restaurar.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::error::{Error, Result};
use crate::gameinfo::{self, GameInfoChange};
use crate::kv;
use crate::merge::{self, MergePlan, Source};
use crate::profile::Profile;
use crate::steam::{GameInstall, is_game_running};
use crate::vpk::{VpkArchive, VpkError, WriteReport, remove_set, safe_relative_path};

/// Nombre del set de VPK que generamos.
pub const PAK_NAME: &str = "pak01";
/// Archivo junto al pak01 con la huella del perfil aplicado.
pub const MARKER_NAME: &str = "l4d2mm_aplicado.txt";

/// Huella guardada en la carpeta de mods por el último Aplicar, si existe.
pub fn applied_fingerprint(game: &GameInstall, folder: &str) -> Option<String> {
    let text = fs::read_to_string(game.mods_dir(folder).join(MARKER_NAME)).ok()?;
    Some(text.trim().to_string()).filter(|s| !s.is_empty())
}

/// Addons activos del perfil, abiertos y en orden de prioridad.
pub struct LoadedAddons {
    pub ids: Vec<String>,
    pub archives: Vec<VpkArchive>,
    /// Archivos excluidos de cada addon.
    pub excluded: Vec<std::collections::BTreeSet<String>>,
}

impl LoadedAddons {
    pub fn load(profile: &Profile) -> Result<Self> {
        let mut ids = Vec::new();
        let mut archives = Vec::new();
        let mut excluded = Vec::new();
        for r in profile.addons.iter().filter(|r| r.enabled) {
            let a = VpkArchive::open(&r.source).map_err(|e| {
                Error::Other(crate::tr!(
                    "no se pudo abrir el addon {} ({}): {e}",
                    "could not open the addon {} ({}): {e}",
                    r.display_name(),
                    r.id
                ))
            })?;
            ids.push(r.id.clone());
            archives.push(a);
            excluded.push(r.excluded.clone());
        }
        Ok(Self { ids, archives, excluded })
    }

    pub fn sources(&self) -> Vec<Source<'_>> {
        self.ids
            .iter()
            .zip(&self.archives)
            .zip(&self.excluded)
            .map(|((id, a), ex)| Source::new(id, a).excluding(ex))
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
        Err(Error::Other(crate::tr!(
            "nombre de carpeta inválido {folder:?}: usa letras, números, '_' o '-' y no una carpeta del juego",
            "invalid folder name {folder:?}: use letters, numbers, '_' or '-', and not a game folder"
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
    apply_with(game, profile, |_, _, _| {}, None)
}

/// Como [`apply`], informando el progreso (`hechos, total, ruta`) y con opción de cancelar.
/// Si se cancela o falla, el juego queda como estaba.
pub fn apply_with(
    game: &GameInstall,
    profile: &Profile,
    on_progress: impl FnMut(usize, usize, &str),
    cancel: Option<&AtomicBool>,
) -> Result<ApplyReport> {
    check_folder_name(&profile.mods_folder)?;
    if is_game_running() {
        return Err(Error::GameRunning);
    }
    let loaded = LoadedAddons::load(profile)?;
    if loaded.ids.is_empty() {
        return Err(Error::Other(
            crate::t!("no hay addons activos en el perfil", "there are no enabled addons in the profile").into(),
        ));
    }
    let plan = loaded.plan(profile)?;
    let sources = loaded.sources();
    let mut builder = plan.builder(&sources, profile.chunk_size())?;
    if let Some(c) = cancel {
        builder = builder.cancel_flag(c);
    }

    let mods_dir = game.mods_dir(&profile.mods_folder);
    let write = builder.write(&mods_dir, PAK_NAME, on_progress)?;
    let gameinfo = gameinfo::ensure(&game.gameinfo_path(), &profile.mods_folder)?;
    // Nota con la huella de lo aplicado: así se sabe si hay cambios sin aplicar.
    let marker = mods_dir.join(MARKER_NAME);
    fs::write(
        &marker,
        format!(
            "{}
",
            profile.fingerprint()
        ),
    )
    .map_err(|e| Error::io(&marker, e))?;
    let double_loaded = enabled_in_game(game, profile);

    Ok(ApplyReport { plan, write, gameinfo, mods_dir, double_loaded })
}

#[derive(Debug, Default, Clone)]
pub struct ExportReport {
    pub files: usize,
    pub bytes: u64,
    /// Archivos cuyo CRC32 no coincidía con el índice del addon (se copiaron igual).
    pub crc_mismatches: Vec<String>,
}

/// "Exportar a carpeta": escribe en `dest` los archivos sueltos que irían dentro del pak01
/// (útil para revisar o depurar). `dest` debe no existir o estar vacía.
pub fn export(
    profile: &Profile,
    dest: &Path,
    mut on_progress: impl FnMut(usize, usize, &str),
    cancel: Option<&AtomicBool>,
) -> Result<ExportReport> {
    if fs::read_dir(dest).is_ok_and(|mut d| d.next().is_some()) {
        return Err(Error::Other(crate::tr!(
            "la carpeta {} no está vacía; elige una carpeta vacía o nueva",
            "the folder {} is not empty; choose an empty or new folder",
            dest.display()
        )));
    }
    let loaded = LoadedAddons::load(profile)?;
    let plan = loaded.plan(profile)?;
    let mut readers: Vec<_> = loaded.archives.iter().map(VpkArchive::reader).collect();
    let total = plan.files.len();
    let mut report = ExportReport::default();

    for (i, (path, c)) in plan.files.iter().enumerate() {
        if cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
            return Err(VpkError::Cancelled.into());
        }
        on_progress(i, total, path);
        let entry = &loaded.archives[c.addon].entries()[c.entry];
        let target = dest.join(safe_relative_path(path)?);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| Error::io(parent, e))?;
        }
        let file = File::create(&target).map_err(|e| Error::io(&target, e))?;
        let mut out = BufWriter::new(file);
        let crc = readers[c.addon].copy_to(entry, &mut out)?;
        out.flush().map_err(|e| Error::io(&target, e))?;
        if crc != entry.crc32 {
            report.crc_mismatches.push(path.clone());
        }
        report.files += 1;
        report.bytes += entry.size();
    }
    on_progress(total, total, "");
    Ok(report)
}

#[derive(Debug, Default)]
pub struct RestoreReport {
    pub line_removed: bool,
    pub deleted: Vec<PathBuf>,
    /// Addons que se volvieron a activar en el menú Complementos (los había apagado l4d2mm).
    pub reenabled: Vec<String>,
    /// Si no se pudo tocar addonlist.txt (el resto sí se restauró).
    pub addonlist_error: Option<String>,
}

/// Quita nuestra línea de `gameinfo.txt` y, si se pide, borra el pak01 generado.
pub fn restore(game: &GameInstall, folder: &str, delete_paks: bool) -> Result<RestoreReport> {
    check_folder_name(folder)?;
    if is_game_running() {
        return Err(Error::GameRunning);
    }
    let mut report =
        RestoreReport { line_removed: gameinfo::remove(&game.gameinfo_path(), folder)?, ..Default::default() };
    if delete_paks {
        let dir = game.mods_dir(folder);
        report.deleted = remove_set(&dir, PAK_NAME)?;
        let _ = fs::remove_file(dir.join(MARKER_NAME));
        // Borrar la carpeta solo si quedó vacía.
        let _ = fs::remove_dir(&dir);
    }
    // El menú Complementos vuelve a como estaba antes de "Desactivarlos en el juego".
    match crate::addonlist::reenable(game) {
        Ok(v) => report.reenabled = v,
        Err(e) => report.addonlist_error = Some(e.to_string()),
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
        .filter_map(|(k, _)| k.replace('\\', "/").rsplit('/').next().map(|f| f.to_ascii_lowercase()))
        .collect();
    profile
        .addons
        .iter()
        .filter(|r| r.enabled)
        .filter(|r| r.source.file_name().is_some_and(|f| on.contains(&f.to_string_lossy().to_ascii_lowercase())))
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
    /// Huella del perfil que generó el pak01 actual (ver [`Profile::fingerprint`]).
    pub applied: Option<String>,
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
        applied: applied_fingerprint(game, &profile.mods_folder),
        running: is_game_running(),
        double_loaded: enabled_in_game(game, profile),
    })
}
