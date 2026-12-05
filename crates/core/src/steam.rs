//! Localizar la instalación de Left 4 Dead 2 (sin rutas fijas).

use std::path::{Path, PathBuf};

use crate::error::{Error, Result};

pub const L4D2_APP_ID: u32 = 550;

/// Una instalación de L4D2. `root` es la carpeta "Left 4 Dead 2" (la que contiene `left4dead2/`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameInstall {
    pub root: PathBuf,
}

impl GameInstall {
    /// Busca L4D2 en las bibliotecas de Steam (Windows y Linux).
    pub fn detect() -> Result<Self> {
        let steam = steamlocate::SteamDir::locate()
            .map_err(|e| Error::GameNotFound(crate::tr!("no se encontró Steam ({e})", "Steam was not found ({e})")))?;
        let (app, library) = steam
            .find_app(L4D2_APP_ID)
            .map_err(|e| {
                Error::GameNotFound(crate::tr!(
                    "error leyendo las bibliotecas de Steam ({e})",
                    "error reading the Steam libraries ({e})"
                ))
            })?
            .ok_or_else(|| {
                Error::GameNotFound(
                    crate::t!(
                        "no está instalado en ninguna biblioteca de Steam",
                        "it is not installed in any Steam library"
                    )
                    .into(),
                )
            })?;
        Self::from_root(library.resolve_app_dir(&app))
    }

    /// Usa una ruta dada por el usuario. Acepta la carpeta "Left 4 Dead 2" o su subcarpeta `left4dead2`.
    pub fn from_root(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let candidates = [path.to_path_buf(), path.parent().map(Path::to_path_buf).unwrap_or_default()];
        for root in candidates {
            if root.join("left4dead2").join("gameinfo.txt").is_file() {
                return Ok(Self { root });
            }
        }
        Err(Error::GameNotFound(crate::tr!(
            "{} no parece una instalación de L4D2 (falta left4dead2/gameinfo.txt)",
            "{} does not look like an L4D2 install (left4dead2/gameinfo.txt is missing)",
            path.display()
        )))
    }

    pub fn game_dir(&self) -> PathBuf {
        self.root.join("left4dead2")
    }

    pub fn gameinfo_path(&self) -> PathBuf {
        self.game_dir().join("gameinfo.txt")
    }

    pub fn addons_dir(&self) -> PathBuf {
        self.game_dir().join("addons")
    }

    pub fn workshop_dir(&self) -> PathBuf {
        self.addons_dir().join("workshop")
    }

    pub fn addonlist_path(&self) -> PathBuf {
        self.game_dir().join("addonlist.txt")
    }

    /// Carpeta en la raíz del juego donde van nuestros pak01 (ej. `custom_mods`).
    pub fn mods_dir(&self, folder: &str) -> PathBuf {
        self.root.join(folder)
    }
}

/// ¿Está L4D2 abierto? (Windows: left4dead2.exe; Linux: hl2_linux)
pub fn is_game_running() -> bool {
    use sysinfo::{ProcessRefreshKind, RefreshKind, System};
    let sys = System::new_with_specifics(RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing()));
    sys.processes().values().any(|p| {
        let name = p.name().to_string_lossy().to_ascii_lowercase();
        name == "left4dead2.exe" || name == "left4dead2" || name == "hl2_linux"
    })
}
