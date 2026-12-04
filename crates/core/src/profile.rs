//! Perfil: qué addons usa el usuario, en qué orden y qué decisiones tomó en los conflictos.
//! Se guarda como JSON.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::addon::AddonInfo;
use crate::error::{Error, Result};
use crate::vpk::{VpkArchive, normalize_path};

pub const DEFAULT_MODS_FOLDER: &str = "custom_mods";
const PROFILE_VERSION: u32 = 1;
/// Nombre del perfil por defecto (`profile.json`).
pub const MAIN_PROFILE: &str = "Principal";

/// Nombre de perfil aceptable como nombre de archivo en Windows y Linux.
pub fn is_valid_profile_name(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty()
        && n == name
        && n.len() <= 60
        && !n.ends_with('.')
        && n.chars().all(|c| c.is_alphanumeric() || " _-().".contains(c))
}

/// Un addon dentro del perfil.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddonRecord {
    /// Identificador corto: el nombre del archivo sin `.vpk` (en el workshop es el ID).
    pub id: String,
    /// Ruta del `.vpk` original (nunca se modifica).
    pub source: PathBuf,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub files: usize,
    #[serde(default)]
    pub size: u64,
}

impl AddonRecord {
    /// Nombre para mostrar: título del addoninfo o, si no hay, el id.
    pub fn display_name(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.id)
    }
}

fn yes() -> bool {
    true
}

fn default_folder() -> String {
    DEFAULT_MODS_FOLDER.to_string()
}

fn default_version() -> u32 {
    PROFILE_VERSION
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    #[serde(default = "default_version")]
    pub version: u32,
    /// Carpeta "Left 4 Dead 2" (se detecta sola la primera vez).
    #[serde(default)]
    pub game_root: Option<PathBuf>,
    /// Carpeta en la raíz del juego donde va el pak01.
    #[serde(default = "default_folder")]
    pub mods_folder: String,
    /// Tamaño de chunk en MB (None = por defecto).
    #[serde(default)]
    pub chunk_mb: Option<u64>,
    /// Addons en orden de prioridad: el primero gana los conflictos.
    #[serde(default)]
    pub addons: Vec<AddonRecord>,
    /// Decisiones manuales: ruta interna → id del addon que gana.
    #[serde(default)]
    pub overrides: BTreeMap<String, String>,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            version: PROFILE_VERSION,
            game_root: None,
            mods_folder: default_folder(),
            chunk_mb: None,
            addons: Vec::new(),
            overrides: BTreeMap::new(),
        }
    }
}

/// Resultado de [`Profile::add`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddOutcome {
    Added(String),
    AlreadyPresent(String),
}

impl Profile {
    /// `%APPDATA%\l4d2mm\profile.json` en Windows, `~/.config/l4d2mm/profile.json` en Linux.
    /// La variable de entorno `L4D2MM_CONFIG_DIR` cambia la carpeta (para pruebas o modo portátil).
    pub fn default_path() -> PathBuf {
        if let Some(dir) = std::env::var_os("L4D2MM_CONFIG_DIR").filter(|d| !d.is_empty()) {
            return PathBuf::from(dir).join("profile.json");
        }
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("l4d2mm")
            .join("profile.json")
    }

    /// Carpeta de los perfiles extra: `<config>/l4d2mm/profiles/`.
    pub fn profiles_dir() -> PathBuf {
        Self::default_path().with_file_name("profiles")
    }

    /// Ruta del perfil `name`. El perfil principal es [`MAIN_PROFILE`] (el mismo que usa la CLI).
    pub fn path_for(name: &str) -> PathBuf {
        if name == MAIN_PROFILE {
            Self::default_path()
        } else {
            Self::profiles_dir().join(format!("{name}.json"))
        }
    }

    /// Nombres de los perfiles guardados; el principal siempre va primero.
    pub fn list() -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(Self::profiles_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                (p.extension()? == "json").then(|| p.file_stem()?.to_str().map(str::to_string))?
            })
            .filter(|n| is_valid_profile_name(n) && n != MAIN_PROFILE)
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        names.insert(0, MAIN_PROFILE.to_string());
        names
    }

    /// Carga el perfil; si el archivo no existe devuelve uno vacío.
    pub fn load(path: &Path) -> Result<Self> {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|source| Error::Profile {
                path: path.to_path_buf(),
                source,
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(Error::io(path, e)),
        }
    }

    /// Guarda de forma segura (archivo temporal + renombrar).
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| Error::io(dir, e))?;
        }
        let json = serde_json::to_vec_pretty(self).expect("el perfil siempre se puede serializar");
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json).map_err(|e| Error::io(&tmp, e))?;
        fs::rename(&tmp, path).map_err(|e| Error::io(path, e))?;
        Ok(())
    }

    /// Agrega un `.vpk` al final de la lista (prioridad más baja). Valida que se pueda abrir.
    pub fn add(&mut self, source: &Path) -> Result<AddOutcome> {
        let canonical = fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
        if let Some(r) = self
            .addons
            .iter()
            .find(|r| fs::canonicalize(&r.source).unwrap_or_else(|_| r.source.clone()) == canonical)
        {
            return Ok(AddOutcome::AlreadyPresent(r.id.clone()));
        }

        let archive = VpkArchive::open(&canonical)?;
        let info = AddonInfo::from_archive(&archive);
        let stem = canonical
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "addon".into());
        let mut id = stem.clone();
        let mut n = 2;
        while self.addons.iter().any(|r| r.id == id) {
            id = format!("{stem}-{n}");
            n += 1;
        }

        self.addons.push(AddonRecord {
            id: id.clone(),
            source: canonical,
            title: info.title,
            author: info.author,
            enabled: true,
            files: archive.entries().len(),
            size: archive.total_size(),
        });
        Ok(AddOutcome::Added(id))
    }

    /// Busca un addon por id o por posición (empezando en 1).
    pub fn find(&self, key: &str) -> Option<usize> {
        if let Some(i) = self.addons.iter().position(|r| r.id.eq_ignore_ascii_case(key)) {
            return Some(i);
        }
        key.parse::<usize>()
            .ok()
            .filter(|&n| n >= 1 && n <= self.addons.len())
            .map(|n| n - 1)
    }

    /// Quita un addon y las decisiones que lo favorecían.
    pub fn remove(&mut self, index: usize) -> AddonRecord {
        let r = self.addons.remove(index);
        self.overrides.retain(|_, id| *id != r.id);
        r
    }

    /// Mueve un addon a la posición `to` (0 = máxima prioridad).
    pub fn move_to(&mut self, from: usize, to: usize) {
        let r = self.addons.remove(from);
        let to = to.min(self.addons.len());
        self.addons.insert(to, r);
    }

    /// Fija qué addon gana una ruta en conflicto.
    pub fn set_override(&mut self, path: &str, addon_id: &str) -> Result<String> {
        let key = normalize_path(path)?;
        self.overrides.insert(key.clone(), addon_id.to_string());
        Ok(key)
    }

    pub fn clear_override(&mut self, path: &str) -> bool {
        normalize_path(path).is_ok_and(|k| self.overrides.remove(&k).is_some())
    }

    pub fn chunk_size(&self) -> u64 {
        self.chunk_mb
            .map(|mb| mb * 1024 * 1024)
            .unwrap_or(crate::vpk::DEFAULT_CHUNK_SIZE)
    }
}
