//! Compartir el perfil (código o archivo) e importar el de un amigo.

use std::path::PathBuf;

use eframe::egui::{self, RichText};
use l4d2mm_core::profile::{self, Profile};
use l4d2mm_core::share::SharedProfile;
use l4d2mm_core::steam::GameInstall;

use super::Action;
use crate::{sys, theme};

/// Ventana "Importar perfil de un amigo".
pub(super) struct ImportShared {
    text: String,
    /// Texto ya revisado (para no volver a leerlo en cada cuadro).
    checked: String,
    parsed: Option<Result<SharedProfile, String>>,
    found: Vec<Option<PathBuf>>,
    name: String,
}

impl ImportShared {
    pub fn new(text: String) -> Self {
        Self { text, checked: String::new(), parsed: None, found: Vec::new(), name: "De un amigo".into() }
    }

    fn check(&mut self, current: &Profile, game: Option<&GameInstall>) {
        self.checked = self.text.clone();
        self.parsed =
            (!self.text.trim().is_empty()).then(|| SharedProfile::parse(&self.text).map_err(|e| e.to_string()));
        self.found = match &self.parsed {
            Some(Ok(s)) => s.locate(current, game),
            _ => Vec::new(),
        };
    }

    /// Dibuja la ventana. Devuelve `true` al cerrarla.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        current: &Profile,
        game: Option<&GameInstall>,
        actions: &mut Vec<Action>,
    ) -> bool {
        if self.text != self.checked {
            self.check(current, game);
        }
        let mut close = false;
        let mut open = true;
        egui::Window::new("Importar perfil de un amigo")
            .open(&mut open)
            .collapsible(false)
            .default_width(560.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label("Pega aquí el código que te pasaron (empieza con MML4D2-1.) o abre el archivo .json:");
                ui.add(
                    egui::TextEdit::multiline(&mut self.text)
                        .hint_text("MML4D2-1.…")
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
                ui.horizontal(|ui| {
                    if ui.button("📂 Abrir archivo…").clicked()
                        && let Some(p) = rfd::FileDialog::new().add_filter("Perfil compartido", &["json"]).pick_file()
                    {
                        match std::fs::read_to_string(&p) {
                            Ok(t) => self.text = t,
                            Err(e) => self.parsed = Some(Err(format!("No se pudo leer {}: {e}", p.display()))),
                        }
                    }

                });
                ui.separator();
                match &self.parsed {
                    None => {
                        theme::help(ui, "Solo se comparten addons del Steam Workshop, con su orden, grupos y decisiones.");
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(format!("× {e}")).color(theme::ERROR));
                    }
                    Some(Ok(s)) => {
                        let have = self.found.iter().filter(|f| f.is_some()).count();
                        let missing = s.addons.len() - have;
                        ui.label(format!("{} addons: tienes {have}, te faltan {missing}.", s.addons.len()));
                        egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                            for (i, (a, f)) in s.addons.iter().zip(&self.found).enumerate() {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(format!("{:>2}", i + 1)).monospace().weak());
                                    if f.is_some() {
                                        ui.label(RichText::new("✓").strong().color(theme::OK)).on_hover_text("Ya lo tienes");
                                    } else {
                                        ui.label(RichText::new("×").strong().color(theme::ERROR)).on_hover_text("Te falta");
                                    }
                                    let name = a.title.clone().unwrap_or_else(|| a.workshop_id.clone());
                                    let mut t = RichText::new(name);
                                    if !a.enabled {
                                        t = t.weak();
                                    }
                                    ui.add(egui::Label::new(t).truncate());
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let label = if f.is_some() { "🌐 Ver" } else { "🌐 Suscribirse" };
                                        if ui.button(label).on_hover_text("Abre su página del Workshop en Steam").clicked()
                                        {
                                            actions.push(Action::OpenUrl(sys::workshop_url(&a.workshop_id)));
                                        }
                                        if !a.enabled {
                                            ui.label(RichText::new("(desactivado)").small().weak());
                                        }
                                    });
                                });
                            }
                        });
                        if missing > 0 {
                            theme::help(
                                ui,
                                "Suscríbete a los que faltan y abre el juego para que Steam los descargue; \
                                 luego pulsa «Volver a buscar». También puedes crear el perfil ya y agregarlos después.",
                            );
                            if ui.button("🔄 Volver a buscar").clicked() {
                                self.checked.clear();
                            }
                        }
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label("Nombre del perfil nuevo:");
                            ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(200.0));
                        });
                        let exists = Profile::list().iter().any(|n| n.eq_ignore_ascii_case(&self.name));
                        let valid = profile::is_valid_profile_name(&self.name) && !exists;
                        if !valid {
                            ui.label(
                                RichText::new(if exists {
                                    "Ya existe un perfil con ese nombre."
                                } else {
                                    "Usa letras, números, espacios, '-' o '_'."
                                })
                                .color(theme::ERROR),
                            );
                        }
                        ui.horizontal(|ui| {
                            let text = format!("Crear perfil con {have} addons");
                            if ui.add_enabled(valid && have > 0, theme::primary(&text)).clicked() {
                                let (p, failed) = s.to_profile(&self.found, current);
                                actions.push(Action::CreateFromShared(self.name.clone(), Box::new(p), failed));
                                close = true;
                            }
                            if ui.button("Cancelar").clicked() {
                                close = true;
                            }
                        });
                    }
                }
            });
        close || !open
    }
}
