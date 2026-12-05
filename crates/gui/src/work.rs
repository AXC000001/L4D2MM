//! Trabajo pesado en hilos aparte: la ventana nunca se congela.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use l4d2mm_core::addon;
use l4d2mm_core::apply::{self, ApplyReport, ExportReport, RestoreReport, Status};
use l4d2mm_core::merge;
use l4d2mm_core::profile::{AddOutcome, Profile};
use l4d2mm_core::steam::GameInstall;
use l4d2mm_core::vpk::VpkArchive;
use l4d2mm_core::{t, tr};

/// Ejecuta `f` en otro hilo y devuelve por dónde llegará el resultado.
pub fn spawn<T: Send + 'static>(ctx: &eframe::egui::Context, f: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(f());
        ctx.request_repaint();
    });
    rx
}

// ---------------------------------------------------------------- análisis

/// Un archivo en conflicto, con ids de addon (no índices).
#[derive(Clone)]
pub struct ConflictFile {
    pub path: String,
    pub addons: Vec<String>,
    pub winner: String,
    pub by_override: bool,
}

/// Conflictos con el mismo ganador y los mismos perdedores.
#[derive(Clone)]
pub struct ConflictGroup {
    pub winner: String,
    pub losers: Vec<String>,
    pub files: Vec<ConflictFile>,
}

/// Resultado de leer los índices de los addons activos y calcular la fusión.
#[derive(Default)]
pub struct Analysis {
    pub files: usize,
    pub total_size: u64,
    pub identical: usize,
    pub groups: Vec<ConflictGroup>,
    pub conflicts: usize,
    pub mergeable: Vec<String>,
    pub split_models: Vec<String>,
    pub unused_overrides: Vec<String>,
    /// Addons que no se pudieron abrir: id → mensaje.
    pub broken: HashMap<String, String>,
    /// Miniaturas nuevas (id → jpg). `None` = el addon no trae.
    pub thumbs: HashMap<String, Option<Arc<[u8]>>>,
    /// Huella del perfil analizado (para saber si hay cambios sin aplicar).
    pub fingerprint: String,
    /// Conflictos por addon: archivos que gana y que pierde.
    pub per_addon: HashMap<String, ConflictCount>,
}

/// Calcula el análisis. `known_thumbs`: ids cuya miniatura ya está cargada.
pub fn analyze(profile: &Profile, known_thumbs: &[String]) -> Analysis {
    let mut out = Analysis { fingerprint: profile.fingerprint(), ..Default::default() };
    let mut ids = Vec::new();
    let mut archives = Vec::new();
    let mut excluded = Vec::new();
    for r in &profile.addons {
        let need_thumb = !known_thumbs.contains(&r.id);
        if !r.enabled && !need_thumb {
            continue;
        }
        match VpkArchive::open(&r.source) {
            Ok(a) => {
                if need_thumb {
                    let thumb = addon::thumbnail(&a).or_else(|| std::fs::read(r.source.with_extension("jpg")).ok());
                    out.thumbs.insert(r.id.clone(), thumb.map(Arc::from));
                }
                if r.enabled {
                    ids.push(r.id.clone());
                    archives.push(a);
                    excluded.push(&r.excluded);
                }
            }
            Err(e) => {
                out.broken.insert(r.id.clone(), e.to_string());
            }
        }
    }
    let sources: Vec<merge::Source> =
        ids.iter().zip(&archives).zip(&excluded).map(|((id, a), ex)| merge::Source::new(id, a).excluding(ex)).collect();
    let plan = match merge::plan(&sources, &profile.overrides) {
        Ok(p) => p,
        Err(e) => {
            out.broken.insert(t!("(fusión)", "(merge)").into(), e.to_string());
            return out;
        }
    };

    out.files = plan.files.len();
    out.total_size = plan.total_size();
    out.identical = plan.identical;
    out.conflicts = plan.conflicts.len();
    out.mergeable = plan.mergeable.clone();
    out.split_models = plan.split_models.clone();
    out.unused_overrides = plan.unused_overrides.clone();

    let mut groups: Vec<ConflictGroup> = Vec::new();
    for c in &plan.conflicts {
        let winner = ids[c.winner].clone();
        let losers: Vec<String> = c.addons.iter().filter(|&&a| a != c.winner).map(|&a| ids[a].clone()).collect();
        let file = ConflictFile {
            path: c.path.clone(),
            addons: c.addons.iter().map(|&a| ids[a].clone()).collect(),
            winner: winner.clone(),
            by_override: c.by_override,
        };
        match groups.iter_mut().find(|g| g.winner == winner && g.losers == losers) {
            Some(g) => g.files.push(file),
            None => groups.push(ConflictGroup { winner, losers, files: vec![file] }),
        }
    }
    groups.sort_by_key(|g| std::cmp::Reverse(g.files.len()));
    for g in &groups {
        let n = g.files.len();
        out.per_addon.entry(g.winner.clone()).or_default().wins += n;
        for l in &g.losers {
            out.per_addon.entry(l.clone()).or_default().loses += n;
        }
    }
    out.groups = groups;
    out
}

// ---------------------------------------------------------------- estado del juego

pub struct GameState {
    pub game: Result<GameInstall, String>,
    pub status: Option<Result<Status, String>>,
    /// .vpk en addons/ y addons/workshop/ que no están en el perfil.
    pub new_vpks: Vec<PathBuf>,
}

pub fn game_state(profile: &Profile) -> GameState {
    let game = match profile.game_root.as_ref().map(GameInstall::from_root) {
        Some(Ok(g)) => Ok(g),
        _ => GameInstall::detect(),
    }
    .map_err(|e| e.to_string());
    let (status, new_vpks) = match &game {
        Ok(g) => (Some(apply::status(g, profile).map_err(|e| e.to_string())), new_vpks_in_game(g, profile)),
        Err(_) => (None, Vec::new()),
    };
    GameState { game, status, new_vpks }
}

fn new_vpks_in_game(game: &GameInstall, profile: &Profile) -> Vec<PathBuf> {
    // Mismo nombre de archivo = mismo addon (p. ej. el ID del workshop copiado a otra carpeta).
    let file_key = |p: &std::path::Path| p.file_name().map(|f| f.to_string_lossy().to_lowercase());
    let known: Vec<Option<String>> = profile.addons.iter().map(|r| file_key(&r.source)).collect();
    let mut out = Vec::new();
    for dir in [game.addons_dir(), game.workshop_dir()] {
        out.extend(list_vpks(&dir));
    }
    out.retain(|p| !known.contains(&file_key(p)));
    out
}

/// Los `.vpk` de una carpeta (sin entrar en subcarpetas). Ignora los chunks `_000.vpk`.
pub fn list_vpks(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("vpk")))
        .filter(|p| !is_chunk(p))
        .collect();
    v.sort();
    v
}

fn is_chunk(p: &std::path::Path) -> bool {
    p.file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.rsplit_once('_'))
        .is_some_and(|(_, n)| n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit()))
}

// ---------------------------------------------------------------- tareas largas

/// Progreso compartido: hechos, total, archivo actual.
#[derive(Default)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub current: String,
}

pub enum JobResult {
    Added { profile: Profile, messages: Vec<String> },
    Applied(Result<ApplyReport, String>),
    Restored(Result<RestoreReport, String>),
    Exported(Result<ExportReport, String>, PathBuf),
}

pub struct Job {
    pub title: String,
    pub progress: Arc<Mutex<Progress>>,
    pub cancel: Arc<AtomicBool>,
    pub cancellable: bool,
    pub rx: Receiver<JobResult>,
}

impl Job {
    fn start(
        ctx: &eframe::egui::Context,
        title: &str,
        cancellable: bool,
        f: impl FnOnce(&dyn Fn(usize, usize, &str), &AtomicBool) -> JobResult + Send + 'static,
    ) -> Self {
        let progress = Arc::new(Mutex::new(Progress::default()));
        let cancel = Arc::new(AtomicBool::new(false));
        let (p, c, ctx2) = (progress.clone(), cancel.clone(), ctx.clone());
        let rx = spawn(ctx, move || {
            let report = |done: usize, total: usize, path: &str| {
                if let Ok(mut g) = p.lock() {
                    g.done = done;
                    g.total = total;
                    g.current = path.to_string();
                }
                ctx2.request_repaint();
            };
            f(&report, &c)
        });
        Self { title: title.into(), progress, cancel, cancellable, rx }
    }

    pub fn add(ctx: &eframe::egui::Context, mut profile: Profile, paths: Vec<PathBuf>) -> Self {
        Self::start(ctx, t!("Agregando addons", "Adding addons"), false, move |report, _| {
            let mut messages = Vec::new();
            let mut files = Vec::new();
            for p in paths {
                if p.is_dir() {
                    let found = list_vpks(&p);
                    if found.is_empty() {
                        messages.push(tr!("{}: no tiene archivos .vpk", "{}: has no .vpk files", p.display()));
                    }
                    files.extend(found);
                } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("vpk")) {
                    files.push(p);
                } else {
                    messages.push(tr!("{}: no es un archivo .vpk", "{}: is not a .vpk file", p.display()));
                }
            }
            let total = files.len();
            let mut added = 0;
            for (i, f) in files.iter().enumerate() {
                report(i, total, &f.to_string_lossy());
                match profile.add(f) {
                    Ok(AddOutcome::Added(_)) => added += 1,
                    Ok(AddOutcome::AlreadyPresent(id)) => {
                        messages.push(tr!("{id} ya estaba en la lista", "{id} was already in the list"))
                    }
                    Err(e) => messages.push(tr!("No se pudo agregar {}: {e}", "Couldn't add {}: {e}", f.display())),
                }
            }
            if added > 0 {
                let text = if added == 1 {
                    t!("Se agregó 1 addon.", "1 addon was added.").to_string()
                } else {
                    tr!("Se agregaron {added} addons.", "{added} addons were added.")
                };
                messages.insert(0, text);
            }
            JobResult::Added { profile, messages }
        })
    }

    pub fn apply(ctx: &eframe::egui::Context, game: GameInstall, profile: Profile) -> Self {
        Self::start(ctx, t!("Aplicando al juego", "Applying to game"), true, move |report, cancel| {
            JobResult::Applied(apply::apply_with(&game, &profile, report, Some(cancel)).map_err(|e| e.to_string()))
        })
    }

    pub fn restore(ctx: &eframe::egui::Context, game: GameInstall, folder: String, delete: bool) -> Self {
        Self::start(ctx, t!("Restaurando el juego", "Restoring the game"), false, move |_, _| {
            JobResult::Restored(apply::restore(&game, &folder, delete).map_err(|e| e.to_string()))
        })
    }

    pub fn export(ctx: &eframe::egui::Context, profile: Profile, dest: PathBuf) -> Self {
        Self::start(ctx, t!("Exportando a carpeta", "Exporting to folder"), true, move |report, cancel| {
            let r = apply::export(&profile, &dest, report, Some(cancel)).map_err(|e| e.to_string());
            JobResult::Exported(r, dest)
        })
    }
}

// ---------------------------------------------------------------- vistazo rápido a un .vpk

/// Lo que se muestra de un addon antes de agregarlo.
#[derive(Clone, Default)]
pub struct Peek {
    pub title: Option<String>,
    pub author: Option<String>,
    pub files: usize,
    pub size: u64,
    pub thumb: Option<Arc<[u8]>>,
    pub error: Option<String>,
    pub description: Option<String>,
    pub version: Option<String>,
}

/// Lee solo el índice, el addoninfo y la miniatura (dentro del vpk o el .jpg de al lado).
pub fn peek(path: &std::path::Path) -> Peek {
    let side_jpg = || std::fs::read(path.with_extension("jpg")).ok();
    match VpkArchive::open(path) {
        Ok(a) => {
            let info = addon::AddonInfo::from_archive(&a);
            Peek {
                title: info.title,
                author: info.author,
                files: a.entries().len(),
                size: a.total_size(),
                thumb: addon::thumbnail(&a).or_else(side_jpg).map(Arc::from),
                error: None,
                description: info.description,
                version: info.version,
            }
        }
        Err(e) => Peek { thumb: side_jpg().map(Arc::from), error: Some(e.to_string()), ..Default::default() },
    }
}

/// Lee varios .vpk en otro hilo y va mandando `(índice, Peek)` a medida que termina cada uno.
pub fn peek_many(ctx: &eframe::egui::Context, paths: Vec<PathBuf>) -> Receiver<(usize, Peek)> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        for (i, p) in paths.iter().enumerate() {
            if tx.send((i, peek(p))).is_err() {
                return; // se cerró el diálogo
            }
            if i % 8 == 0 {
                ctx.request_repaint();
            }
        }
        ctx.request_repaint();
    });
    rx
}

/// Archivos en conflicto de un addon.
#[derive(Clone, Copy, Default)]
pub struct ConflictCount {
    pub wins: usize,
    pub loses: usize,
}

impl ConflictCount {
    pub fn total(&self) -> usize {
        self.wins + self.loses
    }
}

// ---------------------------------------------------------------- detalles de un addon

pub struct Details {
    pub peek: Peek,
    /// Archivos del addon: ruta y tamaño.
    pub files: Vec<(String, u64)>,
}

pub fn details(path: &std::path::Path) -> Details {
    let peek = peek(path);
    let mut files: Vec<(String, u64)> = VpkArchive::open(path)
        .map(|a| {
            a.entries()
                .iter()
                // Igual que las rutas del plan de fusión (y de las exclusiones).
                .map(|e| {
                    (
                        l4d2mm_core::vpk::normalize_path(&e.path).unwrap_or_else(|_| e.path.to_ascii_lowercase()),
                        e.size(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    Details { peek, files }
}
