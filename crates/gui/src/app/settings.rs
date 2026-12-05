//! Pestaña "Configuración" del panel derecho.

use super::*;

impl App {
    pub(super) fn settings_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let game_root = self.profile.game_root.clone();
        egui::ScrollArea::vertical().id_salt("settings").auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(4.0);
            self.scale_card(ui);

            ui.add_space(theme::GAP);
            theme::card(ui, "Carpeta de Left 4 Dead 2", |ui| {
                let shown = game_root.as_ref().map_or("(se detecta sola)".into(), |p| p.display().to_string());
                ui.add(egui::Label::new(RichText::new(shown).monospace()).wrap());
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Detectar").on_hover_text("Buscarla en las bibliotecas de Steam").clicked() {
                        actions.push(Action::SetGameRoot(None));
                    }
                    if ui.button("Elegir carpeta…").clicked()
                        && let Some(p) = rfd::FileDialog::new().set_title("Carpeta \"Left 4 Dead 2\"").pick_folder()
                    {
                        actions.push(Action::SetGameRoot(Some(p)));
                    }
                    if let Some(root) = &game_root
                        && ui.button("📂 Abrir").clicked()
                    {
                        actions.push(Action::OpenDir(root.clone()));
                    }
                });
            });

            ui.add_space(theme::GAP);
            theme::card(ui, "Carpeta de los mods", |ui| {
                let mut folder = self.profile.mods_folder.clone();
                // Primero el botón (a la derecha) y el cuadro de texto usa lo que sobre: así nunca
                // pide más ancho del que hay (antes empujaba el panel hasta tapar la lista).
                let row = egui::vec2(ui.available_width(), theme::CONTROL_H);
                ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(root) = &game_root {
                        let dir = root.join(&self.profile.mods_folder);
                        if ui.add_enabled(dir.is_dir(), egui::Button::new("📂 Abrir")).clicked() {
                            actions.push(Action::OpenDir(dir));
                        }
                    }
                    if ui.add(egui::TextEdit::singleline(&mut folder).desired_width(ui.available_width())).changed() {
                        self.profile.mods_folder = folder;
                    }
                });
                theme::help(
                    ui,
                    "Se crea en la raíz del juego (junto a left4dead2) y ahí va el pak01. \
                     Si le cambias el nombre, usa antes Restaurar vanilla con el nombre viejo.",
                );
            });

            ui.add_space(theme::GAP);
            theme::card(ui, "Tamaño de cada parte del pak01", |ui| {
                let mut mb = self.profile.chunk_mb.unwrap_or(200);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(egui::Slider::new(&mut mb, MIN_CHUNK_MB..=MAX_CHUNK_MB).suffix(" MB").logarithmic(true))
                        .changed()
                    {
                        self.profile.chunk_mb = Some(mb);
                    }
                    if ui
                        .add_enabled(mb != 200, egui::Button::new("Restablecer"))
                        .on_hover_text("Volver a 200 MB (recomendado)")
                        .clicked()
                    {
                        self.profile.chunk_mb = None;
                    }
                });
                theme::help(
                    ui,
                    "El pak01 se reparte en archivos pak01_000.vpk, pak01_001.vpk… de este tamaño como máximo. \
                     Solo cambia en cuántos archivos se divide: el juego carga lo mismo e igual de rápido.",
                );
                theme::help(
                    ui,
                    &format!(
                        "200 MB es lo que usa la herramienta oficial de Valve (vpk.exe); no hace falta tocarlo. \
                         Rango: {MIN_CHUNK_MB} a {MAX_CHUNK_MB} MB."
                    ),
                );
            });

            ui.add_space(theme::GAP);
            theme::card(ui, "Actualizaciones", |ui| {
                ui.label(format!("Versión instalada: {}", update::CURRENT));
                let mut on = self.check_updates;
                if ui.checkbox(&mut on, "Avisarme al abrir si hay una versión nueva").changed() {
                    self.set_check_updates(on);
                }
                ui.horizontal_wrapped(|ui| {
                    let busy = self.update_rx.is_some();
                    if ui.add_enabled(!busy, egui::Button::new("Buscar ahora")).clicked() {
                        self.start_update_check(ui.ctx());
                    }
                    match (&self.update, busy) {
                        (_, true) => {
                            ui.spinner();
                        }
                        (Some(Ok(Some(v))), _) => {
                            if ui.link(format!("Hay una versión nueva: {}", v.tag)).clicked() {
                                actions.push(Action::OpenUrl(v.url.clone()));
                            }
                        }
                        (Some(Ok(None)), _) => {
                            ui.label(RichText::new("✓ Estás al día").color(theme::OK));
                        }
                        (Some(Err(e)), _) => {
                            ui.label(RichText::new(format!("No se pudo consultar: {e}")).color(theme::WARN));
                        }
                        (None, _) => {}
                    }
                });
                theme::help(
                    ui,
                    "Solo pregunta a github.com cuál es la última versión publicada; no envía nada tuyo. \
                     La app nunca se actualiza sola: tú decides si descargas la nueva.",
                );
            });

            ui.add_space(theme::GAP);
            theme::card(ui, "Perfiles y registro", |ui| {
                let path = Profile::path_for(&self.profile_name);
                ui.add(egui::Label::new(RichText::new(path.display().to_string()).monospace()).wrap());
                ui.horizontal_wrapped(|ui| {
                    if let Some(dir) = path.parent()
                        && ui.button("📂 Abrir carpeta").clicked()
                    {
                        actions.push(Action::OpenDir(dir.to_path_buf()));
                    }
                    let log = crate::log::path();
                    if ui
                        .add_enabled(log.is_file(), egui::Button::new("📄 Abrir registro (log)"))
                        .on_hover_text("Lo que pasó en la app, con fecha y hora. Útil para reportar un problema.")
                        .clicked()
                    {
                        actions.push(Action::OpenDir(log));
                    }
                });
                theme::help(ui, "Los cambios se guardan solos al momento.");
            });

            ui.add_space(theme::GAP);
            if ui.button("Volver a Conflictos").clicked() {
                self.right_tab = RightTab::Conflicts;
            }
        });
    }

    fn scale_card(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, "Tamaño de la interfaz", |ui| {
            let ctx = ui.ctx().clone();
            let current = ctx.zoom_factor();
            let mut pct = (self.scale_draft.unwrap_or(current) * 100.0).round();
            // Arriba los tres tamaños rápidos, del mismo ancho y llenando la fila.
            ui.horizontal(|ui| {
                let gap = ui.spacing().item_spacing.x;
                let w = ((ui.available_width() - 2.0 * gap) / 3.0).max(60.0);
                for (label, value) in [("Chico · 80 %", 0.8), ("Normal · 90 %", DEFAULT_SCALE), ("Grande · 100 %", 1.0)]
                {
                    let on = (current - value).abs() < 0.001 && self.scale_draft.is_none();
                    let button = egui::Button::new(label).selected(on).min_size(egui::vec2(w, theme::CONTROL_H));
                    if ui.add(button).clicked() {
                        ctx.set_zoom_factor(value);
                    }
                }
            });
            // Abajo el ajuste fino, a todo lo ancho.
            ui.horizontal(|ui| {
                ui.label("Ajuste fino:");
                let value_box = 80.0;
                ui.spacing_mut().slider_width =
                    (ui.available_width() - value_box - ui.spacing().item_spacing.x).max(80.0);
                let resp = ui.add(
                    egui::Slider::new(&mut pct, MIN_SCALE * 100.0..=MAX_SCALE * 100.0)
                        .step_by(5.0)
                        .fixed_decimals(0)
                        .suffix(" %")
                        .trailing_fill(true),
                );
                // Mientras se arrastra solo cambia el número; al soltar se aplica
                // (si cambiara al instante, el deslizador se movería bajo el ratón).
                if resp.dragged() {
                    self.scale_draft = Some(pct / 100.0);
                } else if resp.drag_stopped() || resp.changed() {
                    self.scale_draft = None;
                    ctx.set_zoom_factor(pct / 100.0);
                }
            });
            theme::help(ui, "También con Ctrl + y Ctrl − (Ctrl+0 vuelve a Normal). Se recuerda al cerrar.");
        });
    }
}
