//! Pestaña "Configuración" del panel derecho.

use super::*;

impl App {
    pub(super) fn settings_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let game_root = self.profile.game_root.clone();
        egui::ScrollArea::vertical().id_salt("settings").auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(4.0);
            self.language_card(ui);

            ui.add_space(theme::GAP);
            self.scale_card(ui);

            ui.add_space(theme::GAP);
            theme::card(ui, t!("Carpeta de Left 4 Dead 2", "Left 4 Dead 2 folder"), |ui| {
                let shown = game_root.as_ref().map_or(t!("(se detecta sola)", "(detected automatically)").into(), |p| p.display().to_string());
                ui.add(egui::Label::new(RichText::new(shown).monospace()).wrap());
                ui.horizontal_wrapped(|ui| {
                    if ui.button(t!("Detectar", "Detect")).on_hover_text(t!("Buscarla en las bibliotecas de Steam", "Look for it in the Steam libraries")).clicked() {
                        actions.push(Action::SetGameRoot(None));
                    }
                    if ui.button(t!("Elegir carpeta…", "Choose folder…")).clicked()
                        && let Some(p) = rfd::FileDialog::new().set_title(t!("Carpeta \"Left 4 Dead 2\"", "\"Left 4 Dead 2\" folder")).pick_folder()
                    {
                        actions.push(Action::SetGameRoot(Some(p)));
                    }
                    if let Some(root) = &game_root
                        && ui.button(t!("📂 Abrir", "📂 Open")).clicked()
                    {
                        actions.push(Action::OpenDir(root.clone()));
                    }
                });
            });

            ui.add_space(theme::GAP);
            theme::card(ui, t!("Carpeta de los mods", "Mods folder"), |ui| {
                let mut folder = self.profile.mods_folder.clone();
                // Primero el botón (a la derecha) y el cuadro de texto usa lo que sobre: así nunca
                // pide más ancho del que hay (antes empujaba el panel hasta tapar la lista).
                let row = egui::vec2(ui.available_width(), theme::CONTROL_H);
                ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(root) = &game_root {
                        let dir = root.join(&self.profile.mods_folder);
                        if ui.add_enabled(dir.is_dir(), egui::Button::new(t!("📂 Abrir", "📂 Open"))).clicked() {
                            actions.push(Action::OpenDir(dir));
                        }
                    }
                    if ui.add(egui::TextEdit::singleline(&mut folder).desired_width(ui.available_width())).changed() {
                        // En Linux `Custom_Mods` y `custom_mods` son carpetas distintas y el juego busca en minúsculas.
                        if cfg!(not(windows)) {
                            folder = folder.to_lowercase();
                        }
                        self.profile.mods_folder = folder;
                    }
                });
                theme::help(
                    ui,
                    t!("Se crea en la raíz del juego (junto a left4dead2) y ahí va el pak01. \
                     Si le cambias el nombre, usa antes Restaurar vanilla con el nombre viejo.", "It is created in the game root (next to left4dead2) and the pak01 goes there. If you rename it, first use Restore vanilla with the old name."),
                );
            });

            ui.add_space(theme::GAP);
            theme::card(ui, t!("Tamaño de cada parte del pak01", "Size of each pak01 part"), |ui| {
                let mut mb = self.profile.chunk_mb.unwrap_or(200);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(egui::Slider::new(&mut mb, MIN_CHUNK_MB..=MAX_CHUNK_MB).suffix(" MB").logarithmic(true))
                        .changed()
                    {
                        self.profile.chunk_mb = Some(mb);
                    }
                    if ui
                        .add_enabled(mb != 200, egui::Button::new(t!("Restablecer", "Reset")))
                        .on_hover_text(t!("Volver a 200 MB (recomendado)", "Back to 200 MB (recommended)"))
                        .clicked()
                    {
                        self.profile.chunk_mb = None;
                    }
                });
                theme::help(
                    ui,
                    t!(
                        "El pak01 se reparte en archivos pak01_000.vpk, pak01_001.vpk… de este tamaño como máximo. \
                         Solo cambia en cuántos archivos se divide: el juego carga lo mismo e igual de rápido.",
                        "The pak01 is split into files pak01_000.vpk, pak01_001.vpk… of at most this size. \
                         It only changes how many files it is split into: the game loads the same thing just as fast."
                    ),
                );
                theme::help(
                    ui,
                    &tr!(
                        "200 MB es lo que usa la herramienta oficial de Valve (vpk.exe); no hace falta tocarlo. \
                         Rango: {MIN_CHUNK_MB} a {MAX_CHUNK_MB} MB.", "200 MB is what Valve's official tool (vpk.exe) uses; there is no need to change it. Range: {MIN_CHUNK_MB} to {MAX_CHUNK_MB} MB."
                    ),
                );
            });

            ui.add_space(theme::GAP);
            theme::card(ui, t!("Actualizaciones", "Updates"), |ui| {
                ui.label(tr!("Versión instalada: {}", "Installed version: {}", update::CURRENT));
                let mut on = self.check_updates;
                if ui.checkbox(&mut on, t!("Avisarme al abrir si hay una versión nueva", "Tell me on startup if there's a new version")).changed() {
                    self.set_check_updates(on);
                }
                ui.horizontal_wrapped(|ui| {
                    let busy = self.update_rx.is_some();
                    if ui.add_enabled(!busy, egui::Button::new(t!("Buscar ahora", "Check now"))).clicked() {
                        self.start_update_check(ui.ctx());
                    }
                    match (&self.update, busy) {
                        (_, true) => {
                            ui.spinner();
                        }
                        (Some(Ok(Some(v))), _) => {
                            if ui.link(tr!("Hay una versión nueva: {}", "A new version is available: {}", v.tag)).clicked() {
                                actions.push(Action::OpenUrl(v.url.clone()));
                            }
                        }
                        (Some(Ok(None)), _) => {
                            ui.label(RichText::new(t!("✓ Estás al día", "✓ You're up to date")).color(theme::OK));
                        }
                        (Some(Err(e)), _) => {
                            ui.label(RichText::new(tr!("No se pudo consultar: {e}", "Couldn't check: {e}")).color(theme::WARN));
                        }
                        (None, _) => {}
                    }
                });
                theme::help(
                    ui,
                    t!("Solo pregunta a github.com cuál es la última versión publicada; no envía nada tuyo. \
                     La app nunca se actualiza sola: tú decides si descargas la nueva.", "It only asks github.com which is the latest published version; it sends nothing about you. The app never updates itself: you decide whether to download the new one."),
                );
            });

            ui.add_space(theme::GAP);
            theme::card(ui, t!("Perfiles y registro", "Profiles and log"), |ui| {
                let path = Profile::path_for(&self.profile_name);
                ui.add(egui::Label::new(RichText::new(path.display().to_string()).monospace()).wrap());
                ui.horizontal_wrapped(|ui| {
                    if let Some(dir) = path.parent()
                        && ui.button(t!("📂 Abrir carpeta", "📂 Open folder")).clicked()
                    {
                        actions.push(Action::OpenDir(dir.to_path_buf()));
                    }
                    let log = crate::log::path();
                    if ui
                        .add_enabled(log.is_file(), egui::Button::new(t!("📄 Abrir registro (log)", "📄 Open log")))
                        .on_hover_text(t!("Lo que pasó en la app, con fecha y hora. Útil para reportar un problema.", "What happened in the app, with date and time. Useful to report a problem."))
                        .clicked()
                    {
                        actions.push(Action::OpenDir(log));
                    }
                });
                theme::help(ui, t!("Los cambios se guardan solos al momento.", "Changes are saved automatically right away."));
            });

            ui.add_space(theme::GAP);
            if ui.button(t!("Volver a Conflictos", "Back to Conflicts")).clicked() {
                self.right_tab = RightTab::Conflicts;
            }
        });
    }

    /// "Idioma / Language": siempre en los dos idiomas, para que se encuentre aunque no se entienda el actual.
    fn language_card(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, "Idioma · Language", |ui| {
            ui.horizontal(|ui| {
                let gap = ui.spacing().item_spacing.x;
                let w = ((ui.available_width() - gap) / 2.0).max(80.0);
                for lang in [Lang::Es, Lang::En] {
                    let on = i18n::get() == lang;
                    let button =
                        egui::Button::new(lang.native_name()).selected(on).min_size(egui::vec2(w, theme::CONTROL_H));
                    if ui.add(button).clicked() && !on {
                        self.set_language(lang);
                    }
                }
            });
        });
    }

    /// Botón de idioma de la barra de arriba.
    pub(super) fn language_menu(&mut self, ui: &mut egui::Ui) {
        let current = i18n::get();
        let other = if current == Lang::Es { Lang::En } else { Lang::Es };
        if ui
            .button(format!("🌐 {}", current.code().to_uppercase()))
            .on_hover_text(format!("{} → {}", current.native_name(), other.native_name()))
            .clicked()
        {
            self.set_language(other);
        }
    }

    fn scale_card(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, t!("Tamaño de la interfaz", "Interface size"), |ui| {
            let ctx = ui.ctx().clone();
            let current = ctx.zoom_factor();
            let mut pct = (self.scale_draft.unwrap_or(current) * 100.0).round();
            // Arriba los tres tamaños rápidos, del mismo ancho y llenando la fila.
            ui.horizontal(|ui| {
                let gap = ui.spacing().item_spacing.x;
                let w = ((ui.available_width() - 2.0 * gap) / 3.0).max(60.0);
                for (label, value) in [
                    (t!("Chico · 80 %", "Small · 80 %"), 0.8),
                    (t!("Normal · 90 %", "Normal · 90 %"), DEFAULT_SCALE),
                    (t!("Grande · 100 %", "Large · 100 %"), 1.0),
                ] {
                    let on = (current - value).abs() < 0.001 && self.scale_draft.is_none();
                    let button = egui::Button::new(label).selected(on).min_size(egui::vec2(w, theme::CONTROL_H));
                    if ui.add(button).clicked() {
                        ctx.set_zoom_factor(value);
                    }
                }
            });
            // Abajo el ajuste fino, a todo lo ancho.
            ui.horizontal(|ui| {
                ui.label(t!("Ajuste fino:", "Fine tune:"));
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
            theme::help(
                ui,
                t!(
                    "También con Ctrl + y Ctrl − (Ctrl+0 vuelve a Normal). Se recuerda al cerrar.",
                    "Also with Ctrl + and Ctrl − (Ctrl+0 goes back to Normal). It's remembered when you close the app."
                ),
            );
        });
    }
}
