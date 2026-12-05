//! Comandos del perfil: agregar addons, ordenar, ver conflictos, aplicar y restaurar.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::Subcommand;
use l4d2mm_core::apply::{self, LoadedAddons};
use l4d2mm_core::profile::{AddOutcome, Profile};
use l4d2mm_core::steam::GameInstall;

use crate::human;

#[derive(Subcommand)]
pub enum ManageCmd {
    /// Busca la instalación de L4D2 y la guarda en el perfil.
    Detect,
    /// Estado: gameinfo.txt, pak01, juego abierto, addons duplicados.
    Status,
    /// Agrega addons (.vpk o carpetas con .vpk) al final de la lista.
    Add {
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    /// Quita addons del perfil (no borra el .vpk original).
    Rm {
        #[arg(required = true)]
        addons: Vec<String>,
    },
    /// Lista los addons del perfil en orden de prioridad.
    Ls,
    /// Cambia la prioridad: mueve un addon a una posición (1 = gana todo).
    Mv { addon: String, position: usize },
    /// Activa addons del perfil.
    Enable {
        #[arg(required = true)]
        addons: Vec<String>,
    },
    /// Desactiva addons del perfil (siguen en la lista).
    Disable {
        #[arg(required = true)]
        addons: Vec<String>,
    },
    /// Muestra los conflictos entre los addons activos.
    Conflicts {
        /// Lista cada archivo en conflicto.
        #[arg(long)]
        all: bool,
    },
    /// Elige qué addon gana un archivo en conflicto (en modelos aplica a todo el modelo).
    Prefer { path: String, addon: String },
    /// Borra una decisión de `prefer`.
    Unprefer { path: String },
    /// Genera el pak01 en la carpeta del juego y registra la carpeta en gameinfo.txt.
    Apply,
    /// Quita la carpeta de gameinfo.txt (deja el juego como antes).
    Restore {
        /// Además borra el pak01 generado.
        #[arg(long)]
        delete_paks: bool,
    },
}

pub fn run(cmd: ManageCmd, profile_path: Option<PathBuf>, game_arg: Option<PathBuf>) -> Result<()> {
    let path = profile_path.unwrap_or_else(Profile::default_path);
    let mut profile = Profile::load(&path)?;
    let before = profile.clone();

    match cmd {
        ManageCmd::Detect => {
            let game = resolve_game(&mut profile, game_arg.as_deref())?;
            println!("L4D2 encontrado en: {}", game.root.display());
            println!("Carpeta de mods:    {}", game.mods_dir(&profile.mods_folder).display());
        }
        ManageCmd::Status => {
            let game = resolve_game(&mut profile, game_arg.as_deref())?;
            let s = apply::status(&game, &profile)?;
            let yn = |b: bool| if b { "sí" } else { "no" };
            println!("Juego:              {}", s.game_root.display());
            println!("Juego abierto:      {}", yn(s.running));
            println!("Línea en gameinfo:  {}", yn(s.gameinfo_line));
            println!("Backup de gameinfo: {}", yn(s.backup_exists));
            println!("pak01 generado:     {}", yn(s.pak_present));
            let active = profile.addons.iter().filter(|r| r.enabled).count();
            println!("Addons en perfil:   {} ({} activos)", profile.addons.len(), active);
            warn_double(&s.double_loaded, &profile);
            if s.pak_present && !s.gameinfo_line {
                println!("AVISO: falta la línea en gameinfo.txt (¿Steam verificó/actualizó el juego?). Usa `apply`.");
            }
        }
        ManageCmd::Add { paths } => {
            for p in expand_vpks(&paths)? {
                match profile.add(&p) {
                    Ok(AddOutcome::Added(id)) => {
                        let r = &profile.addons[profile.find(&id).unwrap()];
                        println!("+ {:<14} {}  ({} archivos, {})", id, r.display_name(), r.files, human(r.size));
                    }
                    Ok(AddOutcome::AlreadyPresent(id)) => println!("= {id:<14} ya estaba en el perfil"),
                    Err(e) => println!("! {}: {e}", p.display()),
                }
            }
        }
        ManageCmd::Rm { addons } => {
            for key in addons {
                let i = find(&profile, &key)?;
                let r = profile.remove(i);
                println!("- {} {}", r.id, r.display_name());
            }
        }
        ManageCmd::Ls => print_list(&profile),
        ManageCmd::Mv { addon, position } => {
            let i = find(&profile, &addon)?;
            if position == 0 {
                bail!("las posiciones empiezan en 1");
            }
            profile.move_to(i, position - 1);
            print_list(&profile);
        }
        ManageCmd::Enable { addons } => set_enabled(&mut profile, &addons, true)?,
        ManageCmd::Disable { addons } => set_enabled(&mut profile, &addons, false)?,
        ManageCmd::Conflicts { all } => {
            let loaded = LoadedAddons::load(&profile)?;
            print_plan(&loaded, &profile, all)?;
        }
        ManageCmd::Prefer { path, addon } => {
            let i = find(&profile, &addon)?;
            let id = profile.addons[i].id.clone();
            let key = profile.set_override(&path, &id)?;
            println!("{key} → gana {id}");
        }
        ManageCmd::Unprefer { path } => {
            if !profile.clear_override(&path) {
                bail!("no había ninguna decisión para {path}");
            }
            println!("Decisión borrada; vuelve a mandar la prioridad.");
        }
        ManageCmd::Apply => {
            let game = resolve_game(&mut profile, game_arg.as_deref())?;
            let r = apply::apply(&game, &profile)?;
            println!("Empaquetados {} archivos ({}) en {}", r.write.files, human(r.write.bytes), r.mods_dir.display());
            println!(
                "Duplicados idénticos omitidos: {}   Conflictos resueltos: {}",
                r.plan.identical,
                r.plan.conflicts.len()
            );
            if let Some(b) = &r.gameinfo.backup_created {
                println!("Backup de gameinfo.txt: {}", b.display());
            }
            println!("gameinfo.txt: {}", if r.gameinfo.changed { "línea agregada" } else { "ya tenía la línea" });
            warn_plan(&r.plan);
            warn_double(&r.double_loaded, &profile);
            println!("Listo. Abre el juego para usar los mods.");
        }
        ManageCmd::Restore { delete_paks } => {
            let game = resolve_game(&mut profile, game_arg.as_deref())?;
            let r = apply::restore(&game, &profile.mods_folder, delete_paks)?;
            println!("gameinfo.txt: {}", if r.line_removed { "línea quitada" } else { "no tenía la línea" });
            for p in &r.deleted {
                println!("borrado {}", p.display());
            }
            if !r.reenabled.is_empty() {
                println!("menú Complementos: se volvieron a activar {} addons", r.reenabled.len());
            }
            if let Some(e) = &r.addonlist_error {
                println!("aviso: no se pudo reactivar el menú Complementos: {e}");
            }
            println!("El juego quedó sin los mods de l4d2mm.");
        }
    }

    if profile != before {
        profile.save(&path).with_context(|| format!("no se pudo guardar el perfil en {}", path.display()))?;
    }
    Ok(())
}

fn resolve_game(profile: &mut Profile, arg: Option<&Path>) -> Result<GameInstall> {
    let game = if let Some(p) = arg {
        GameInstall::from_root(p)?
    } else if let Some(g) = profile.game_root.as_ref().and_then(|p| GameInstall::from_root(p).ok()) {
        g
    } else {
        GameInstall::detect()?
    };
    profile.game_root = Some(game.root.clone());
    Ok(game)
}

fn find(profile: &Profile, key: &str) -> Result<usize> {
    profile.find(key).with_context(|| format!("no hay ningún addon {key:?} en el perfil (usa `ls`)"))
}

fn set_enabled(profile: &mut Profile, keys: &[String], on: bool) -> Result<()> {
    for key in keys {
        let i = find(profile, key)?;
        profile.addons[i].enabled = on;
    }
    print_list(profile);
    Ok(())
}

/// Archivos .vpk sueltos tal cual; carpetas → sus .vpk (sin entrar en subcarpetas).
fn expand_vpks(paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            let mut found: Vec<PathBuf> = fs::read_dir(p)
                .with_context(|| format!("no se pudo leer {}", p.display()))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|f| f.is_file() && f.extension().is_some_and(|e| e.eq_ignore_ascii_case("vpk")))
                .collect();
            found.sort();
            if found.is_empty() {
                println!("! {}: no tiene archivos .vpk", p.display());
            }
            out.extend(found);
        } else {
            out.push(p.clone());
        }
    }
    Ok(out)
}

fn print_list(profile: &Profile) {
    if profile.addons.is_empty() {
        println!("El perfil está vacío. Agrega addons con `add <archivo.vpk o carpeta>`.");
        return;
    }
    println!(" #  act  {:<14} {:>9}  título", "id", "tamaño");
    for (i, r) in profile.addons.iter().enumerate() {
        println!(
            "{:>2}  [{}]  {:<14} {:>9}  {}",
            i + 1,
            if r.enabled { "x" } else { " " },
            r.id,
            human(r.size),
            r.display_name()
        );
    }
}

fn print_plan(loaded: &LoadedAddons, profile: &Profile, all: bool) -> Result<()> {
    let plan = loaded.plan(profile)?;
    let name = |i: usize| {
        let id = &loaded.ids[i];
        let r = &profile.addons[profile.find(id).unwrap()];
        format!("{} ({})", r.display_name(), id)
    };
    println!(
        "{} archivos en total ({}), {} duplicados idénticos omitidos, {} conflictos.",
        plan.files.len(),
        human(plan.total_size()),
        plan.identical,
        plan.conflicts.len()
    );
    for ((winner, losers), n) in plan.conflict_summary() {
        let losers: Vec<String> = losers.iter().map(|&l| name(l)).collect();
        println!("  {n:>4} archivos: gana {}  /  pierde {}", name(winner), losers.join(", "));
    }
    if all {
        for c in &plan.conflicts {
            let mark = if c.by_override { " (decisión tuya)" } else { "" };
            println!("    {}  → {}{mark}", c.path, loaded.ids[c.winner]);
        }
    }
    warn_plan(&plan);
    Ok(())
}

fn warn_plan(plan: &l4d2mm_core::merge::MergePlan) {
    for p in &plan.mergeable {
        println!("AVISO: {p} es un archivo combinable; solo se usa el de un addon y el otro puede fallar.");
    }
    for g in &plan.split_models {
        println!("AVISO: el modelo {g} quedó con piezas de addons distintos; puede verse mal o crashear.");
    }
    for p in &plan.unused_overrides {
        println!("Nota: la decisión para {p} ya no aplica (no hay conflicto o falta el addon).");
    }
}

fn warn_double(ids: &[String], profile: &Profile) {
    if ids.is_empty() {
        return;
    }
    println!(
        "AVISO: estos addons siguen activos en el menú Complementos del juego y se cargarán dos veces en partidas locales:"
    );
    for id in ids {
        if let Some(i) = profile.find(id) {
            println!("  {} {}", id, profile.addons[i].display_name());
        }
    }
    println!("  Desactívalos en el juego (Complementos) o quítalos del perfil.");
}
