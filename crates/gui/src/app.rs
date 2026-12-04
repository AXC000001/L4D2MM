//! La ventana: una sola pantalla con la lista de addons, los conflictos y el botón Aplicar.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};
use l4d2mm_core::profile::{self, MAIN_PROFILE, Profile};
use l4d2mm_core::steam::GameInstall;
use serde::{Deserialize, Serialize};

use crate::work::{self, Analysis, GameState, Job, JobResult};

const RED: Color32 = Color32::from_rgb(220, 80, 80);
const YELLOW: Color32 = Color32::from_rgb(230, 180, 60);
const GREEN: Color32 = Color32::from_rgb(90, 190, 110);
/// Archivos que se muestran como máximo dentro de un grupo de conflictos.
const MAX_ROWS: usize = 300;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Info,
    Warn,
    Error,
}

/// Qué ventanita (diálogo) está abierta.
enum Dialog {
    None,
    Settings,
    NewProfile { name: String, copy: bool },
    DeleteProfile,
    Restore { delete_paks: bool },
    Import { items: Vec<(PathBuf, bool)> },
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
    Export,
    SwitchProfile(String),
    CreateProfile(String, bool),
    DeleteProfile,
    SetGameRoot(Option<PathBuf>),
}

/// Lo que la GUI recuerda entre sesiones (aparte de los perfiles).
#[derive(Default, Serialize, Deserialize)]
struct GuiState {
    last_profile: Option<String>,
}

impl GuiState {
    fn path() -> PathBuf {
        Profile::default_path().with_file_name("gui.json")
    }
    fn load() -> Self {
        std::fs::read(Self::path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    fn save(&self) {
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::write(Self::path(), json);
        }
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
    dragging: Option<usize>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let state = GuiState::load();
        let name = state
            .last_profile
            .filter(|n| Profile::list().contains(n))
            .unwrap_or_else(|| MAIN_PROFILE.to_string());
        let mut app = Self {
            profile_name: String::new(),
            profile: Profile::default(),
            saved: Profile::default(),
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
            dragging: None,
        };
        app.switch_profile(&name, &cc.egui_ctx);
        app
    }

    fn notice(&mut self, kind: Kind, text: impl Into<String>) {
        self.notices.push((kind, text.into()));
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
                self.analysis = None;
                self.analyzed_for = None;
                GuiState { last_profile: Some(name.to_string()) }.save();
                self.refresh_game(ctx);
            }
            Err(e) => self.notice(Kind::Error, format!("No se pudo abrir el perfil {name}: {e}")),
        }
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
        // Guardar el perfil si cambió.
        if self.profile != self.saved {
            match self.profile.save(&Profile::path_for(&self.profile_name)) {
                Ok(()) => self.saved = self.profile.clone(),
                Err(e) => {
                    self.notice(Kind::Error, format!("No se pudo guardar el perfil: {e}"));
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
        if self.analysis_rx.is_none() && self.analyzed_for.as_ref() != Some(&self.profile) {
            let p = self.profile.clone();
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
                self.profile = profile;
                for m in messages {
                    let kind = if m.starts_with("No se pudo") { Kind::Error } else { Kind::Info };
                    self.notice(kind, m);
                }
            }
            JobResult::Applied(Ok(r)) => {
                self.notice(
                    Kind::Info,
                    format!(
                        "¡Listo! {} archivos ({}) en {}. gameinfo.txt: {}. Abre el juego para usar los mods.",
                        r.write.files,
                        human(r.write.bytes),
                        r.mods_dir.display(),
                        if r.gameinfo.changed { "línea agregada" } else { "ya tenía la línea" }
                    ),
                );
                if let Some(b) = &r.gameinfo.backup_created {
                    self.notice(Kind::Info, format!("Copia de seguridad de gameinfo.txt: {}", b.display()));
                }
                if !r.write.crc_mismatches.is_empty() {
                    self.notice(
                        Kind::Warn,
                        format!("{} archivos no coincidían con su CRC32 (addon dañado?).", r.write.crc_mismatches.len()),
                    );
                }
            }
            JobResult::Applied(Err(e)) => self.notice(Kind::Error, format!("No se aplicó: {e}")),
            JobResult::Restored(Ok(r)) => {
                let mut t = String::from("El juego quedó sin los mods de l4d2mm");
                if r.deleted.is_empty() {
                    t.push('.');
                } else {
                    t.push_str(&format!(" y se borraron {} archivos del pak01.", r.deleted.len()));
                }
                self.notice(Kind::Info, t);
            }
            JobResult::Restored(Err(e)) => self.notice(Kind::Error, format!("No se restauró: {e}")),
            JobResult::Exported(Ok(r), dest) => self.notice(
                Kind::Info,
                format!("Exportados {} archivos ({}) a {}", r.files, human(r.bytes), dest.display()),
            ),
            JobResult::Exported(Err(e), _) => self.notice(Kind::Error, format!("No se exportó: {e}")),
        }
        self.refresh_game(ctx);
    }

    fn run(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::Toggle(i, on) => self.profile.addons[i].enabled = on,
            Action::Move(from, to) => self.profile.move_to(from, to),
            Action::Remove(i) => {
                let r = self.profile.remove(i);
                self.notice(Kind::Info, format!("Se quitó {} de la lista (el .vpk no se borró).", r.display_name()));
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
                    .set_title("Elige una carpeta VACÍA para exportar")
                    .pick_folder()
                {
                    self.job = Some(Job::export(ctx, self.profile.clone(), dest));
                }
            }
            Action::SwitchProfile(name) => self.switch_profile(&name, ctx),
            Action::CreateProfile(name, copy) => {
                let path = Profile::path_for(&name);
                if path.exists() {
                    self.notice(Kind::Error, format!("Ya existe un perfil llamado {name}"));
                    return;
                }
                let mut p = if copy { self.profile.clone() } else { Profile::default() };
                if !copy {
                    p.game_root = self.profile.game_root.clone();
                }
                match p.save(&path) {
                    Ok(()) => self.switch_profile(&name, ctx),
                    Err(e) => self.notice(Kind::Error, format!("No se pudo crear el perfil: {e}")),
                }
            }
            Action::DeleteProfile => {
                if self.profile_name != MAIN_PROFILE {
                    let old = self.profile_name.clone();
                    match std::fs::remove_file(Profile::path_for(&old)) {
                        Ok(()) => {
                            self.saved = self.profile.clone(); // no volver a guardarlo
                            self.switch_profile(MAIN_PROFILE, ctx);
                            self.notice(Kind::Info, format!("Perfil {old} borrado."));
                        }
                        Err(e) => self.notice(Kind::Error, format!("No se pudo borrar el perfil: {e}")),
                    }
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
        debug_screenshot(ctx);
        let mut actions = Vec::new();
        let busy = self.job.is_some();

        // Archivos soltados sobre la ventana.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            actions.push(Action::AddPaths(dropped));
        }

        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(4.0);
            ui.add_enabled_ui(!busy, |ui| self.top_bar(ui, &mut actions));
            ui.add_space(2.0);
        });

        egui::Panel::bottom("bottom").show(ui, |ui| {
            ui.add_space(4.0);
            self.bottom_bar(ui, &mut actions);
            ui.add_space(4.0);
        });

        egui::Panel::right("conflicts")
            .resizable(true)
            .default_size(430.0)
            .min_size(300.0)
            .show(ui, |ui| {
                ui.add_enabled_ui(!busy, |ui| self.conflicts_panel(ui, &mut actions));
            });

        egui::CentralPanel::default().show(ui, |ui| {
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
            ui.heading("L4D2 Mod Merger");
            ui.separator();
            ui.label("Perfil:");
            egui::ComboBox::from_id_salt("profile")
                .selected_text(&self.profile_name)
                .width(180.0)
                .show_ui(ui, |ui| {
                    for name in Profile::list() {
                        if ui.selectable_label(name == self.profile_name, &name).clicked() && name != self.profile_name {
                            actions.push(Action::SwitchProfile(name));
                        }
                    }
                });
            if ui.button("➕ Nuevo").on_hover_text("Crear otro perfil (otra lista de addons)").clicked() {
                self.dialog = Dialog::NewProfile { name: String::new(), copy: false };
            }
            if self.profile_name != MAIN_PROFILE && ui.button("🗑 Borrar perfil").clicked() {
                self.dialog = Dialog::DeleteProfile;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("⚙ Configuración").clicked() {
                    self.dialog = Dialog::Settings;
                }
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
                    Kind::Warn => YELLOW,
                    Kind::Error => RED,
                };
                ui.label(RichText::new(text).color(color));
            }
            if ui.small_button("Cerrar mensajes").clicked() {
                self.notices.clear();
            }
        });
        ui.add_space(6.0);
    }

    fn addons_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.strong(format!(
                "Addons ({} activos de {})",
                self.profile.addons.iter().filter(|r| r.enabled).count(),
                self.profile.addons.len()
            ));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let new = self.game.as_ref().map_or(0, |g| g.new_vpks.len());
                let label = if new > 0 { format!("🎮 Del juego ({new} nuevos)") } else { "🎮 Del juego".into() };
                if ui
                    .add_enabled(new > 0, egui::Button::new(label))
                    .on_hover_text("Addons de left4dead2/addons y addons/workshop que aún no están en la lista")
                    .clicked()
                {
                    let items = self.game.as_ref().map(|g| g.new_vpks.iter().map(|p| (p.clone(), false)).collect());
                    self.dialog = Dialog::Import { items: items.unwrap_or_default() };
                }
                if ui.button("📁 Agregar carpeta…").clicked()
                    && let Some(dir) = rfd::FileDialog::new().pick_folder()
                {
                    actions.push(Action::AddPaths(vec![dir]));
                }
                if ui.button("📄 Agregar .vpk…").clicked()
                    && let Some(files) = rfd::FileDialog::new().add_filter("Addon VPK", &["vpk"]).pick_files()
                {
                    actions.push(Action::AddPaths(files));
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label("🔍");
            ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text("Buscar por nombre…").desired_width(220.0));
            ui.label(RichText::new("Arriba = más prioridad. Arrastra las rayitas de la izquierda para ordenar.").weak());
        });
        ui.separator();

        if self.profile.addons.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("No hay addons en este perfil.").size(18.0));
                ui.label("Arrastra archivos .vpk a esta ventana, o usa los botones de arriba.");
            });
            return;
        }

        let filter = self.filter.to_lowercase();
        let n = self.profile.addons.len();
        let broken = self.analysis.as_ref().map(|a| &a.broken);
        let dragging = self.dragging.filter(|&d| d < n && filter.is_empty());

        let (start_drag, rows) = egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut start_drag = None;
                let mut rows: Vec<(usize, egui::Rect)> = Vec::new();
                for i in 0..n {
                    let r = &self.profile.addons[i];
                    if !filter.is_empty()
                        && !r.display_name().to_lowercase().contains(&filter)
                        && !r.id.to_lowercase().contains(&filter)
                    {
                        continue;
                    }
                    let error = broken.and_then(|b| b.get(&r.id));
                    let row = ui.horizontal(|ui| {
                        ui.set_min_height(40.0);
                        if grip(ui, r.display_name(), filter.is_empty(), dragging == Some(i)).drag_started() {
                            start_drag = Some(i);
                        }
                        ui.label(RichText::new(format!("{:>2}", i + 1)).monospace().weak());
                        let mut on = r.enabled;
                        if ui.checkbox(&mut on, "").on_hover_text("Usar este addon").changed() {
                            actions.push(Action::Toggle(i, on));
                        }
                        self.thumb(ui, &r.id);
                        ui.vertical(|ui| {
                            let mut title = RichText::new(r.display_name()).strong();
                            if !r.enabled {
                                title = title.weak();
                            }
                            if error.is_some() {
                                title = title.color(RED);
                            }
                            ui.label(title);
                            let mut sub = format!("{} · {} archivos · {}", r.id, r.files, human(r.size));
                            if let Some(a) = &r.author {
                                sub = format!("{a} · {sub}");
                            }
                            ui.label(RichText::new(sub).small().weak());
                            if let Some(e) = error {
                                ui.label(RichText::new(format!("⚠ {e}")).small().color(RED));
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("✖").on_hover_text("Quitar de la lista (no borra el archivo)").clicked() {
                                actions.push(Action::Remove(i));
                            }
                            if ui.add_enabled(i + 1 < n, egui::Button::new("▼").small()).clicked() {
                                actions.push(Action::Move(i, i + 1));
                            }
                            if ui.add_enabled(i > 0, egui::Button::new("▲").small()).clicked() {
                                actions.push(Action::Move(i, i - 1));
                            }
                        });
                    });
                    rows.push((i, row.response.rect));
                    ui.separator();
                }
                (start_drag, rows)
            })
            .inner;

        if let Some(i) = start_drag {
            self.dragging = Some(i);
        }
        let Some(from) = dragging else { return };

        // Arrastrando: resaltar la fila, dibujar dónde caerá y mover al soltar.
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let pointer = ui.ctx().pointer_latest_pos();
        let accent = ui.visuals().selection.bg_fill;
        if let Some(&(_, rect)) = rows.iter().find(|(i, _)| *i == from) {
            ui.painter().rect_filled(rect, 4.0, accent.gamma_multiply(0.25));
        }
        let to = drop_index(&rows, pointer.map(|p| p.y), n);
        if let Some(y) = rows
            .iter()
            .find(|(i, _)| *i == to)
            .map(|(_, r)| r.top())
            .or_else(|| rows.last().map(|(_, r)| r.bottom()))
        {
            let x = rows.first().map_or(ui.max_rect().x_range(), |(_, r)| r.x_range());
            ui.painter().hline(x, y, egui::Stroke::new(3.0, accent));
        }
        if ui.input(|i| i.pointer.any_released() || !i.pointer.primary_down()) {
            self.dragging = None;
            let to = if to > from { to - 1 } else { to };
            if from != to {
                actions.push(Action::Move(from, to));
            }
        }
    }

    fn thumb(&self, ui: &mut egui::Ui, id: &str) {
        let size = egui::vec2(64.0, 36.0);
        match self.thumbs.get(id) {
            Some(Some(bytes)) => {
                ui.add(
                    egui::Image::from_bytes(format!("bytes://thumb/{id}.{}", image_ext(bytes)), egui::load::Bytes::Shared(bytes.clone()))
                        .fit_to_exact_size(size)
                        .corner_radius(3.0),
                );
            }
            _ => {
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                ui.painter().rect_filled(rect, 3.0, ui.visuals().faint_bg_color);
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "VPK",
                    egui::FontId::proportional(11.0),
                    ui.visuals().weak_text_color(),
                );
            }
        }
    }

    fn conflicts_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui.add_space(4.0);
        ui.heading("Conflictos");
        let Some(a) = &self.analysis else {
            ui.spinner();
            return;
        };
        let calculating = self.analysis_rx.is_some();
        ui.horizontal(|ui| {
            ui.label(format!(
                "{} archivos en el pak ({}) · {} copias idénticas omitidas",
                a.files,
                human(a.total_size),
                a.identical
            ));
            if calculating {
                ui.spinner();
            }
        });
        if a.conflicts == 0 {
            ui.label(RichText::new("✔ No hay conflictos entre los addons activos.").color(GREEN));
        } else {
            ui.label(format!(
                "{} archivos los traen varios addons con contenido distinto. Gana el de más arriba en la lista, \
                 salvo que elijas otro.",
                a.conflicts
            ));
        }
        if !self.profile.overrides.is_empty()
            && ui
                .button(format!("↺ Borrar mis {} decisiones", self.profile.overrides.len()))
                .on_hover_text("Volver a decidir todo solo por el orden de la lista")
                .clicked()
        {
            actions.push(Action::ClearAllOverrides);
        }
        ui.separator();

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // Avisos.
            for p in &a.mergeable {
                ui.label(RichText::new(format!("⚠ {p}: archivo combinable; solo se usa el de un addon y el otro puede fallar.")).color(YELLOW));
            }
            for g in &a.split_models {
                ui.label(RichText::new(format!("⚠ El modelo {g} quedó con piezas de addons distintos: puede verse mal o crashear.")).color(YELLOW));
            }
            for p in &a.unused_overrides {
                ui.label(RichText::new(format!("ℹ La decisión para {p} ya no aplica.")).weak());
            }

            for (gi, g) in a.groups.iter().enumerate() {
                let losers: Vec<String> = g.losers.iter().map(|l| self.display_name(l)).collect();
                let header = format!(
                    "{} archivos: gana {}  —  pierde {}",
                    g.files.len(),
                    self.display_name(&g.winner),
                    losers.join(", ")
                );
                egui::CollapsingHeader::new(header).id_salt(("group", gi, &g.winner, &g.losers)).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for l in &g.losers {
                            if ui
                                .button(format!("Que gane {} en estos {}", self.display_name(l), g.files.len()))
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
                                && ui.small_button("↺").on_hover_text("Quitar mi decisión").clicked()
                            {
                                actions.push(Action::ClearOverride(f.path.clone()));
                            }
                            ui.label(RichText::new(&f.path).monospace().small());
                        });
                    }
                    if g.files.len() > MAX_ROWS {
                        ui.label(RichText::new(format!("… y {} más", g.files.len() - MAX_ROWS)).weak());
                    }
                });
            }
        });
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        // Tarea en curso.
        if let Some(job) = &self.job {
            let (done, total, current) = job
                .progress
                .lock()
                .map(|p| (p.done, p.total, p.current.clone()))
                .unwrap_or_default();
            ui.horizontal(|ui| {
                ui.spinner();
                ui.strong(&job.title);
                let frac = if total > 0 { done as f32 / total as f32 } else { 0.0 };
                ui.add(egui::ProgressBar::new(frac).text(format!("{done} / {total}")).desired_width(260.0));
                if job.cancellable && ui.button("Cancelar").clicked() {
                    job.cancel.store(true, Ordering::Relaxed);
                }
            });
            ui.label(RichText::new(short(&current, 120)).small().weak());
            ui.separator();
        }

        let busy = self.job.is_some();
        let game = self.game.as_ref();
        let status = game.and_then(|g| g.status.as_ref()).and_then(|s| s.as_ref().ok());
        let running = status.is_some_and(|s| s.running);
        let active = self.profile.addons.iter().filter(|r| r.enabled).count();
        let broken_active = self.analysis.as_ref().is_some_and(|a| {
            self.profile.addons.iter().any(|r| r.enabled && a.broken.contains_key(&r.id))
        });

        // Avisos del juego.
        if let Some(s) = status {
            if s.pak_present && !s.gameinfo_line {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("⚠ Falta la línea en gameinfo.txt (¿Steam verificó o actualizó el juego?).").color(YELLOW));
                    if ui.add_enabled(!busy && !running, egui::Button::new("Re-aplicar")).clicked() {
                        actions.push(Action::Apply);
                    }
                });
            }
            if !s.double_loaded.is_empty() {
                let names: Vec<String> = s.double_loaded.iter().map(|id| self.display_name(id)).collect();
                ui.label(
                    RichText::new(format!(
                        "⚠ Siguen activos en el menú Complementos del juego y se cargarían dos veces: {}. \
                         Desactívalos en el juego.",
                        names.join(", ")
                    ))
                    .color(YELLOW),
                );
            }
        }

        let mut open_restore = false;
        ui.horizontal(|ui| {
            let can_apply = !busy && !running && active > 0 && !broken_active && self.installed_game().is_some();
            let apply_btn = egui::Button::new(RichText::new("▶ Aplicar al juego").size(18.0).strong())
                .min_size(egui::vec2(190.0, 36.0));
            let mut resp = ui.add_enabled(can_apply, apply_btn);
            resp = if running {
                resp.on_disabled_hover_text("Cierra Left 4 Dead 2 primero")
            } else if active == 0 {
                resp.on_disabled_hover_text("Activa al menos un addon")
            } else if broken_active {
                resp.on_disabled_hover_text("Hay addons activos que no se pueden abrir (en rojo): desactívalos o quítalos")
            } else {
                resp.on_hover_text("Genera el pak01 con los addons activos y lo registra en gameinfo.txt")
            };
            if resp.clicked() {
                actions.push(Action::Apply);
            }
            let can_restore = !busy && !running && self.installed_game().is_some();
            if ui
                .add_enabled(can_restore, egui::Button::new("Restaurar vanilla").min_size(egui::vec2(0.0, 36.0)))
                .on_hover_text("Quita la línea de gameinfo.txt: el juego vuelve a como estaba")
                .clicked()
            {
                open_restore = true;
            }
            if ui
                .add_enabled(!busy && active > 0 && !broken_active, egui::Button::new("Exportar a carpeta…").min_size(egui::vec2(0.0, 36.0)))
                .on_hover_text("Guarda los archivos fusionados sueltos en una carpeta, para revisarlos")
                .clicked()
            {
                actions.push(Action::Export);
            }

            ui.separator();
            ui.vertical(|ui| match game.map(|g| &g.game) {
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Buscando Left 4 Dead 2…");
                    });
                }
                Some(Err(e)) => {
                    ui.label(RichText::new(format!("✖ {e}")).color(RED));
                    ui.label(RichText::new("Elige la carpeta del juego en ⚙ Configuración.").small());
                }
                Some(Ok(g)) => {
                    ui.label(RichText::new(format!("Juego: {}", g.root.display())).small());
                    if let Some(s) = status {
                        ui.horizontal(|ui| {
                            dot(ui, !s.running, if s.running { "L4D2 abierto" } else { "L4D2 cerrado" });
                            dot(ui, s.gameinfo_line, "línea en gameinfo.txt");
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
            "Suelta los .vpk (o carpetas) para agregarlos",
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
            Dialog::Settings => {
                let game_root = self.profile.game_root.clone();
                window("Configuración").show(ctx, |ui| {
                    ui.strong("Carpeta de Left 4 Dead 2");
                    ui.label(
                        game_root
                            .as_ref()
                            .map_or("(se detecta sola)".into(), |p| p.display().to_string()),
                    );
                    ui.horizontal(|ui| {
                        if ui.button("Detectar").clicked() {
                            actions.push(Action::SetGameRoot(None));
                        }
                        if ui.button("Elegir carpeta…").clicked()
                            && let Some(p) = rfd::FileDialog::new().set_title("Carpeta \"Left 4 Dead 2\"").pick_folder()
                        {
                            actions.push(Action::SetGameRoot(Some(p)));
                        }
                    });
                    ui.add_space(8.0);
                    ui.strong("Carpeta de los mods (en la raíz del juego)");
                    let mut folder = self.profile.mods_folder.clone();
                    if ui.text_edit_singleline(&mut folder).changed() {
                        self.profile.mods_folder = folder;
                    }
                    ui.label(RichText::new("Si la cambias, primero usa Restaurar vanilla con el nombre viejo.").small().weak());
                    ui.add_space(8.0);
                    ui.strong("Tamaño de cada pak01_NNN.vpk");
                    let mut mb = self.profile.chunk_mb.unwrap_or(200);
                    if ui.add(egui::DragValue::new(&mut mb).range(16..=4000).suffix(" MB")).changed() {
                        self.profile.chunk_mb = Some(mb);
                    }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!("Perfil guardado en {}", Profile::path_for(&self.profile_name).display()))
                            .small()
                            .weak(),
                    );
                    ui.separator();
                    if ui.button("Cerrar").clicked() {
                        close = true;
                    }
                });
            }
            Dialog::NewProfile { name, copy } => {
                window("Nuevo perfil").show(ctx, |ui| {
                    ui.label("Nombre:");
                    ui.text_edit_singleline(name);
                    ui.checkbox(copy, "Copiar la lista del perfil actual");
                    let exists = Profile::list().iter().any(|n| n.eq_ignore_ascii_case(name));
                    let valid = profile::is_valid_profile_name(name) && !exists;
                    if !name.is_empty() && !valid {
                        ui.label(
                            RichText::new(if exists { "Ya existe un perfil con ese nombre." } else { "Usa letras, números, espacios, '-' o '_'." })
                                .color(RED),
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(valid, egui::Button::new("Crear")).clicked() {
                            actions.push(Action::CreateProfile(name.clone(), *copy));
                            close = true;
                        }
                        if ui.button("Cancelar").clicked() {
                            close = true;
                        }
                    });
                });
            }
            Dialog::DeleteProfile => {
                let name = self.profile_name.clone();
                window("Borrar perfil").show(ctx, |ui| {
                    ui.label(format!("¿Borrar el perfil \"{name}\"? Los .vpk y el juego no se tocan."));
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new("Borrar").color(RED)).clicked() {
                            actions.push(Action::DeleteProfile);
                            close = true;
                        }
                        if ui.button("Cancelar").clicked() {
                            close = true;
                        }
                    });
                });
            }
            Dialog::Restore { delete_paks } => {
                window("Restaurar vanilla").show(ctx, |ui| {
                    ui.label("Se quita la línea de l4d2mm de gameinfo.txt: el juego deja de cargar el pak01.");
                    ui.checkbox(delete_paks, "Borrar también el pak01 generado");
                    ui.horizontal(|ui| {
                        if ui.button("Restaurar").clicked() {
                            actions.push(Action::Restore(*delete_paks));
                            close = true;
                        }
                        if ui.button("Cancelar").clicked() {
                            close = true;
                        }
                    });
                });
            }
            Dialog::Import { items } => {
                window("Addons del juego").resizable(true).show(ctx, |ui| {
                    ui.label("Estos .vpk están en la carpeta de addons del juego y aún no están en la lista:");
                    ui.horizontal(|ui| {
                        if ui.small_button("Todos").clicked() {
                            items.iter_mut().for_each(|i| i.1 = true);
                        }
                        if ui.small_button("Ninguno").clicked() {
                            items.iter_mut().for_each(|i| i.1 = false);
                        }
                    });
                    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        for (p, on) in items.iter_mut() {
                            let parent = p.parent().and_then(|d| d.file_name()).map(|d| d.to_string_lossy()).unwrap_or_default();
                            let name = p.file_name().map(|f| f.to_string_lossy()).unwrap_or_default();
                            ui.checkbox(on, format!("{parent}/{name}"));
                        }
                    });
                    let chosen: Vec<PathBuf> = items.iter().filter(|i| i.1).map(|i| i.0.clone()).collect();
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!chosen.is_empty(), egui::Button::new(format!("Agregar {}", chosen.len()))).clicked() {
                            actions.push(Action::AddPaths(chosen));
                            close = true;
                        }
                        if ui.button("Cancelar").clicked() {
                            close = true;
                        }
                    });
                });
            }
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
    ui.label(RichText::new(format!("● {text}")).small().color(if ok { GREEN } else { YELLOW }));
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

/// Extensión real de una imagen según sus primeros bytes (las del workshop dicen .jpg y a veces son PNG o GIF).
fn image_ext(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG") {
        "png"
    } else if bytes.starts_with(b"GIF8") {
        "gif"
    } else {
        "jpg"
    }
}

/// Asa para arrastrar una fila (tres rayitas). Devuelve su respuesta (sensible a arrastre).
fn grip(ui: &mut egui::Ui, name: &str, enabled: bool, active: bool) -> egui::Response {
    let sense = if enabled { egui::Sense::drag() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(22.0, 36.0), sense);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, format!("Arrastrar {name}")));
    let color = if active || (enabled && resp.hovered()) {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    for dy in [-6.0, 0.0, 6.0] {
        let y = rect.center().y + dy;
        ui.painter()
            .hline(rect.center().x - 7.0..=rect.center().x + 7.0, y, egui::Stroke::new(2.0, color));
    }
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::Grab)
            .on_hover_text("Arrastra para cambiar la prioridad")
    } else {
        resp.on_hover_text("Borra la búsqueda para poder ordenar")
    }
}

/// Posición (0..=n) donde caería una fila soltada a la altura `y`.
fn drop_index(rows: &[(usize, egui::Rect)], y: Option<f32>, n: usize) -> usize {
    let Some(y) = y else { return n };
    rows.iter().find(|(_, r)| y < r.center().y).map_or(n, |(i, _)| *i)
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
            });
        }
        App {
            profile_name: MAIN_PROFILE.into(),
            saved: profile.clone(),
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
            dragging: None,
        }
    }

    fn harness(app: App) -> Harness<'static, App> {
        Harness::builder().with_size(egui::vec2(900.0, 500.0)).build_ui_state(
            |ui, app: &mut App| {
                // El entorno de test no trae fuentes de emoji: dibujar un cuadrito en su lugar.
                ui.ctx().set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
                let mut actions = Vec::new();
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
        let start = h.get_by_label(&format!("Arrastrar Addon {who}")).rect().center();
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
    fn arrastrar_el_primero_al_final() {
        let mut h = harness(test_app(&["a", "b", "c"]));
        h.run_steps(2);
        let c = h.get_by_label("Arrastrar Addon c").rect();
        drag(&mut h, "a", egui::pos2(c.center().x, c.bottom() + 15.0));
        assert_eq!(order(&h), ["b", "c", "a"]);
        assert!(h.state().dragging.is_none());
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
    fn indice_de_caida() {
        let r = |i: usize, top: f32| (i, egui::Rect::from_min_size(egui::pos2(0.0, top), egui::vec2(10.0, 40.0)));
        let rows = [r(0, 0.0), r(1, 40.0), r(2, 80.0)];
        assert_eq!(drop_index(&rows, Some(5.0), 3), 0);
        assert_eq!(drop_index(&rows, Some(30.0), 3), 1);
        assert_eq!(drop_index(&rows, Some(119.0), 3), 3);
        assert_eq!(drop_index(&rows, None, 3), 3);
    }
}
