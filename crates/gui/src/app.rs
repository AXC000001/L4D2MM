//! La ventana: una sola pantalla con la lista de addons, los conflictos y el botón Aplicar.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};
use l4d2mm_core::i18n::{self, Lang};
use l4d2mm_core::profile::{self, MAIN_PROFILE, Profile};
use l4d2mm_core::steam::GameInstall;
use l4d2mm_core::{t, tr};
use serde::{Deserialize, Serialize};

use crate::sys;
use crate::theme;
use crate::update;
use crate::work::{self, Analysis, GameState, Job, JobResult};

mod details;
mod import;
mod keys;
mod list;
mod preview;
mod settings;
mod share;

/// Archivos que se muestran como máximo dentro de un grupo de conflictos.
const MAX_ROWS: usize = 300;
/// Límites del tamaño de cada parte del pak01 (MB).
const MIN_CHUNK_MB: u64 = 32;
const MAX_CHUNK_MB: u64 = 1024;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Info,
    Warn,
    Error,
}

/// Qué ventanita (diálogo) está abierta.
enum Dialog {
    None,
    NewProfile { name: String, copy: bool },
    DeleteProfile,
    Restore { delete_paks: bool },
    Import(import::ImportDialog),
    ImportShared(share::ImportShared),
}

/// Cambios pedidos desde la interfaz; se aplican al final del cuadro.
enum Action {
    Toggle(usize, bool),
    Move(usize, usize),
    Remove(usize),
    SetOverride(String, String),
    ClearOverride(String),
    ClearAllOverrides,
    AddPaths(Vec<PathBuf>),
    Apply,
    Restore(bool),
    /// F5: volver a leer todo.
    Refresh,
    /// Copiar al portapapeles el código para compartir el perfil.
    ShareCopy,
    /// Guardar el perfil compartible en un archivo.
    ShareSave,
    /// Crear un perfil con lo importado de un amigo: nombre, perfil, addons que fallaron.
    CreateFromShared(String, Box<Profile>, Vec<String>),
    /// Ver un archivo del addon seleccionado en la vista previa (`None` = cerrarla).
    Preview(Option<String>),
    /// Dejar fuera (`true`) o volver a incluir archivos de un addon.
    SetExcluded(String, Vec<String>, bool),
    /// Plegar o desplegar un grupo de la lista.
    ToggleCollapsed(String),
    /// Plegar (`true`) o desplegar todos los grupos.
    SetAllCollapsed(bool),
    /// Abrir la confirmación de Restaurar (Ctrl+R).
    AskRestore,
    Export,
    SwitchProfile(String),
    CreateProfile(String, bool),
    DeleteProfile,
    SetGameRoot(Option<PathBuf>),
    SetAll(bool),
    Reveal(PathBuf),
    OpenUrl(String),
    OpenDir(PathBuf),
    Undo,
    Redo,
    /// Seleccionar un addon (y ver sus detalles), o ninguno.
    Select(Option<String>),
    /// Ver en el panel de conflictos solo los de este addon.
    ShowConflictsOf(String),
    /// Desactivar en el menú Complementos los addons que se cargarían dos veces.
    DisableInGame,
    /// Activar o desactivar varios addons.
    SetEnabled(Vec<String>, bool),
    /// Quitar varios addons de la lista.
    RemoveIds(Vec<String>),
    /// Mover varios addons juntos: el primero queda en la posición dada.
    MoveBlock(Vec<String>, usize),
    /// Poner (o quitar, con `None`) varios addons en un grupo.
    SetGroup(Vec<String>, Option<String>),
    /// Juntar los addons de un grupo.
    JoinGroup(String),
    /// Ordenar toda la lista.
    /// `true` = al revés (Z → A, los más pequeños arriba…).
    Sort(SortBy, bool),
    /// Ctrl+clic (sumar/quitar) o Mayús+clic (rango) en la selección.
    Pick(String, PickMode),
    /// Seleccionar exactamente estos addons.
    SelectIds(Vec<String>),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum PickMode {
    Toggle,
    Range,
}

/// Formas de ordenar la lista con un clic.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum SortBy {
    Name,
    BiggestFirst,
    EnabledFirst,
    ConflictsFirst,
    ByGroup,
}

impl SortBy {
    pub(super) const ALL: [SortBy; 5] =
        [SortBy::Name, SortBy::BiggestFirst, SortBy::EnabledFirst, SortBy::ConflictsFirst, SortBy::ByGroup];

    /// Texto de la opción, normal o al revés.
    pub(super) fn label(self, reversed: bool) -> &'static str {
        match (self, reversed) {
            (SortBy::Name, false) => t!("Por nombre (A → Z)", "By name (A → Z)"),
            (SortBy::Name, true) => t!("Por nombre (Z → A)", "By name (Z → A)"),
            (SortBy::BiggestFirst, false) => t!("Los más grandes arriba", "Largest first"),
            (SortBy::BiggestFirst, true) => t!("Los más pequeños arriba", "Smallest first"),
            (SortBy::EnabledFirst, false) => t!("Activos arriba", "Enabled first"),
            (SortBy::EnabledFirst, true) => t!("Inactivos arriba", "Disabled first"),
            (SortBy::ConflictsFirst, false) => t!("Con conflictos arriba", "With conflicts first"),
            (SortBy::ConflictsFirst, true) => t!("Sin conflictos arriba", "Without conflicts first"),
            (SortBy::ByGroup, false) => t!("Por grupo", "By group"),
            (SortBy::ByGroup, true) => t!("Por grupo (al revés)", "By group (reversed)"),
        }
    }

    /// Por qué esta forma de ordenar no cambiaría nada ahora.
    pub(super) fn why_useless(self) -> &'static str {
        match self {
            SortBy::Name => t!("Todos tienen el mismo nombre", "They all have the same name"),
            SortBy::BiggestFirst => t!("Todos pesan lo mismo", "They're all the same size"),
            SortBy::EnabledFirst => t!(
                "Todos están activos (o todos desactivados): no cambiaría nada",
                "They're all enabled (or all disabled): nothing would change"
            ),
            SortBy::ConflictsFirst => t!(
                "Ningún addon choca con otro (o todos chocan): no cambiaría nada",
                "No addon conflicts with another (or they all do): nothing would change"
            ),
            SortBy::ByGroup => t!(
                "No hay grupos (clic derecho en un addon → Grupo): no cambiaría nada",
                "There are no groups (right-click an addon → Group): nothing would change"
            ),
        }
    }
}

/// Valor por el que se compara un addon al ordenar.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum SortKey {
    Text(String),
    Num(u64),
    /// Posición del grupo; `None` = sin grupo.
    Group(Option<usize>),
}

impl SortKey {
    /// Compara en el sentido pedido. Sin grupo va al final en los dos sentidos.
    fn cmp_dir(&self, other: &Self, reversed: bool) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        if let (SortKey::Group(a), SortKey::Group(b)) = (self, other) {
            return match (a, b) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) if reversed => b.cmp(a),
                (Some(a), Some(b)) => a.cmp(b),
            };
        }
        if reversed { other.cmp(self) } else { self.cmp(other) }
    }
}
impl Action {
    /// Nombre del cambio para Deshacer; `None` si no se puede deshacer.
    fn undo_label(&self) -> Option<&'static str> {
        Some(match self {
            Action::Toggle(..) => "activar/desactivar",
            Action::SetEnabled(..) => "activar/desactivar",
            Action::RemoveIds(..) => "quitar",
            Action::MoveBlock(..) => "mover",
            Action::SetGroup(..) => "grupo",
            Action::JoinGroup(..) => t!("juntar grupo", "regroup"),
            Action::Sort(..) => "ordenar",
            Action::Move(..) => "mover",
            Action::Remove(..) => "quitar",
            Action::SetOverride(..) | Action::ClearOverride(..) | Action::ClearAllOverrides => {
                t!("decisión de conflicto", "conflict choice")
            }
            Action::SetAll(..) => t!("activar/desactivar todos", "enable/disable all"),
            Action::SetExcluded(..) => t!("excluir archivos", "exclude files"),
            _ => return None,
        })
    }
}

/// Lo que la GUI recuerda entre sesiones (aparte de los perfiles).
#[derive(Default, Serialize, Deserialize)]
struct GuiState {
    last_profile: Option<String>,
    /// Tamaño de la interfaz (1.0 = 100 %).
    #[serde(default)]
    ui_scale: Option<f32>,
    /// Alto de la lista de archivos en Detalles.
    #[serde(default)]
    files_height: Option<f32>,
    /// Buscar versión nueva al abrir (`None` = sí).
    #[serde(default)]
    check_updates: Option<bool>,
    /// Idioma elegido ("es" / "en"). `None` = el del sistema (si no es espaÃ±ol, inglÃ©s).
    #[serde(default)]
    language: Option<String>,
}

/// Límites del tamaño de la interfaz.
pub(super) const MIN_SCALE: f32 = 0.7;
pub(super) const MAX_SCALE: f32 = 1.6;
/// Tamaño «Normal»: con el que abre la app la primera vez y al que vuelve Ctrl+0.
pub(super) const DEFAULT_SCALE: f32 = 0.9;

impl GuiState {
    fn path() -> PathBuf {
        Profile::default_path().with_file_name("gui.json")
    }
    fn load() -> Self {
        std::fs::read(Self::path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    fn save(&self) {
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::write(Self::path(), json);
        }
    }
    /// Cambia algo y lo guarda, sin perder lo demás.
    fn update(change: impl FnOnce(&mut Self)) {
        let mut s = Self::load();
        change(&mut s);
        s.save();
    }
}

pub struct App {
    profile_name: String,
    profile: Profile,
    saved: Profile,

    analysis: Option<Analysis>,
    analyzed_for: Option<Profile>,
    analysis_rx: Option<Receiver<Analysis>>,
    thumbs: HashMap<String, Option<Arc<[u8]>>>,

    game: Option<GameState>,
    game_rx: Option<Receiver<GameState>>,
    game_checked: Instant,

    job: Option<Job>,
    notices: Vec<(Kind, String)>,
    dialog: Dialog,
    filter: String,
    /// Fila que se está arrastrando.
    drag: Option<list::Drag>,
    /// Huecos (rectángulos) de las filas en el cuadro anterior, para saber dónde se suelta.
    slots: Vec<egui::Rect>,

    history: History,
    /// Addon seleccionado (id): se ve en Detalles y responde al teclado.
    selected: Option<String>,
    scroll_to_selected: bool,
    /// Selección múltiple (Ctrl/Mayús+clic). Vacía si hay uno solo o ninguno.
    picked: std::collections::BTreeSet<String>,
    /// Punto de partida de Mayús+clic.
    anchor: Option<String>,
    right_tab: RightTab,
    /// Mostrar solo los conflictos de este addon.
    conflict_filter: Option<String>,
    only_conflicts: bool,
    details: Option<(String, DetailsState)>,
    details_filter: String,
    /// Tamaño de la interfaz ya guardado en gui.json.
    saved_scale: f32,
    /// Valor del deslizador mientras se arrastra (se aplica al soltar).
    scale_draft: Option<f32>,
    /// Alto de la lista de archivos en Detalles (se cambia arrastrando su borde de abajo).
    files_height: f32,
    /// Archivo abierto en la vista previa de Detalles.
    preview: Option<preview::Preview>,
    /// Buscar versión nueva al abrir.
    check_updates: bool,
    update_rx: Option<Receiver<Result<Option<update::NewVersion>, String>>>,
    /// Resultado de la última búsqueda de versión nueva.
    update: Option<Result<Option<update::NewVersion>, String>>,
}

#[derive(Clone, Copy, PartialEq)]
enum RightTab {
    Conflicts,
    Details,
    Settings,
}

enum DetailsState {
    Loading(Receiver<work::Details>),
    Ready(work::Details),
}

/// Lo que se puede deshacer: la lista y las decisiones (no la configuración).
#[derive(Clone, PartialEq)]
struct Snapshot {
    addons: Vec<profile::AddonRecord>,
    overrides: std::collections::BTreeMap<String, String>,
}

#[derive(Default)]
struct History {
    undo: Vec<(String, Snapshot)>,
    redo: Vec<(String, Snapshot)>,
}

const MAX_HISTORY: usize = 100;

impl App {
    fn snapshot(&self) -> Snapshot {
        Snapshot { addons: self.profile.addons.clone(), overrides: self.profile.overrides.clone() }
    }

    fn restore_snapshot(&mut self, s: Snapshot) {
        self.profile.addons = s.addons;
        self.profile.overrides = s.overrides;
        self.prune_selection();
    }

    /// Guarda el estado anterior a un cambio, si de verdad cambió algo.
    fn record(&mut self, label: &str, before: Snapshot) {
        if before != self.snapshot() {
            self.history.undo.push((label.to_string(), before));
            if self.history.undo.len() > MAX_HISTORY {
                self.history.undo.remove(0);
            }
            self.history.redo.clear();
        }
    }

    fn undo(&mut self) {
        if let Some((label, prev)) = self.history.undo.pop() {
            let now = self.snapshot();
            self.history.redo.push((label, now));
            self.restore_snapshot(prev);
        }
    }

    fn redo(&mut self) {
        if let Some((label, next)) = self.history.redo.pop() {
            let now = self.snapshot();
            self.history.undo.push((label, now));
            self.restore_snapshot(next);
        }
    }
}

impl App {
    /// Clave de orden de cada addon (misma posición que `profile.addons`).
    fn sort_keys(&self, by: SortBy) -> Vec<SortKey> {
        let conflicts: std::collections::HashSet<&String> =
            self.analysis.iter().flat_map(|a| a.per_addon.keys()).collect();
        let groups = self.profile.groups();
        self.profile
            .addons
            .iter()
            .map(|r| match by {
                SortBy::Name => SortKey::Text(r.display_name().to_lowercase()),
                SortBy::BiggestFirst => SortKey::Num(u64::MAX - r.size),
                SortBy::EnabledFirst => SortKey::Num(u64::from(!r.enabled)),
                SortBy::ConflictsFirst => SortKey::Num(u64::from(!conflicts.contains(&r.id))),
                // Los que no tienen grupo siempre al final, también al revés.
                SortBy::ByGroup => SortKey::Group(r.group.as_ref().and_then(|g| groups.iter().position(|x| x == g))),
            })
            .collect()
    }

    /// ¿Ordenar así cambiaría algo? No, si todos empatan (todos activos, ninguno en un grupo…).
    pub(super) fn sort_matters(&self, by: SortBy) -> bool {
        let keys = self.sort_keys(by);
        !keys.windows(2).all(|w| w[0] == w[1])
    }

    /// ¿La lista ya está ordenada así? `Some(false)` = normal, `Some(true)` = al revés.
    pub(super) fn sorted_as(&self, by: SortBy) -> Option<bool> {
        let keys = self.sort_keys(by);
        if keys.windows(2).all(|w| w[0] == w[1]) {
            return None; // todo empata: ningún orden se nota
        }
        let ok = |rev: bool| keys.windows(2).all(|w| w[0].cmp_dir(&w[1], rev) != std::cmp::Ordering::Greater);
        if ok(false) {
            Some(false)
        } else if ok(true) {
            Some(true)
        } else {
            None
        }
    }

    /// Ordena toda la lista. Es estable: los empates conservan su orden de antes.
    fn sort(&mut self, by: SortBy, reversed: bool) {
        let keys = self.sort_keys(by);
        let mut idx: Vec<usize> = (0..keys.len()).collect();
        idx.sort_by(|&a, &b| keys[a].cmp_dir(&keys[b], reversed));
        let mut old: Vec<Option<profile::AddonRecord>> = self.profile.addons.drain(..).map(Some).collect();
        self.profile.addons = idx.into_iter().map(|i| old[i].take().unwrap()).collect();
        self.scroll_to_selected = true;
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx);
        let state = GuiState::load();
        // L4D2MM_LANG=en|es fuerza el idioma (para probar sin cambiar lo guardado).
        let lang = std::env::var("L4D2MM_LANG").ok().or(state.language.clone());
        i18n::set(lang.as_deref().map_or_else(system_lang, Lang::from_code));
        let z = state.ui_scale.unwrap_or(DEFAULT_SCALE);
        cc.egui_ctx.set_zoom_factor(z.clamp(MIN_SCALE, MAX_SCALE));
        let name =
            state.last_profile.filter(|n| Profile::list().contains(n)).unwrap_or_else(|| MAIN_PROFILE.to_string());
        let mut app = Self::blank(Profile::default());
        app.saved_scale = cc.egui_ctx.zoom_factor();
        app.check_updates = state.check_updates.unwrap_or(true);
        if app.check_updates {
            app.start_update_check(&cc.egui_ctx);
        }
        if let Some(h) = state.files_height {
            app.files_height = h.clamp(details::FILES_MIN_H, details::FILES_MAX_H);
        }
        app.switch_profile(&name, &cc.egui_ctx);
        app
    }

    /// App sin perfil cargado (se usa al iniciar y en los tests).
    fn blank(profile: Profile) -> Self {
        Self {
            profile_name: String::new(),
            saved: Profile::default(),
            profile,
            analysis: None,
            analyzed_for: None,
            analysis_rx: None,
            thumbs: HashMap::new(),
            game: None,
            game_rx: None,
            game_checked: Instant::now(),
            job: None,
            notices: Vec::new(),
            dialog: Dialog::None,
            filter: String::new(),
            drag: None,
            slots: Vec::new(),
            history: History::default(),
            selected: None,
            scroll_to_selected: false,
            picked: Default::default(),
            anchor: None,
            right_tab: RightTab::Conflicts,
            conflict_filter: None,
            only_conflicts: false,
            details: None,
            details_filter: String::new(),
            saved_scale: 1.0,
            scale_draft: None,
            files_height: details::FILES_DEFAULT_H,
            preview: None,
            check_updates: false,
            update_rx: None,
            update: None,
        }
    }

    fn notice(&mut self, kind: Kind, text: impl Into<String>) {
        let text = text.into();
        let level = match kind {
            Kind::Info => "INFO",
            Kind::Warn => "AVISO",
            Kind::Error => "ERROR",
        };
        crate::log::write(level, &text);
        self.notices.push((kind, text));
    }

    fn display_name(&self, id: &str) -> String {
        self.profile
            .find(id)
            .map(|i| self.profile.addons[i].display_name().to_string())
            .unwrap_or_else(|| id.to_string())
    }

    fn installed_game(&self) -> Option<GameInstall> {
        self.game.as_ref().and_then(|g| g.game.as_ref().ok()).cloned()
    }

    fn switch_profile(&mut self, name: &str, ctx: &egui::Context) {
        let path = Profile::path_for(name);
        match Profile::load(&path) {
            Ok(p) => {
                self.profile = p.clone();
                self.saved = p;
                self.profile_name = name.to_string();
                self.history = History::default();
                self.selected = None;
                self.picked.clear();
                self.anchor = None;
                self.details = None;
                self.conflict_filter = None;
                self.analysis = None;
                self.analyzed_for = None;
                GuiState::update(|s| s.last_profile = Some(name.to_string()));
                self.refresh_game(ctx);
            }
            Err(e) => self.notice(
                Kind::Error,
                tr!("No se pudo abrir el perfil {name}: {e}", "Couldn't open the profile {name}: {e}"),
            ),
        }
    }

    fn game_running(&self) -> bool {
        self.game.as_ref().and_then(|g| g.status.as_ref()).and_then(|s| s.as_ref().ok()).is_some_and(|s| s.running)
    }

    fn active_count(&self) -> usize {
        self.profile.addons.iter().filter(|r| r.enabled).count()
    }

    /// ¿Hay addons activos que no se pueden abrir?
    fn broken_active(&self) -> bool {
        self.analysis
            .as_ref()
            .is_some_and(|a| self.profile.addons.iter().any(|r| r.enabled && a.broken.contains_key(&r.id)))
    }

    /// Lo mismo que habilita el botón "Aplicar al juego" (también para Ctrl+D).
    pub(super) fn can_apply(&self) -> bool {
        self.job.is_none()
            && !self.game_running()
            && self.active_count() > 0
            && !self.broken_active()
            && self.installed_game().is_some()
    }

    /// Lo mismo que habilita "Restaurar vanilla" (también para Ctrl+R).
    pub(super) fn can_restore(&self) -> bool {
        self.job.is_none() && !self.game_running() && self.installed_game().is_some()
    }

    /// F5: volver a leer los addons y el estado del juego.
    fn refresh_all(&mut self, ctx: &egui::Context) {
        self.analyzed_for = None;
        self.thumbs.clear();
        self.details = None;
        let tab = self.right_tab;
        self.focus(self.selected.clone(), ctx);
        self.right_tab = tab;
        self.refresh_game(ctx);
        self.notice(
            Kind::Info,
            t!("Se volvieron a leer los addons y el estado del juego.", "The addons and the game state were reloaded."),
        );
    }

    /// Pregunta a GitHub (en otro hilo) si hay una versión más nueva.
    pub(super) fn start_update_check(&mut self, ctx: &egui::Context) {
        if self.update_rx.is_none() {
            self.update_rx = Some(work::spawn(ctx, update::check));
        }
    }

    pub(super) fn set_language(&mut self, lang: Lang) {
        i18n::set(lang);
        GuiState::update(|s| s.language = Some(lang.code().to_string()));
    }

    pub(super) fn set_check_updates(&mut self, on: bool) {
        self.check_updates = on;
        GuiState::update(|s| s.check_updates = Some(on));
    }

    fn refresh_game(&mut self, ctx: &egui::Context) {
        if self.game_rx.is_none() {
            let p = self.profile.clone();
            self.game_rx = Some(work::spawn(ctx, move || work::game_state(&p)));
            self.game_checked = Instant::now();
        }
    }

    /// Recoge resultados de los hilos y lanza los que hagan falta.
    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.update_rx
            && let Ok(r) = rx.try_recv()
        {
            self.update = Some(r);
            self.update_rx = None;
        }
        // Guardar el perfil si cambió.
        if self.profile != self.saved {
            match self.profile.save(&Profile::path_for(&self.profile_name)) {
                Ok(()) => self.saved = self.profile.clone(),
                Err(e) => {
                    self.notice(
                        Kind::Error,
                        tr!("No se pudo guardar el perfil: {e}", "Couldn't save the profile: {e}"),
                    );
                    self.saved = self.profile.clone();
                }
            }
        }

        if let Some(rx) = &self.analysis_rx
            && let Ok(a) = rx.try_recv()
        {
            for (id, t) in &a.thumbs {
                self.thumbs.insert(id.clone(), t.clone());
            }
            self.analysis = Some(a);
            self.analysis_rx = None;
        }
        // Plegar un grupo no cambia el pak01: no hace falta volver a analizar.
        let mut key = self.profile.clone();
        key.collapsed.clear();
        if self.analysis_rx.is_none() && self.analyzed_for.as_ref() != Some(&key) {
            let p = key;
            let known: Vec<String> = self.thumbs.keys().cloned().collect();
            self.analyzed_for = Some(p.clone());
            self.analysis_rx = Some(work::spawn(ctx, move || work::analyze(&p, &known)));
        }

        if let Some(rx) = &self.game_rx
            && let Ok(g) = rx.try_recv()
        {
            if let (Ok(game), None) = (&g.game, &self.profile.game_root) {
                self.profile.game_root = Some(game.root.clone());
            }
            self.game = Some(g);
            self.game_rx = None;
        }
        if self.game_checked.elapsed() > Duration::from_secs(4) {
            self.refresh_game(ctx);
        }
        ctx.request_repaint_after(Duration::from_secs(4));

        if let Some(job) = &self.job
            && let Ok(result) = job.rx.try_recv()
        {
            self.job = None;
            self.finish_job(result, ctx);
        }
    }

    fn finish_job(&mut self, result: JobResult, ctx: &egui::Context) {
        match result {
            JobResult::Added { profile, messages } => {
                let before = self.snapshot();
                self.profile = profile;
                self.record(t!("agregar addons", "add addons"), before);
                for m in messages {
                    let kind =
                        if m.starts_with("No se pudo") || m.starts_with("Couldn't") { Kind::Error } else { Kind::Info };
                    self.notice(kind, m);
                }
            }
            JobResult::Applied(Ok(r)) => {
                self.notice(
                    Kind::Info,
                    tr!(
                        "¡Listo! {} archivos ({}) en {}. gameinfo.txt: {}. Abre el juego para usar los mods.",
                        "Done! {} files ({}) in {}. gameinfo.txt: {}. Open the game to use the mods.",
                        r.write.files,
                        human(r.write.bytes),
                        r.mods_dir.display(),
                        if r.gameinfo.changed {
                            t!("línea agregada", "line added")
                        } else {
                            t!("ya tenía la línea", "already had the line")
                        }
                    ),
                );
                if let Some(b) = &r.gameinfo.backup_created {
                    self.notice(
                        Kind::Info,
                        tr!("Copia de seguridad de gameinfo.txt: {}", "gameinfo.txt backup: {}", b.display()),
                    );
                }
                if !r.write.crc_mismatches.is_empty() {
                    self.notice(
                        Kind::Warn,
                        tr!(
                            "{} archivos no coincidían con su CRC32 (addon dañado?).",
                            "{} files didn't match their CRC32 (damaged addon?).",
                            r.write.crc_mismatches.len()
                        ),
                    );
                }
            }
            JobResult::Applied(Err(e)) => self.notice(Kind::Error, tr!("No se aplicó: {e}", "Not applied: {e}")),
            JobResult::Restored(Ok(r)) => {
                let mut t =
                    String::from(t!("El juego quedó sin los mods de l4d2mm", "The game no longer has the l4d2mm mods"));
                if r.deleted.is_empty() {
                    t.push('.');
                } else {
                    t.push_str(&tr!(
                        " y se borraron {} archivos del pak01.",
                        " and {} pak01 files were deleted.",
                        r.deleted.len()
                    ));
                }
                if !r.reenabled.is_empty() {
                    t.push_str(&tr!(
                        " Se volvieron a activar {} addons en el menú Complementos, como los tenías.",
                        " {} addons were re-enabled in the Add-ons menu, the way you had them.",
                        r.reenabled.len()
                    ));
                }
                self.notice(Kind::Info, t);
                if let Some(e) = r.addonlist_error {
                    self.notice(
                        Kind::Error,
                        tr!(
                            "No se pudo reactivar el menú Complementos: {e}",
                            "Couldn't re-enable the Add-ons menu: {e}"
                        ),
                    );
                }
            }
            JobResult::Restored(Err(e)) => self.notice(Kind::Error, tr!("No se restauró: {e}", "Not restored: {e}")),
            JobResult::Exported(Ok(r), dest) => self.notice(
                Kind::Info,
                tr!(
                    "Exportados {} archivos ({}) a {}",
                    "Exported {} files ({}) to {}",
                    r.files,
                    human(r.bytes),
                    dest.display()
                ),
            ),
            JobResult::Exported(Err(e), _) => self.notice(Kind::Error, tr!("No se exportó: {e}", "Not exported: {e}")),
        }
        self.refresh_game(ctx);
    }

    fn run(&mut self, action: Action, ctx: &egui::Context) {
        match action.undo_label() {
            Some(label) => {
                let before = self.snapshot();
                self.run_inner(action, ctx);
                self.record(label, before);
            }
            None => self.run_inner(action, ctx),
        }
    }

    /// Posición exacta de un id en la lista (sin aceptar números de posición como `find`).
    fn pos(&self, id: &str) -> Option<usize> {
        self.profile.addons.iter().position(|r| r.id == id)
    }

    fn is_selected(&self, id: &str) -> bool {
        self.selected.as_deref() == Some(id) || self.picked.contains(id)
    }

    /// Ids seleccionados, en el orden de la lista.
    fn selection_ids(&self) -> Vec<String> {
        self.profile.addons.iter().filter(|r| self.is_selected(&r.id)).map(|r| r.id.clone()).collect()
    }

    /// Olvidar de la selección los addons que ya no están.
    fn prune_selection(&mut self) {
        let ids: std::collections::HashSet<String> = self.profile.addons.iter().map(|r| r.id.clone()).collect();
        self.picked.retain(|id| ids.contains(id));
        if self.picked.len() < 2 {
            self.picked.clear();
        }
        if self.selected.as_ref().is_some_and(|id| !ids.contains(id)) {
            self.selected = self.picked.iter().next().cloned();
        }
        if self.anchor.as_ref().is_some_and(|id| !ids.contains(id)) {
            self.anchor = None;
        }
    }

    /// Selección normal: solo este addon (o ninguno).
    fn select(&mut self, id: Option<String>, ctx: &egui::Context) {
        self.picked.clear();
        self.anchor = id.clone();
        self.focus(id, ctx);
    }

    /// Selección múltiple: Ctrl+clic suma o quita, Mayús+clic elige el rango desde el ancla.
    fn pick(&mut self, id: String, mode: PickMode, ctx: &egui::Context) {
        let Some(at) = self.pos(&id) else { return };
        let mut set: std::collections::BTreeSet<String> = self.selection_ids().into_iter().collect();
        match mode {
            PickMode::Toggle => {
                if !set.remove(&id) {
                    set.insert(id.clone());
                }
                self.anchor = Some(id.clone());
            }
            PickMode::Range => {
                let from = self.anchor.as_deref().and_then(|a| self.pos(a)).unwrap_or(at);
                let (a, b) = (from.min(at), from.max(at));
                set = self.profile.addons[a..=b].iter().map(|r| r.id.clone()).collect();
                if self.anchor.is_none() {
                    self.anchor = Some(id.clone());
                }
            }
        }
        self.set_selection(set, Some(id), ctx);
    }

    /// Deja seleccionados `set`; el foco (Detalles) va a `focus` si está, o al primero.
    fn set_selection(&mut self, set: std::collections::BTreeSet<String>, focus: Option<String>, ctx: &egui::Context) {
        let focus = focus
            .filter(|f| set.contains(f))
            .or_else(|| self.profile.addons.iter().find(|r| set.contains(&r.id)).map(|r| r.id.clone()));
        self.picked = if set.len() > 1 { set } else { Default::default() };
        self.focus(focus, ctx);
    }

    /// El addon que se ve en Detalles y que mueve el teclado.
    fn focus(&mut self, id: Option<String>, ctx: &egui::Context) {
        self.selected = id.clone();
        if self.preview.as_ref().is_some_and(|p| Some(&p.addon) != id.as_ref()) {
            self.preview = None;
        }
        let Some(id) = id else { return };
        self.right_tab = RightTab::Details;
        if self.details.as_ref().is_some_and(|(d, _)| *d == id) {
            return;
        }
        if let Some(i) = self.pos(&id) {
            let path = self.profile.addons[i].source.clone();
            self.details_filter.clear();
            self.details = Some((id, DetailsState::Loading(work::spawn(ctx, move || work::details(&path)))));
        }
    }

    fn run_inner(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::Refresh => self.refresh_all(ctx),
            Action::ShareCopy | Action::ShareSave => {
                let (shared, skipped) = l4d2mm_core::share::SharedProfile::from_profile(&self.profile);
                if shared.addons.is_empty() {
                    self.notice(
                        Kind::Error,
                        t!(
                            "No hay addons del Steam Workshop en este perfil: solo esos se pueden compartir.",
                            "There are no Steam Workshop addons in this profile: only those can be shared."
                        ),
                    );
                    return;
                }
                let mut t = if matches!(action, Action::ShareCopy) {
                    ctx.copy_text(shared.to_code());
                    tr!(
                        "Se copió el código del perfil ({} addons). Pégalo en un chat; tu amigo lo importa en Compartir → Importar.",
                        "The profile code was copied ({} addons). Paste it in a chat; your friend imports it in Share → Import.",
                        shared.addons.len()
                    )
                } else {
                    let Some(path) = rfd::FileDialog::new()
                        .set_title(t!("Guardar perfil para compartir", "Save profile to share"))
                        .add_filter(t!("Perfil compartido", "Shared profile"), &["json"])
                        .set_file_name(format!("{}.l4d2mm.json", self.profile_name))
                        .save_file()
                    else {
                        return;
                    };
                    match std::fs::write(&path, shared.to_json()) {
                        Ok(()) => {
                            tr!(
                                "Se guardó el perfil ({} addons) en {}.",
                                "The profile ({} addons) was saved to {}.",
                                shared.addons.len(),
                                path.display()
                            )
                        }
                        Err(e) => {
                            self.notice(Kind::Error, tr!("No se pudo guardar: {e}", "Couldn't save: {e}"));
                            return;
                        }
                    }
                };
                if !skipped.is_empty() {
                    t.push_str(&tr!(
                        " No van {} que no son del Workshop: {}.",
                        " {} that aren't from the Workshop are left out: {}.",
                        skipped.len(),
                        skipped.join(", ")
                    ));
                }
                self.notice(Kind::Info, t);
            }
            Action::CreateFromShared(name, p, failed) => {
                let path = Profile::path_for(&name);
                if path.exists() {
                    self.notice(
                        Kind::Error,
                        tr!("Ya existe un perfil llamado {name}", "A profile named {name} already exists"),
                    );
                    return;
                }
                let n = p.addons.len();
                match p.save(&path) {
                    Ok(()) => {
                        self.switch_profile(&name, ctx);
                        self.notice(
                            Kind::Info,
                            tr!("Perfil «{name}» creado con {n} addons.", "Profile “{name}” created with {n} addons."),
                        );
                        for f in failed {
                            self.notice(Kind::Error, tr!("No se pudo agregar {f}", "Couldn't add {f}"));
                        }
                    }
                    Err(e) => self.notice(
                        Kind::Error,
                        tr!("No se pudo crear el perfil: {e}", "Couldn't create the profile: {e}"),
                    ),
                }
            }
            Action::Preview(path) => {
                self.preview = path.and_then(|p| {
                    let id = self.selected.clone()?;
                    let source = self.profile.addons[self.pos(&id)?].source.clone();
                    Some(preview::Preview::start(ctx, id, source, p))
                });
            }
            Action::SetExcluded(id, paths, exclude) => {
                if let Some(i) = self.pos(&id) {
                    let set = &mut self.profile.addons[i].excluded;
                    for p in paths {
                        if exclude {
                            set.insert(p);
                        } else {
                            set.remove(&p);
                        }
                    }
                }
            }
            Action::ToggleCollapsed(g) => {
                if !self.profile.collapsed.remove(&g) {
                    self.profile.collapsed.insert(g);
                }
            }
            Action::SetAllCollapsed(fold) => {
                self.profile.collapsed =
                    if fold { self.profile.groups().into_iter().collect() } else { Default::default() };
            }
            Action::AskRestore => {
                if self.can_restore() && matches!(self.dialog, Dialog::None) {
                    self.dialog = Dialog::Restore { delete_paks: false };
                }
            }
            Action::Undo => self.undo(),
            Action::Redo => self.redo(),
            Action::Select(id) => self.select(id, ctx),
            Action::ShowConflictsOf(id) => {
                self.conflict_filter = Some(id);
                self.right_tab = RightTab::Conflicts;
            }
            Action::DisableInGame => {
                let (Some(g), Some(s)) = (
                    self.installed_game(),
                    self.game.as_ref().and_then(|g| g.status.as_ref()).and_then(|s| s.as_ref().ok()),
                ) else {
                    return;
                };
                let files: Vec<String> = s
                    .double_loaded
                    .iter()
                    .filter_map(|id| self.pos(id))
                    .filter_map(|i| self.profile.addons[i].source.file_name())
                    .map(|f| f.to_string_lossy().to_ascii_lowercase())
                    .collect();
                match l4d2mm_core::addonlist::disable(&g, &files) {
                    Ok(r) => {
                        let mut t = tr!(
                            "Se desactivaron {} addons en el menú Complementos del juego (ahora solo se cargan desde el pak01).",
                            "{} addons were disabled in the game's Add-ons menu (now they only load from the pak01).",
                            r.changed.len()
                        );
                        if let Some(b) = r.backup_created {
                            t.push_str(&tr!(" Copia de seguridad: {}", " Backup: {}", b.display()));
                        }
                        self.notice(Kind::Info, t);
                    }
                    Err(e) => self.notice(
                        Kind::Error,
                        tr!("No se pudo cambiar addonlist.txt: {e}", "Couldn't change addonlist.txt: {e}"),
                    ),
                }
                self.refresh_game(ctx);
            }
            Action::Toggle(i, on) => self.profile.addons[i].enabled = on,
            Action::Move(from, to) => self.profile.move_to(from, to),
            Action::Remove(i) => {
                let r = self.profile.remove(i);
                self.notice(
                    Kind::Info,
                    tr!(
                        "Se quitó {} de la lista (el .vpk no se borró). Ctrl+Z para deshacer.",
                        "{} was removed from the list (the .vpk was not deleted). Ctrl+Z to undo.",
                        r.display_name()
                    ),
                );
                if self.selected.as_deref() == Some(r.id.as_str()) {
                    self.selected = None;
                }
                self.prune_selection();
            }
            Action::SetEnabled(ids, on) => {
                for r in self.profile.addons.iter_mut().filter(|r| ids.contains(&r.id)) {
                    r.enabled = on;
                }
            }
            Action::RemoveIds(ids) => {
                let before = self.profile.addons.len();
                while let Some(i) = self.profile.addons.iter().position(|r| ids.contains(&r.id)) {
                    self.profile.remove(i);
                }
                let n = before - self.profile.addons.len();
                self.notice(
                    Kind::Info,
                    tr!(
                        "Se quitaron {n} addons de la lista (los .vpk no se borraron). Ctrl+Z para deshacer.",
                        "{n} addons were removed from the list (the .vpk files were not deleted). Ctrl+Z to undo."
                    ),
                );
                self.prune_selection();
            }
            Action::MoveBlock(ids, to) => {
                self.profile.move_block(&ids, to);
                self.scroll_to_selected = true;
            }
            Action::SetGroup(ids, group) => {
                let group = group.map(|g| g.trim().to_string()).filter(|g| !g.is_empty());
                for r in self.profile.addons.iter_mut().filter(|r| ids.contains(&r.id)) {
                    r.group = group.clone();
                }
                // Que el grupo quede junto, en el lugar de su primer addon.
                if let Some(g) = &group {
                    self.profile.join_group(g);
                }
            }
            Action::JoinGroup(g) => self.profile.join_group(&g),
            Action::Sort(by, reversed) => self.sort(by, reversed),
            Action::Pick(id, mode) => self.pick(id, mode, ctx),
            Action::SelectIds(ids) => {
                let focus = ids.first().cloned();
                self.anchor = focus.clone();
                self.set_selection(ids.into_iter().collect(), focus, ctx);
            }
            Action::SetOverride(path, id) => {
                let _ = self.profile.set_override(&path, &id);
            }
            Action::ClearOverride(path) => {
                self.profile.clear_override(&path);
            }
            Action::ClearAllOverrides => self.profile.overrides.clear(),
            Action::AddPaths(paths) => {
                if self.job.is_none() && !paths.is_empty() {
                    self.job = Some(Job::add(ctx, self.profile.clone(), paths));
                }
            }
            Action::Apply => {
                if let Some(g) = self.installed_game() {
                    self.job = Some(Job::apply(ctx, g, self.profile.clone()));
                }
            }
            Action::Restore(delete) => {
                if let Some(g) = self.installed_game() {
                    self.job = Some(Job::restore(ctx, g, self.profile.mods_folder.clone(), delete));
                }
            }
            Action::Export => {
                if let Some(dest) = rfd::FileDialog::new()
                    .set_title(t!("Elige una carpeta VACÍA para exportar", "Choose an EMPTY folder to export to"))
                    .pick_folder()
                {
                    self.job = Some(Job::export(ctx, self.profile.clone(), dest));
                }
            }
            Action::SwitchProfile(name) => self.switch_profile(&name, ctx),
            Action::CreateProfile(name, copy) => {
                let path = Profile::path_for(&name);
                if path.exists() {
                    self.notice(
                        Kind::Error,
                        tr!("Ya existe un perfil llamado {name}", "A profile named {name} already exists"),
                    );
                    return;
                }
                let mut p = if copy { self.profile.clone() } else { Profile::default() };
                if !copy {
                    p.game_root = self.profile.game_root.clone();
                }
                match p.save(&path) {
                    Ok(()) => self.switch_profile(&name, ctx),
                    Err(e) => self.notice(
                        Kind::Error,
                        tr!("No se pudo crear el perfil: {e}", "Couldn't create the profile: {e}"),
                    ),
                }
            }
            Action::DeleteProfile => {
                if self.profile_name != MAIN_PROFILE {
                    let old = self.profile_name.clone();
                    match std::fs::remove_file(Profile::path_for(&old)) {
                        Ok(()) => {
                            self.saved = self.profile.clone(); // no volver a guardarlo
                            self.switch_profile(MAIN_PROFILE, ctx);
                            self.notice(Kind::Info, tr!("Perfil {old} borrado.", "Profile {old} deleted."));
                        }
                        Err(e) => self.notice(
                            Kind::Error,
                            tr!("No se pudo borrar el perfil: {e}", "Couldn't delete the profile: {e}"),
                        ),
                    }
                }
            }
            Action::SetAll(on) => self.profile.addons.iter_mut().for_each(|r| r.enabled = on),
            Action::Reveal(path) => {
                if let Err(e) = sys::reveal(&path) {
                    self.notice(Kind::Error, tr!("No se pudo abrir la carpeta: {e}", "Couldn't open the folder: {e}"));
                }
            }
            Action::OpenDir(dir) => {
                if let Err(e) = sys::open_dir(&dir) {
                    self.notice(Kind::Error, tr!("No se pudo abrir la carpeta: {e}", "Couldn't open the folder: {e}"));
                }
            }
            Action::OpenUrl(url) => {
                if let Err(e) = sys::open_url(&url) {
                    self.notice(Kind::Error, tr!("No se pudo abrir {url}: {e}", "Couldn't open {url}: {e}"));
                }
            }
            Action::SetGameRoot(root) => {
                match root {
                    None => self.profile.game_root = None,
                    Some(p) => match GameInstall::from_root(&p) {
                        Ok(g) => self.profile.game_root = Some(g.root),
                        Err(e) => {
                            self.notice(Kind::Error, e.to_string());
                            return;
                        }
                    },
                }
                self.game = None;
                self.game_rx = None;
                self.refresh_game(ctx);
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        self.poll(ctx);
        // Ctrl +/- o el deslizador cambiaron el tamaño: recordarlo.
        let scale = ctx.zoom_factor();
        if (scale - self.saved_scale).abs() > 0.001 {
            self.saved_scale = scale;
            GuiState::update(|s| s.ui_scale = Some(scale));
        }
        debug_screenshot(ctx);
        self.debug_open_dialog(ctx);
        let mut actions = Vec::new();
        let busy = self.job.is_some();
        if let Some((_, DetailsState::Loading(rx))) = &self.details
            && let Ok(d) = rx.try_recv()
            && let Some((_, state)) = &mut self.details
        {
            *state = DetailsState::Ready(d);
        }
        if !busy && matches!(self.dialog, Dialog::None) {
            self.keyboard(ctx, &mut actions);
        }

        // Archivos soltados sobre la ventana.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            actions.push(Action::AddPaths(dropped));
        }

        egui::Panel::top("top").frame(theme::bar_frame()).show(ui, |ui| {
            ui.add_enabled_ui(!busy, |ui| self.top_bar(ui, &mut actions));
        });

        egui::Panel::bottom("bottom").frame(theme::bar_frame()).show(ui, |ui| {
            self.bottom_bar(ui, &mut actions);
        });

        egui::Panel::right("conflicts")
            .resizable(true)
            .default_size(440.0)
            .min_size(340.0)
            // Nunca más de la mitad de la ventana: la lista de addons siempre se ve.
            .max_size((ctx.content_rect().width() * 0.5).max(340.0))
            .frame(theme::panel_frame(theme::BG))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let n = self.analysis.as_ref().map_or(0, |a| a.conflicts);
                    let conflicts = if n > 0 {
                        tr!("Conflictos ({n})", "Conflicts ({n})")
                    } else {
                        t!("Conflictos", "Conflicts").into()
                    };
                    for (tab, label) in [
                        (RightTab::Conflicts, conflicts),
                        (RightTab::Details, t!("Detalles", "Details").into()),
                        (RightTab::Settings, t!("Configuración", "Settings").into()),
                    ] {
                        if theme::tab(ui, self.right_tab == tab, label).clicked() {
                            self.right_tab = tab;
                        }
                    }
                });
                ui.separator();
                ui.add_enabled_ui(!busy, |ui| match self.right_tab {
                    RightTab::Conflicts => self.conflicts_panel(ui, &mut actions),
                    RightTab::Details => self.details_panel(ui, &mut actions),
                    RightTab::Settings => self.settings_panel(ui, &mut actions),
                });
            });

        egui::CentralPanel::default().frame(theme::panel_frame(theme::BG)).show(ui, |ui| {
            self.notices_ui(ui);
            ui.add_enabled_ui(!busy, |ui| self.addons_panel(ui, &mut actions));
        });

        self.dialogs(ctx, &mut actions);
        self.hover_overlay(ctx);

        for a in actions {
            self.run(a, ctx);
        }
    }
}

// ---------------------------------------------------------------- partes de la pantalla

impl App {
    fn top_bar(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.heading("L4D2MM");
            ui.separator();
            ui.label(t!("Perfil:", "Profile:"));
            egui::ComboBox::from_id_salt("profile").selected_text(&self.profile_name).width(180.0).show_ui(ui, |ui| {
                for name in Profile::list() {
                    if ui.selectable_label(name == self.profile_name, &name).clicked() && name != self.profile_name {
                        actions.push(Action::SwitchProfile(name));
                    }
                }
            });
            if ui
                .button(t!("+ Nuevo", "+ New"))
                .on_hover_text(t!(
                    "Crear otro perfil (otra lista de addons)",
                    "Create another profile (another addon list)"
                ))
                .clicked()
            {
                self.dialog = Dialog::NewProfile { name: String::new(), copy: false };
            }
            if self.profile_name != MAIN_PROFILE && ui.button(t!("🗑 Borrar perfil", "🗑 Delete profile")).clicked()
            {
                self.dialog = Dialog::DeleteProfile;
            }
            ui.menu_button(t!("Compartir", "Share"), |ui| {
                ui.label(
                    RichText::new(t!(
                        "Solo van los addons del Steam Workshop, nunca rutas de tu PC.",
                        "Only Steam Workshop addons are included, never paths from your PC."
                    ))
                    .small()
                    .weak(),
                );
                if ui.button(t!("📋 Copiar código del perfil", "📋 Copy profile code")).clicked() {
                    actions.push(Action::ShareCopy);
                    ui.close();
                }
                if ui.button(t!("💾 Guardar como archivo…", "💾 Save as file…")).clicked() {
                    actions.push(Action::ShareSave);
                    ui.close();
                }
                ui.separator();
                if ui.button(t!("📥 Importar perfil de un amigo…", "📥 Import a friend's profile…")).clicked() {
                    self.dialog = Dialog::ImportShared(share::ImportShared::new(String::new()));
                    ui.close();
                }
            });
            ui.separator();
            let undo_tip =
                self.history.undo.last().map_or(t!("Nada que deshacer", "Nothing to undo").to_string(), |(l, _)| {
                    tr!("Deshacer: {l} ({})", "Undo: {l} ({})", ui.ctx().format_shortcut(&keys::UNDO))
                });
            if ui
                .add_enabled(!self.history.undo.is_empty(), egui::Button::new(t!("Deshacer", "Undo")))
                .on_hover_text(&undo_tip)
                .on_disabled_hover_text(&undo_tip)
                .clicked()
            {
                actions.push(Action::Undo);
            }
            let redo_tip =
                self.history.redo.last().map_or(t!("Nada que rehacer", "Nothing to redo").to_string(), |(l, _)| {
                    tr!("Rehacer: {l} ({})", "Redo: {l} ({})", ui.ctx().format_shortcut(&keys::REDO))
                });
            if ui
                .add_enabled(!self.history.redo.is_empty(), egui::Button::new(t!("Rehacer", "Redo")))
                .on_hover_text(&redo_tip)
                .on_disabled_hover_text(&redo_tip)
                .clicked()
            {
                actions.push(Action::Redo);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(Ok(Some(v))) = &self.update
                    && ui
                        .add(theme::primary(&tr!("⬆ Nueva versión {}", "⬆ New version {}", v.tag)))
                        .on_hover_text(t!("Abre la página de descarga en GitHub", "Opens the download page on GitHub"))
                        .clicked()
                {
                    actions.push(Action::OpenUrl(v.url.clone()));
                }
                let open = self.right_tab == RightTab::Settings;
                if ui
                    .add(egui::Button::new(t!("⚙ Configuración", "⚙ Settings")).selected(open))
                    .on_hover_text(t!("Se abre en el panel de la derecha", "Opens in the right panel"))
                    .clicked()
                {
                    self.right_tab = if open { RightTab::Conflicts } else { RightTab::Settings };
                }
                self.language_menu(ui);
                ui.menu_button(t!("Atajos de teclado", "Keyboard shortcuts"), |ui| {
                    egui::Grid::new("shortcuts").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                        for (k, what) in keys::help() {
                            ui.label(RichText::new(k).monospace().strong());
                            ui.label(what);
                            ui.end_row();
                        }
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(t!(
                            "Clic derecho en un addon = más opciones",
                            "Right-click an addon = more options"
                        ))
                        .weak(),
                    );
                });
            });
        });
    }

    fn notices_ui(&mut self, ui: &mut egui::Ui) {
        if self.notices.is_empty() {
            return;
        }
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let start = self.notices.len().saturating_sub(6);
            for (kind, text) in &self.notices[start..] {
                let color = match kind {
                    Kind::Info => ui.visuals().text_color(),
                    Kind::Warn => theme::WARN,
                    Kind::Error => theme::ERROR,
                };
                ui.label(RichText::new(text).color(color));
            }
            if ui.button(t!("Cerrar mensajes", "Close messages")).clicked() {
                self.notices.clear();
            }
        });
        ui.add_space(6.0);
    }

    fn conflicts_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(a) = &self.analysis else {
            ui.spinner();
            return;
        };
        let calculating = self.analysis_rx.is_some();
        ui.horizontal(|ui| {
            ui.label(tr!(
                "{} archivos en el pak ({}) · {} copias idénticas omitidas",
                "{} files in the pak ({}) · {} identical copies skipped",
                a.files,
                human(a.total_size),
                a.identical
            ));
            if calculating {
                ui.spinner();
            }
        });
        if a.conflicts == 0 {
            ui.label(
                RichText::new(t!(
                    "✓ No hay conflictos entre los addons activos.",
                    "✓ No conflicts between the enabled addons."
                ))
                .color(theme::OK),
            );
        } else {
            ui.label(tr!(
                "{} archivos los traen varios addons con contenido distinto. Gana el de más arriba en la lista, \
                 salvo que elijas otro.", "{} files are brought by several addons with different content. The one highest in the list wins, unless you choose another.",
                a.conflicts
            ));
        }
        if !self.profile.overrides.is_empty()
            && ui
                .button(tr!("↺ Borrar mis {} decisiones", "↺ Clear my {} choices", self.profile.overrides.len()))
                .on_hover_text(t!(
                    "Volver a decidir todo solo por el orden de la lista",
                    "Decide everything again by list order only"
                ))
                .clicked()
        {
            actions.push(Action::ClearAllOverrides);
        }
        let mut clear_filter = false;
        if let Some(id) = &self.conflict_filter {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr!("Mostrando solo los de: {}", "Showing only those of: {}", self.display_name(id)))
                        .strong(),
                );
                clear_filter = ui.button(t!("× Ver todos", "× Show all")).clicked();
            });
        }
        ui.separator();
        if clear_filter {
            self.conflict_filter = None;
            return;
        }
        let Some(a) = &self.analysis else { return };

        egui::ScrollArea::vertical().id_salt("conflicts").auto_shrink([false, false]).show(ui, |ui| {
            // Avisos.
            for p in &a.mergeable {
                ui.label(
                    RichText::new(tr!(
                        "⚠ {p}: archivo combinable; solo se usa el de un addon y el otro puede fallar.",
                        "⚠ {p}: mergeable file; only one addon's copy is used and the other may break."
                    ))
                    .color(theme::WARN),
                );
            }
            for g in &a.split_models {
                ui.label(
                    RichText::new(tr!(
                        "⚠ El modelo {g} quedó con piezas de addons distintos: puede verse mal o crashear.",
                        "⚠ The model {g} ended up with pieces from different addons: it may look wrong or crash."
                    ))
                    .color(theme::WARN),
                );
            }
            for p in &a.unused_overrides {
                ui.label(
                    RichText::new(tr!(
                        "ℹ La decisión para {p} ya no aplica.",
                        "ℹ The choice for {p} no longer applies."
                    ))
                    .weak(),
                );
            }

            let filter = self.conflict_filter.clone();
            for (gi, g) in a.groups.iter().enumerate() {
                if let Some(id) = &filter
                    && g.winner != *id
                    && !g.losers.contains(id)
                {
                    continue;
                }
                let losers: Vec<String> = g.losers.iter().map(|l| self.display_name(l)).collect();
                let header = tr!(
                    "{} archivos: gana {}  —  pierde {}",
                    "{} files: {} wins  —  {} loses",
                    g.files.len(),
                    self.display_name(&g.winner),
                    losers.join(", ")
                );
                egui::CollapsingHeader::new(header).id_salt(("group", gi, &g.winner, &g.losers)).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for l in &g.losers {
                            if ui
                                .button(tr!(
                                    "Que gane {} en estos {}",
                                    "Let {} win in these {}",
                                    self.display_name(l),
                                    g.files.len()
                                ))
                                .clicked()
                            {
                                for f in &g.files {
                                    actions.push(Action::SetOverride(f.path.clone(), l.clone()));
                                }
                            }
                        }
                    });
                    for (fi, f) in g.files.iter().take(MAX_ROWS).enumerate() {
                        ui.horizontal(|ui| {
                            egui::ComboBox::from_id_salt(("file", gi, fi))
                                .selected_text(short(&self.display_name(&f.winner), 22))
                                .width(170.0)
                                .show_ui(ui, |ui| {
                                    for id in &f.addons {
                                        if ui.selectable_label(*id == f.winner, self.display_name(id)).clicked()
                                            && *id != f.winner
                                        {
                                            actions.push(Action::SetOverride(f.path.clone(), id.clone()));
                                        }
                                    }
                                });
                            if f.by_override
                                && ui
                                    .add(theme::icon("↺"))
                                    .on_hover_text(t!("Quitar mi decisión", "Remove my choice"))
                                    .clicked()
                            {
                                actions.push(Action::ClearOverride(f.path.clone()));
                            }
                            ui.label(RichText::new(&f.path).monospace().small());
                        });
                    }
                    if g.files.len() > MAX_ROWS {
                        ui.label(RichText::new(tr!("… y {} más", "… and {} more", g.files.len() - MAX_ROWS)).weak());
                    }
                });
            }
        });
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        // Tarea en curso.
        if let Some(job) = &self.job {
            let (done, total, current) =
                job.progress.lock().map(|p| (p.done, p.total, p.current.clone())).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.spinner();
                ui.strong(&job.title);
                let frac = if total > 0 { done as f32 / total as f32 } else { 0.0 };
                ui.add(egui::ProgressBar::new(frac).text(format!("{done} / {total}")).desired_width(260.0));
                if job.cancellable && ui.button(t!("Cancelar", "Cancel")).clicked() {
                    job.cancel.store(true, Ordering::Relaxed);
                }
            });
            ui.label(RichText::new(short(&current, 120)).small().weak());
            ui.separator();
        }

        let busy = self.job.is_some();
        let game = self.game.as_ref();
        let status = game.and_then(|g| g.status.as_ref()).and_then(|s| s.as_ref().ok());
        let running = self.game_running();
        let active = self.active_count();
        let broken_active = self.broken_active();

        // Avisos del juego.
        if let Some(s) = status {
            if s.pak_present && !s.gameinfo_line {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(t!(
                            "⚠ Falta la línea en gameinfo.txt (¿Steam verificó o actualizó el juego?).",
                            "⚠ The line in gameinfo.txt is missing (did Steam verify or update the game?)."
                        ))
                        .color(theme::WARN),
                    );
                    if ui.add_enabled(!busy && !running, egui::Button::new(t!("Re-aplicar", "Re-apply"))).clicked() {
                        actions.push(Action::Apply);
                    }
                });
            }
            if !s.double_loaded.is_empty() {
                let names: Vec<String> = s.double_loaded.iter().map(|id| self.display_name(id)).collect();
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(tr!("⚠ Siguen activos en el menú Complementos del juego y se cargarían dos veces: {}.", "⚠ Still enabled in the game's Add-ons menu and would load twice: {}.",
                            names.join(", ")
                        ))
                        .color(theme::WARN),
                    );
                    if ui
                        .add_enabled(!busy && !running, egui::Button::new(t!("Desactivarlos en el juego", "Disable them in the game")))
                        .on_hover_text(
                            t!("Los apaga en addonlist.txt (el menú Complementos) para que solo se carguen desde el pak01. \
                             Se guarda una copia de seguridad la primera vez, y al Restaurar vanilla se vuelven a activar.", "Turns them off in addonlist.txt (the Add-ons menu) so they only load from the pak01. A backup is saved the first time, and Restore vanilla turns them back on."),
                        )
                        .on_disabled_hover_text(t!("Cierra Left 4 Dead 2 primero", "Close Left 4 Dead 2 first"))
                        .clicked()
                    {
                        actions.push(Action::DisableInGame);
                    }
                });
            }
            // ¿El juego tiene lo que se ve en la lista?
            if s.gameinfo_line
                && let Some(a) = &self.analysis
                && self.analysis_rx.is_none()
            {
                if s.applied.as_deref() == Some(a.fingerprint.as_str()) {
                    ui.label(
                        RichText::new(t!("✓ El juego tiene esta lista aplicada.", "✓ The game has this list applied."))
                            .color(theme::OK),
                    );
                } else if s.pak_present {
                    ui.label(
                        RichText::new(
                            t!("● Hay cambios sin aplicar (o algún addon se actualizó): pulsa Aplicar al juego para que el juego los use.", "● There are unapplied changes (or an addon was updated): press Apply to game so the game uses them."),
                        )
                        .color(theme::WARN),
                    );
                }
            }
            if !s.pak_present && active > 0 {
                ui.label(
                    RichText::new(t!(
                        "Aún no has aplicado nada al juego. Cuando tu lista esté lista, pulsa Aplicar al juego.",
                        "You haven't applied anything to the game yet. When your list is ready, press Apply to game."
                    ))
                    .weak(),
                );
            }
        }

        let mut open_restore = false;
        ui.horizontal(|ui| {
            let can_apply = self.can_apply();
            let apply_btn = theme::primary(t!("Aplicar al juego", "Apply to game")).min_size(egui::vec2(200.0, 40.0));
            let mut resp = ui.add_enabled(can_apply, apply_btn);
            resp = if running {
                resp.on_disabled_hover_text(t!("Cierra Left 4 Dead 2 primero", "Close Left 4 Dead 2 first"))
            } else if active == 0 {
                resp.on_disabled_hover_text(t!("Activa al menos un addon", "Enable at least one addon"))
            } else if broken_active {
                resp.on_disabled_hover_text(t!(
                    "Hay addons activos que no se pueden abrir (en rojo): desactívalos o quítalos",
                    "Some enabled addons can't be opened (in red): disable or remove them"
                ))
            } else {
                resp.on_hover_text(t!(
                    "Genera el pak01 con los addons activos y lo registra en gameinfo.txt",
                    "Builds the pak01 with the enabled addons and registers it in gameinfo.txt"
                ))
            };
            if resp.clicked() {
                actions.push(Action::Apply);
            }
            let can_restore = self.can_restore();
            if ui
                .add_enabled(
                    can_restore,
                    egui::Button::new(t!("Restaurar vanilla", "Restore vanilla")).min_size(egui::vec2(0.0, 40.0)),
                )
                .on_hover_text(t!(
                    "Quita la línea de gameinfo.txt: el juego vuelve a como estaba",
                    "Removes the line from gameinfo.txt: the game goes back to how it was"
                ))
                .clicked()
            {
                open_restore = true;
            }
            if ui
                .add_enabled(
                    !busy && active > 0 && !broken_active,
                    egui::Button::new(t!("Exportar a carpeta…", "Export to folder…")).min_size(egui::vec2(0.0, 40.0)),
                )
                .on_hover_text(t!(
                    "Guarda los archivos fusionados sueltos en una carpeta, para revisarlos",
                    "Saves the merged files loose in a folder, to inspect them"
                ))
                .clicked()
            {
                actions.push(Action::Export);
            }

            ui.separator();
            ui.vertical(|ui| match game.map(|g| &g.game) {
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(t!("Buscando Left 4 Dead 2…", "Looking for Left 4 Dead 2…"));
                    });
                }
                Some(Err(e)) => {
                    ui.label(RichText::new(format!("× {e}")).color(theme::ERROR));
                    ui.label(
                        RichText::new(t!(
                            "Elige la carpeta del juego en ⚙ Configuración.",
                            "Choose the game folder in ⚙ Settings."
                        ))
                        .small(),
                    );
                }
                Some(Ok(g)) => {
                    ui.label(RichText::new(tr!("Juego: {}", "Game: {}", g.root.display())).small());
                    if let Some(s) = status {
                        ui.horizontal(|ui| {
                            dot(
                                ui,
                                !s.running,
                                if s.running {
                                    t!("L4D2 abierto", "L4D2 running")
                                } else {
                                    t!("L4D2 cerrado", "L4D2 closed")
                                },
                            );
                            dot(ui, s.gameinfo_line, t!("línea en gameinfo.txt", "line in gameinfo.txt"));
                            dot(ui, s.pak_present, &format!("{}/pak01", self.profile.mods_folder));
                        });
                    }
                }
            });
        });
        if open_restore {
            self.dialog = Dialog::Restore { delete_paks: false };
        }
    }

    fn hover_overlay(&self, ctx: &egui::Context) {
        if ctx.input(|i| i.raw.hovered_files.is_empty()) {
            return;
        }
        let rect = ctx.content_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop")));
        painter.rect_filled(rect, 0.0, Color32::from_black_alpha(170));
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            t!("Suelta los .vpk (o carpetas) para agregarlos", "Drop the .vpk files (or folders) to add them"),
            egui::FontId::proportional(26.0),
            Color32::WHITE,
        );
    }

    fn dialogs(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let mut close = false;
        let window = |title: &str| {
            egui::Window::new(title.to_string())
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        };

        let mut dialog = std::mem::replace(&mut self.dialog, Dialog::None);
        match &mut dialog {
            Dialog::None => {}
            Dialog::NewProfile { name, copy } => {
                window(t!("Nuevo perfil", "New profile")).show(ctx, |ui| {
                    ui.label(t!("Nombre:", "Name:"));
                    ui.text_edit_singleline(name);
                    ui.checkbox(copy, t!("Copiar la lista del perfil actual", "Copy the current profile's list"));
                    let exists = Profile::list().iter().any(|n| n.eq_ignore_ascii_case(name));
                    let valid = profile::is_valid_profile_name(name) && !exists;
                    if !name.is_empty() && !valid {
                        ui.label(
                            RichText::new(if exists {
                                t!("Ya existe un perfil con ese nombre.", "A profile with that name already exists.")
                            } else {
                                t!(
                                    "Usa letras, números, espacios, '-' o '_'.",
                                    "Use letters, numbers, spaces, '-' or '_'."
                                )
                            })
                            .color(theme::ERROR),
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(valid, theme::primary(t!("Crear", "Create"))).clicked() {
                            actions.push(Action::CreateProfile(name.clone(), *copy));
                            close = true;
                        }
                        if ui.button(t!("Cancelar", "Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
            }
            Dialog::DeleteProfile => {
                let name = self.profile_name.clone();
                window(t!("Borrar perfil", "Delete profile")).show(ctx, |ui| {
                    ui.label(tr!(
                        "¿Borrar el perfil \"{name}\"? Los .vpk y el juego no se tocan.",
                        "Delete the profile \"{name}\"? The .vpk files and the game are not touched."
                    ));
                    ui.horizontal(|ui| {
                        if ui.add(theme::danger(t!("Borrar", "Delete"))).clicked() {
                            actions.push(Action::DeleteProfile);
                            close = true;
                        }
                        if ui.button(t!("Cancelar", "Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
            }
            Dialog::Restore { delete_paks } => {
                window(t!("Restaurar vanilla", "Restore vanilla")).show(ctx, |ui| {
                    ui.label(t!(
                        "Se quita la línea de l4d2mm de gameinfo.txt: el juego deja de cargar el pak01.",
                        "The l4d2mm line is removed from gameinfo.txt: the game stops loading the pak01."
                    ));
                    let back = self.installed_game().map_or(0, |g| l4d2mm_core::addonlist::disabled_by_us(&g).len());
                    if back > 0 {
                        ui.label(tr!(
                            "También se vuelven a activar en el menú Complementos los {back} addons que apagó l4d2mm.",
                            "The {back} addons that l4d2mm turned off are also re-enabled in the Add-ons menu."
                        ));
                    }
                    ui.checkbox(delete_paks, t!("Borrar también el pak01 generado", "Also delete the generated pak01"));
                    ui.horizontal(|ui| {
                        if ui.button(t!("Restaurar", "Restore")).clicked() {
                            actions.push(Action::Restore(*delete_paks));
                            close = true;
                        }
                        if ui.button(t!("Cancelar", "Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
            }
            Dialog::ImportShared(d) => {
                let game = self.installed_game();
                close = d.show(ctx, &self.profile, game.as_ref(), actions);
            }
            Dialog::Import(d) => match d.show(ctx, actions) {
                import::ImportOutcome::Keep => {}
                import::ImportOutcome::Close => close = true,
                import::ImportOutcome::Add(paths) => {
                    actions.push(Action::AddPaths(paths));
                    close = true;
                }
            },
        }
        if !close && matches!(self.dialog, Dialog::None) {
            self.dialog = dialog;
        }
    }
}

/// Solo para pruebas: con `L4D2MM_SCREENSHOT=<archivo.png>` guarda una captura de la
/// ventana a los 5 segundos y cierra la app.
fn debug_screenshot(ctx: &egui::Context) {
    let Some(path) = std::env::var_os("L4D2MM_SCREENSHOT") else { return };
    let requested = egui::Id::unique("debug_screenshot");
    let t = ctx.input(|i| i.time);
    if t > 5.0 && !ctx.data(|d| d.get_temp::<bool>(requested).unwrap_or(false)) {
        ctx.data_mut(|d| d.insert_temp(requested, true));
        let ctx2 = ctx.clone();
        let callback = egui::ScreenshotCallback::new(move |img| {
            let raw: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
            if let Some(buf) = image::RgbaImage::from_raw(img.resolution()[0] as u32, img.resolution()[1] as u32, raw) {
                let _ = buf.save(&path);
            }
            ctx2.send_viewport_cmd(egui::ViewportCommand::Close);
            ctx2.request_repaint();
        });
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(callback));
    }
    ctx.request_repaint_after(Duration::from_millis(200));
}

fn dot(ui: &mut egui::Ui, ok: bool, text: &str) {
    ui.label(RichText::new(format!("● {text}")).small().color(if ok { theme::OK } else { theme::WARN }));
}

fn short(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let tail: String = s.chars().rev().take(max - 1).collect::<Vec<_>>().into_iter().rev().collect();
        format!("…{tail}")
    }
}

pub fn human(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 { format!("{bytes} B") } else { format!("{v:.1} {}", UNITS[u]) }
}
impl App {
    /// Solo para pruebas: `L4D2MM_DEBUG_DIALOG=import|settings` abre ese diálogo al iniciar.
    fn debug_open_dialog(&mut self, ctx: &egui::Context) {
        let Ok(which) = std::env::var("L4D2MM_DEBUG_DIALOG") else { return };
        let done = egui::Id::unique("debug_dialog_opened");
        if ctx.data(|d| d.get_temp::<bool>(done).unwrap_or(false)) {
            return;
        }
        match which.as_str() {
            "settings" => self.right_tab = RightTab::Settings,
            // select:<id> o select:<id1>,<id2> (varios).
            s if s.starts_with("select:") => {
                let ids: Vec<String> = s["select:".len()..].split(',').map(str::to_string).collect();
                self.anchor = ids.first().cloned();
                let focus = ids.last().cloned();
                self.set_selection(ids.into_iter().collect(), focus, ctx);
            }
            // preview:<id>:<ruta interna>
            s if s.starts_with("preview:") => {
                let Some((id, path)) = s["preview:".len()..].split_once(':') else { return };
                self.focus(Some(id.to_string()), ctx);
                self.run(Action::Preview(Some(path.to_string())), ctx);
            }
            // Ventana de importar con el código del perfil actual ya pegado.
            "share" => {
                let code = l4d2mm_core::share::SharedProfile::from_profile(&self.profile).0.to_code();
                self.dialog = Dialog::ImportShared(share::ImportShared::new(code));
            }
            "import" => {
                let Some(g) = &self.game else { return };
                self.dialog = Dialog::Import(import::ImportDialog::new(ctx, g.new_vpks.clone()));
            }
            _ => {}
        }
        ctx.data_mut(|d| d.insert_temp(done, true));
    }
}

/// Idioma del sistema: español si Windows está en español; si no, inglés.
fn system_lang() -> Lang {
    sys_locale::get_locale().map_or(Lang::Es, |l| Lang::from_code(&l))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use l4d2mm_core::profile::AddonRecord;

    fn test_app(ids: &[&str]) -> App {
        let mut profile = Profile::default();
        for id in ids {
            profile.addons.push(AddonRecord {
                id: id.to_string(),
                source: PathBuf::from(format!("{id}.vpk")),
                title: Some(format!("Addon {id}")),
                author: None,
                enabled: true,
                files: 1,
                size: 1,
                group: None,
                excluded: Default::default(),
            });
        }
        let mut app = App::blank(profile.clone());
        app.saved = profile;
        app.profile_name = MAIN_PROFILE.into();
        app
    }

    fn harness(app: App) -> Harness<'static, App> {
        harness_sized(app, egui::vec2(900.0, 500.0))
    }

    fn harness_sized(app: App, size: egui::Vec2) -> Harness<'static, App> {
        Harness::builder().with_size(size).with_step_dt(1.0 / 60.0).build_ui_state(
            |ui, app: &mut App| {
                // El entorno de test no trae fuentes de emoji: dibujar un cuadrito en su lugar.
                ui.ctx().set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
                theme::apply(ui.ctx());
                let mut actions = Vec::new();
                let ctx = ui.ctx().clone();
                app.keyboard(&ctx, &mut actions);
                app.addons_panel(ui, &mut actions);
                let ctx = ui.ctx().clone();
                for a in actions {
                    app.run(a, &ctx);
                }
            },
            app,
        )
    }

    fn order(h: &Harness<'_, App>) -> Vec<String> {
        h.state().profile.addons.iter().map(|r| r.id.clone()).collect()
    }

    /// Agarra la fila `who` por sus rayitas y la suelta en `target`.
    fn drag(h: &mut Harness<'_, App>, who: &str, target: egui::Pos2) {
        drag_label(h, &format!("Arrastrar Addon {who}"), target);
    }

    /// Agarra lo que tenga la etiqueta `label` y lo suelta en `target`.
    fn drag_label(h: &mut Harness<'_, App>, label: &str, target: egui::Pos2) {
        let start = h.get_by_label(label).rect().center();
        h.hover_at(start);
        h.run_steps(2);
        h.drag_at(start);
        h.run_steps(2);
        let steps = 8;
        for s in 1..=steps {
            let t = s as f32 / steps as f32;
            h.hover_at(start + (target - start) * t);
            h.run_steps(1);
        }
        h.drop_at(target);
        h.run_steps(3);
    }

    #[test]
    fn grupo_se_pliega_y_se_arrastra_entero() {
        let mut app = test_app(&["a", "b", "c", "d"]);
        let ctx = egui::Context::default();
        app.run(Action::SetGroup(ids(&["b", "c"]), Some("Armas".into())), &ctx);
        let mut h = harness(app);
        h.run_steps(2);
        assert!(h.query_by_label("Arrastrar Addon b").is_some());
        // Clic en el encabezado: se pliega y sus addons dejan de verse.
        h.get_by_label("Armas").click();
        h.run_steps(2);
        assert!(h.state().profile.collapsed.contains("Armas"));
        assert!(h.query_by_label("Arrastrar Addon b").is_none());
        assert_eq!(h.state().history.undo.len(), 1, "plegar no entra en Deshacer");
        // Arrastrar el encabezado plegado debajo de "d" mueve todo el grupo.
        let d = h.get_by_label("Arrastrar Addon d").rect();
        drag_label(&mut h, "Arrastrar Armas", egui::pos2(d.center().x, d.bottom() + 15.0));
        assert_eq!(order(&h), ["a", "d", "b", "c"]);
        // Desplegar todos.
        let ctx = h.ctx.clone();
        h.state_mut().run(Action::SetAllCollapsed(false), &ctx);
        h.run_steps(2);
        assert!(h.query_by_label("Arrastrar Addon b").is_some());
    }

    #[test]
    fn excluir_archivos_cambia_la_huella_y_se_deshace() {
        let mut app = test_app(&["a"]);
        let ctx = egui::Context::default();
        let before = app.profile.fingerprint();
        app.run(Action::SetExcluded("a".into(), vec!["sound/x.wav".into()], true), &ctx);
        assert!(app.profile.addons[0].excluded.contains("sound/x.wav"));
        assert_ne!(app.profile.fingerprint(), before, "excluir pide volver a aplicar");
        app.run(Action::Undo, &ctx);
        assert!(app.profile.addons[0].excluded.is_empty());
        assert_eq!(app.profile.fingerprint(), before);
    }

    #[test]
    fn seleccionar_resalta_contra_quien_choca() {
        let mut app = test_app(&["a", "b", "c"]);
        let file = |p: &str, w: &str| work::ConflictFile {
            path: p.into(),
            addons: vec!["a".into(), "b".into()],
            winner: w.into(),
            by_override: false,
        };
        // "a" le gana 2 archivos a "b"; "b" le gana 1 a "a" (por decisión); "c" no choca.
        app.analysis = Some(work::Analysis {
            groups: vec![
                work::ConflictGroup {
                    winner: "a".into(),
                    losers: vec!["b".into()],
                    files: vec![file("x.vmt", "a"), file("y.vmt", "a")],
                },
                work::ConflictGroup { winner: "b".into(), losers: vec!["a".into()], files: vec![file("z.vmt", "b")] },
            ],
            ..Default::default()
        });
        let mut h = harness(app);
        h.run_steps(2);
        assert!(h.query_by_label("El seleccionado le gana (2)").is_none(), "sin selección no hay resaltado");
        let ctx = h.ctx.clone();
        h.state_mut().run(Action::Select(Some("a".into())), &ctx);
        h.run_steps(2);
        assert!(h.query_by_label("El seleccionado le gana (2)").is_some());
        assert!(h.query_by_label("Le gana al seleccionado (1)").is_some());
    }

    #[test]
    fn compartir_solo_si_hay_addons_del_workshop() {
        let ctx = egui::Context::default();
        let mut app = test_app(&["a"]);
        app.run(Action::ShareCopy, &ctx);
        assert!(app.notices.last().is_some_and(|(k, _)| matches!(k, Kind::Error)), "sin workshop no hay código");
        app.profile.addons[0].source = PathBuf::from("123456789.vpk");
        app.run(Action::ShareCopy, &ctx);
        assert!(app.notices.last().is_some_and(|(_, t)| t.contains("Se copió")));
    }

    #[test]
    fn f5_vuelve_a_leer() {
        let mut h = harness(test_app(&["a"]));
        h.run_steps(2);
        h.key_press(egui::Key::F5);
        h.run_steps(1);
        assert!(h.state().notices.iter().any(|(_, t)| t.contains("volvieron a leer")));
    }

    #[test]
    fn arrastrar_el_primero_al_final() {
        let mut h = harness(test_app(&["a", "b", "c"]));
        h.run_steps(2);
        let c = h.get_by_label("Arrastrar Addon c").rect();
        drag(&mut h, "a", egui::pos2(c.center().x, c.bottom() + 15.0));
        assert_eq!(order(&h), ["b", "c", "a"]);
        assert!(h.state().drag.is_none());
    }

    #[test]
    fn arrastrar_el_ultimo_arriba_del_todo() {
        let mut h = harness(test_app(&["a", "b", "c"]));
        h.run_steps(2);
        let a = h.get_by_label("Arrastrar Addon a").rect();
        drag(&mut h, "c", egui::pos2(a.center().x, a.top() + 2.0));
        assert_eq!(order(&h), ["c", "a", "b"]);
    }

    #[test]
    fn soltar_en_su_lugar_no_cambia_nada() {
        let mut h = harness(test_app(&["a", "b", "c"]));
        h.run_steps(2);
        let b = h.get_by_label("Arrastrar Addon b").rect();
        drag(&mut h, "b", b.center() + egui::vec2(0.0, 3.0));
        assert_eq!(order(&h), ["a", "b", "c"]);
    }

    #[test]
    fn mientras_arrastras_no_cambia_hasta_soltar() {
        let mut h = harness(test_app(&["a", "b", "c"]));
        h.run_steps(2);
        let start = h.get_by_label("Arrastrar Addon a").rect().center();
        let c = h.get_by_label("Arrastrar Addon c").rect();
        h.hover_at(start);
        h.run_steps(1);
        h.drag_at(start);
        h.run_steps(1);
        for s in 1..=6 {
            h.hover_at(start + (c.center() - start) * (s as f32 / 6.0));
            h.run_steps(1);
        }
        // Arrastrando: la vista ya muestra el nuevo orden, pero el perfil sigue igual.
        assert!(h.state().drag.is_some());
        assert_eq!(order(&h), ["a", "b", "c"]);
        h.drop_at(c.center());
        h.run_steps(2);
        assert_eq!(order(&h), ["b", "c", "a"]);
    }

    #[test]
    fn clic_derecho_mover_arriba_del_todo() {
        let mut h = harness(test_app(&["a", "b", "c"]));
        h.run_steps(2);
        h.get_by_label("Addon c").click_secondary();
        h.run_steps(2);
        h.get_by_label(t!("⤒ Mover arriba del todo", "⤒ Move to the top")).click();
        h.run_steps(2);
        assert_eq!(order(&h), ["c", "a", "b"]);
    }

    fn enabled(h: &Harness<'_, App>) -> Vec<bool> {
        h.state().profile.addons.iter().map(|r| r.enabled).collect()
    }

    #[test]
    fn teclado_seleccionar_quitar_y_deshacer() {
        use egui::{Key, Modifiers};
        let mut h = harness(test_app(&["a", "b", "c"]));
        h.run_steps(2);
        h.get_by_label("Addon b").click();
        h.run_steps(2);
        assert_eq!(h.state().selected.as_deref(), Some("b"));

        h.key_press(Key::Delete);
        h.run_steps(2);
        assert_eq!(order(&h), ["a", "c"]);
        assert_eq!(h.state().selected, None);

        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(2);
        assert_eq!(order(&h), ["a", "b", "c"], "Ctrl+Z devuelve el addon a su lugar");

        h.key_press_modifiers(Modifiers::COMMAND, Key::Y);
        h.run_steps(2);
        assert_eq!(order(&h), ["a", "c"], "Ctrl+Y lo vuelve a quitar");
    }

    #[test]
    fn teclado_mover_y_activar() {
        use egui::{Key, Modifiers};
        let mut h = harness(test_app(&["a", "b", "c"]));
        h.run_steps(2);
        h.key_press(Key::ArrowDown); // sin selección: selecciona el primero
        h.run_steps(2);
        assert_eq!(h.state().selected.as_deref(), Some("a"));
        h.key_press_modifiers(Modifiers::ALT, Key::ArrowDown);
        h.run_steps(2);
        assert_eq!(order(&h), ["b", "a", "c"]);
        assert_eq!(h.state().selected.as_deref(), Some("a"), "la selección sigue al addon");
        h.key_press(Key::Space);
        h.run_steps(2);
        assert_eq!(enabled(&h), [true, false, true]);
        // Deshacer de a un paso: primero el activar, luego el mover.
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(2);
        assert_eq!(enabled(&h), [true, true, true]);
        assert_eq!(order(&h), ["b", "a", "c"]);
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(2);
        assert_eq!(order(&h), ["a", "b", "c"]);
    }

    #[test]
    fn arrastrar_se_puede_deshacer() {
        use egui::{Key, Modifiers};
        let mut h = harness(test_app(&["a", "b", "c"]));
        h.run_steps(2);
        let c = h.get_by_label("Arrastrar Addon c").rect();
        drag(&mut h, "a", egui::pos2(c.center().x, c.bottom() + 15.0));
        assert_eq!(order(&h), ["b", "c", "a"]);
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(2);
        assert_eq!(order(&h), ["a", "b", "c"]);
    }

    #[test]
    fn indice_del_hueco() {
        let r = |top: f32| egui::Rect::from_min_size(egui::pos2(0.0, top), egui::vec2(10.0, 40.0));
        let slots = [r(0.0), r(40.0), r(80.0)];
        assert_eq!(list::slot_index(&slots, Some(5.0), 3), Some(0));
        assert_eq!(list::slot_index(&slots, Some(39.0), 3), Some(0));
        assert_eq!(list::slot_index(&slots, Some(45.0), 3), Some(1));
        assert_eq!(list::slot_index(&slots, Some(500.0), 3), Some(2));
        assert_eq!(list::slot_index(&slots, Some(-50.0), 3), Some(0));
        assert_eq!(list::slot_index(&slots, None, 3), None);
        assert_eq!(list::slot_index(&slots[..2], Some(5.0), 3), None);
    }

    #[test]
    fn arrastrar_desde_el_titulo() {
        let mut h = harness(test_app(&["a", "b", "c"]));
        h.run_steps(2);
        let start = h.get_by_label("Addon a").rect().center();
        let c = h.get_by_label("Arrastrar Addon c").rect();
        let target = egui::pos2(start.x, c.bottom() + 15.0);
        h.hover_at(start);
        h.run_steps(2);
        h.drag_at(start);
        h.run_steps(2);
        for s in 1..=8 {
            h.hover_at(start + (target - start) * (s as f32 / 8.0));
            h.run_steps(1);
        }
        h.drop_at(target);
        h.run_steps(3);
        assert_eq!(order(&h), ["b", "c", "a"]);
        assert_eq!(h.state().selected.as_deref(), Some("a"), "agarrar también selecciona");
    }

    #[test]
    fn doble_clic_activa_y_desactiva() {
        let mut h = harness(test_app(&["a", "b"]));
        h.run_steps(2);
        let p = h.get_by_label("Addon b").rect().center();
        h.hover_at(p);
        h.run_steps(1);
        for _ in 0..2 {
            for pressed in [true, false] {
                h.event(egui::Event::PointerButton {
                    pos: p,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                });
                h.step();
            }
        }
        h.run_steps(2);
        assert_eq!(enabled(&h), [true, false]);
        assert_eq!(order(&h), ["a", "b"], "un doble clic no mueve nada");
    }

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn ctrl_clic_y_arrastrar_varios_juntos() {
        use egui::Modifiers;
        let mut h = harness(test_app(&["a", "b", "c", "d"]));
        h.run_steps(2);
        h.get_by_label("Addon a").click();
        h.run_steps(2);
        h.get_by_label("Addon c").click_modifiers(Modifiers::COMMAND);
        h.run_steps(2);
        assert_eq!(h.state().selection_ids(), ["a", "c"]);
        // Agarrar c (seleccionado) mueve también a: quedan juntos al final.
        let d = h.get_by_label("Arrastrar Addon d").rect();
        drag(&mut h, "c", egui::pos2(d.center().x, d.bottom() + 15.0));
        assert_eq!(order(&h), ["b", "d", "a", "c"]);
        assert_eq!(h.state().selection_ids(), ["a", "c"], "siguen seleccionados");
    }

    #[test]
    fn arrastrar_uno_no_seleccionado_solo_mueve_ese() {
        use egui::Modifiers;
        let mut h = harness(test_app(&["a", "b", "c", "d"]));
        h.run_steps(2);
        h.get_by_label("Addon a").click();
        h.run_steps(1);
        h.get_by_label("Addon b").click_modifiers(Modifiers::COMMAND);
        h.run_steps(2);
        let d = h.get_by_label("Arrastrar Addon d").rect();
        drag(&mut h, "c", egui::pos2(d.center().x, d.bottom() + 15.0));
        assert_eq!(order(&h), ["a", "b", "d", "c"]);
        assert_eq!(h.state().selection_ids(), ["c"], "agarrar otro lo selecciona solo a él");
    }

    #[test]
    fn mayus_clic_rango_espacio_y_supr() {
        use egui::{Key, Modifiers};
        let mut h = harness(test_app(&["a", "b", "c", "d"]));
        h.run_steps(2);
        h.get_by_label("Addon b").click();
        h.run_steps(1);
        h.get_by_label("Addon d").click_modifiers(Modifiers::SHIFT);
        h.run_steps(2);
        assert_eq!(h.state().selection_ids(), ["b", "c", "d"]);
        h.key_press(Key::Space);
        h.run_steps(2);
        assert_eq!(enabled(&h), [true, false, false, false]);
        h.key_press(Key::Delete);
        h.run_steps(2);
        assert_eq!(order(&h), ["a"]);
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(2);
        assert_eq!(order(&h), ["a", "b", "c", "d"], "Ctrl+Z devuelve los tres");
        h.key_press(Key::Escape);
        h.run_steps(1);
        assert!(h.state().selection_ids().is_empty());
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.run_steps(1);
        assert_eq!(h.state().selection_ids().len(), 4);
    }

    #[test]
    fn ordenar_por_nombre_y_deshacer() {
        use egui::{Key, Modifiers};
        let mut h = harness(test_app(&["c", "a", "b"]));
        h.run_steps(2);
        h.get_by_label(t!("Ordenar…", "Sort…")).click();
        h.run_steps(2);
        h.get_by_label("    Por nombre (A → Z)").click();
        h.run_steps(2);
        assert_eq!(order(&h), ["a", "b", "c"]);
        // El menú sigue abierto: la misma opción, ya marcada, invierte el orden.
        h.get_by_label("✔ Por nombre (A → Z)").click();
        h.run_steps(2);
        assert_eq!(order(&h), ["c", "b", "a"]);
        h.get_by_label("✔ Por nombre (Z → A)").click();
        h.run_steps(2);
        assert_eq!(order(&h), ["a", "b", "c"]);
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(2);
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(2);
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(2);
        assert_eq!(order(&h), ["c", "a", "b"]);
    }

    #[test]
    fn grupos_juntan_y_el_chip_selecciona() {
        let mut app = test_app(&["a", "b", "c", "d"]);
        let ctx = egui::Context::default();
        app.run(Action::SetGroup(ids(&["b", "d"]), Some(" Armas ".into())), &ctx);
        assert_eq!(app.profile.addons.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["a", "b", "d", "c"]);
        assert_eq!(app.profile.addons[1].group.as_deref(), Some("Armas"), "sin espacios de sobra");

        let mut h = harness(app);
        h.run_steps(2);
        // Con la lista completa se ve el encabezado; buscando, cada fila lleva su chip.
        h.state_mut().filter = "armas".into();
        h.run_steps(2);
        h.get_all_by_label("Armas").next().unwrap().click();
        h.run_steps(2);
        assert_eq!(h.state().selection_ids(), ["b", "d"]);
        // Sacarlos del grupo se puede deshacer.
        let ctx = egui::Context::default();
        h.state_mut().run(Action::SetGroup(ids(&["b", "d"]), None), &ctx);
        assert!(h.state().profile.addons.iter().all(|r| r.group.is_none()));
        h.state_mut().run(Action::Undo, &ctx);
        assert_eq!(h.state().profile.groups(), ["Armas"]);
    }

    #[test]
    fn ventana_angosta_no_corta_los_botones() {
        let mut app = test_app(&["a", "b"]);
        app.profile.addons[0].title =
            Some("Un addon con un nombre larguísimo que no cabe en la fila de ninguna manera".into());
        let width = 560.0;
        let mut h = harness_sized(app, egui::vec2(width, 400.0));
        h.run_steps(3);
        let quitar: Vec<egui::Rect> = h.get_all_by_label("×").map(|n| n.rect()).collect();
        assert_eq!(quitar.len(), 2);
        for r in quitar {
            assert!(r.right() <= width, "el botón × se sale de la ventana: {r:?}");
        }
    }
}
