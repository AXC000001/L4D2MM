//! Pestaña "Detalles": todo sobre el addon seleccionado.

use std::collections::{BTreeMap, HashSet};

use super::*;
use crate::sys;
use l4d2mm_core::addon;

const FILE_ROW_H: f32 = 22.0;
/// Alto de la lista de archivos: por defecto y límites al arrastrar su borde.
pub(super) const FILES_DEFAULT_H: f32 = 320.0;
pub(super) const FILES_MIN_H: f32 = 120.0;
pub(super) const FILES_MAX_H: f32 = 3000.0;

impl App {
    pub(super) fn details_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(i) = self.selected.as_deref().and_then(|id| self.pos(id)) else {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(t!(
                        "Haz clic en un addon de la lista para ver sus detalles.",
                        "Click an addon in the list to see its details."
                    ))
                    .weak(),
                );
            });
            return;
        };
        let r = self.profile.addons[i].clone();
        let details = match &self.details {
            Some((id, DetailsState::Ready(d))) if *id == r.id => Some(d),
            _ => None,
        };

        let mut file_filter = std::mem::take(&mut self.details_filter);
        let mut files_h = self.files_height;
        let mut save_h = false;
        // Se saca para poder dibujarla mientras se lee el resto de `self`.
        let mut preview = self.preview.take().filter(|p| p.addon == r.id);
        let previewing = preview.as_ref().map(|p| p.path.clone());
        egui::ScrollArea::vertical().id_salt("details").auto_shrink([false, false]).show(ui, |ui| {
            if self.picked.len() > 1 {
                ui.label(
                    RichText::new(tr!(
                        "Hay {} addons seleccionados; aquí se ve el último que tocaste. \
                         Usa la barra de la lista para cambiarlos todos.", "There are {} addons selected; this shows the last one you touched. Use the list bar to change them all.",
                        self.picked.len()
                    ))
                    .small()
                    .weak(),
                );
            }
            // Foto grande.
            let thumb = self.thumbs.get(&r.id).and_then(Option::as_ref).cloned();
            if let Some(bytes) = thumb {
                let w = ui.available_width().min(420.0);
                ui.vertical_centered(|ui| {
                    ui.add(
                        egui::Image::from_bytes(
                            format!("bytes://thumb/{}.{}", r.id, list::image_ext(&bytes)),
                            egui::load::Bytes::Shared(bytes),
                        )
                        .max_size(egui::vec2(w, w * 9.0 / 16.0))
                        .corner_radius(6.0),
                    );
                });
                ui.add_space(6.0);
            }

            ui.heading(r.display_name());
            let mut by = Vec::new();
            if let Some(a) = &r.author {
                by.push(tr!("por {a}", "by {a}"));
            }
            if let Some(v) = details.and_then(|d| d.peek.version.as_ref()) {
                by.push(tr!("versión {v}", "version {v}"));
            }
            if !by.is_empty() {
                ui.label(RichText::new(by.join(" · ")).weak());
            }
            if let Some(g) = &r.group {
                ui.label(RichText::new(tr!("● Grupo: {g}", "● Group: {g}")).color(list::group_color(g)));
            }
            ui.label(
                RichText::new(tr!("Prioridad #{} · {} · {} archivos · {}", "Priority #{} · {} · {} files · {}",
                    i + 1,
                    if r.enabled { "activo" } else { "desactivado" },
                    r.files,
                    human(r.size)
                ))
                .small(),
            );

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let toggle = if r.enabled { t!("Desactivar", "Disable") } else { t!("Activar", "Enable") };
                if ui.button(toggle).clicked() {
                    actions.push(Action::Toggle(i, !r.enabled));
                }
                if ui.button(t!("📂 Abrir carpeta", "📂 Open folder")).clicked() {
                    actions.push(Action::Reveal(r.source.clone()));
                }
                if let Some(wid) = sys::workshop_id(&r.source)
                    && ui.button("🌐 Workshop").clicked()
                {
                    actions.push(Action::OpenUrl(sys::workshop_url(&wid)));
                }
            });
            ui.label(RichText::new(r.source.display().to_string().trim_start_matches(r"\\?\")).small().weak());
            ui.separator();

            // Con quién choca.
            let rivals = self.rivals(&r.id);
            ui.strong(t!("Conflictos", "Conflicts"));
            if !r.enabled {
                ui.label(RichText::new(t!("Está desactivado: no entra al pak01.", "It's disabled: it doesn't go into the pak01.")).weak());
            } else if rivals.is_empty() {
                ui.label(RichText::new(t!("✓ No choca con ningún addon activo.", "✓ No conflicts with any enabled addon.")).color(theme::OK));
            } else {
                for (other, (wins, loses)) in &rivals {
                    let name = self.display_name(other);
                    let mut parts = Vec::new();
                    if *wins > 0 {
                        parts.push(tr!("le gana {wins}", "beats it in {wins}"));
                    }
                    if *loses > 0 {
                        parts.push(tr!("pierde {loses}", "loses {loses}"));
                    }
                    ui.label(format!("• {name}: {}", parts.join(", ")));
                }
                if ui.button(t!("Ver estos conflictos", "See these conflicts")).clicked() {
                    actions.push(Action::ShowConflictsOf(r.id.clone()));
                }
            }

            // Descripción del addoninfo.
            if let Some(desc) = details.and_then(|d| d.peek.description.as_ref()) {
                ui.separator();
                ui.strong(t!("Descripción", "Description"));
                ui.label(desc);
            }

            // Archivos.
            ui.separator();
            match details {
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(t!("Leyendo archivos…", "Reading files…"));
                    });
                }
                Some(d) => {
                    let in_conflict: HashSet<&str> = self
                        .analysis
                        .iter()
                        .flat_map(|a| &a.groups)
                        .flat_map(|g| &g.files)
                        .filter(|f| f.addons.contains(&r.id))
                        .map(|f| f.path.as_str())
                        .collect();
                    let excluded = &r.excluded;
                    let title = if excluded.is_empty() {
                        tr!("Archivos ({})", "Files ({})", d.files.len())
                    } else {
                        tr!("Archivos ({} · ✂ {} excluidos)", "Files ({} · ✂ {} excluded)", d.files.len(), excluded.len())
                    };
                    egui::CollapsingHeader::new(title).id_salt("details_files").show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut file_filter)
                                .hint_text(t!("Filtrar archivos… (ej. sound/ o .vtf)", "Filter files… (e.g. sound/ or .vtf)"))
                                .desired_width(f32::INFINITY),
                        );
                        let f = file_filter.to_lowercase();
                        let rows: Vec<&(String, u64)> =
                            d.files.iter().filter(|(p, _)| f.is_empty() || p.contains(&f)).collect();
                        // Acciones de golpe sobre lo filtrado.
                        ui.horizontal_wrapped(|ui| {
                            let paths: Vec<String> =
                                rows.iter().map(|(p, _)| p.clone()).filter(|p| !addon::is_addon_metadata(p)).collect();
                            if !f.is_empty() {
                                let out = paths.iter().filter(|p| !excluded.contains(*p)).count();
                                if ui
                                    .add_enabled(out > 0, egui::Button::new(tr!("✂ Excluir estos {out}", "✂ Exclude these {out}")))
                                    .clicked()
                                {
                                    actions.push(Action::SetExcluded(
                                        r.id.clone(),
                                        with_models(&paths, &d.files),
                                        true,
                                    ));
                                }
                                let back = paths.iter().filter(|p| excluded.contains(*p)).count();
                                if ui
                                    .add_enabled(back > 0, egui::Button::new(tr!("Incluir estos {back}", "Include these {back}")))
                                    .clicked()
                                {
                                    actions.push(Action::SetExcluded(
                                        r.id.clone(),
                                        with_models(&paths, &d.files),
                                        false,
                                    ));
                                }
                            }
                            if !excluded.is_empty() && ui.button(t!("Incluir todos", "Include all")).clicked() {
                                actions.push(Action::SetExcluded(
                                    r.id.clone(),
                                    excluded.iter().cloned().collect(),
                                    false,
                                ));
                            }
                        });
                        theme::help(
                            ui,
                            t!("Quita la palomita para que ese archivo NO entre al pak01 (por ejemplo, quedarte con \
                             el modelo de un addon pero no con sus sonidos). Las piezas de un modelo \
                             (.mdl, .vvd, .vtx, .phy) se quitan juntas. ⚠ = otro addon también lo trae.", "Uncheck a file so it does NOT go into the pak01 (for example, to keep an addon's model but not its sounds). The pieces of a model (.mdl, .vvd, .vtx, .phy) are removed together. ⚠ = another addon also has it."),
                        );
                        egui::ScrollArea::vertical()
                            .id_salt("details_file_list")
                            .max_height(files_h)
                            .min_scrolled_height(files_h)
                            .show_rows(ui, FILE_ROW_H, rows.len(), |ui, range| {
                                ui.spacing_mut().interact_size.y = FILE_ROW_H;
                                for (path, size) in &rows[range] {
                                    ui.horizontal(|ui| {
                                        ui.set_height(FILE_ROW_H);
                                        let meta = addon::is_addon_metadata(path);
                                        let out = excluded.contains(path.as_str());
                                        let mut keep = !out && !meta;
                                        let cb = ui.add_enabled(!meta, egui::Checkbox::without_text(&mut keep));
                                        if cb.changed() {
                                            let paths = with_models(std::slice::from_ref(path), &d.files);
                                            actions.push(Action::SetExcluded(r.id.clone(), paths, !keep));
                                        }
                                        if meta {
                                            cb.on_disabled_hover_text(t!("Datos del addon: nunca entran al pak01", "Addon data: never goes into the pak01"));
                                        }
                                        let mut t = RichText::new(if in_conflict.contains(path.as_str()) {
                                            format!("⚠ {path}")
                                        } else {
                                            path.clone()
                                        })
                                        .monospace()
                                        .small();
                                        if out || meta {
                                            t = t.strikethrough().weak();
                                        } else if in_conflict.contains(path.as_str()) {
                                            t = t.color(theme::WARN);
                                        }
                                        if previewing.as_deref() == Some(path.as_str()) {
                                            t = t.strong().background_color(theme::CONTROL_HOVER);
                                        }
                                        if ui
                                            .add(egui::Label::new(t).truncate().sense(egui::Sense::click()))
                                            .on_hover_text(t!("Clic: vista previa", "Click: preview"))
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            actions.push(Action::Preview(Some(path.clone())));
                                        }
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.label(RichText::new(human(*size)).small().weak());
                                        });
                                    });
                                }
                            });
                        save_h = resize_handle(ui, &mut files_h);
                    });
                    if let Some(p) = &mut preview {
                        ui.separator();
                        if p.show(ui) {
                            actions.push(Action::Preview(None));
                        }
                    } else {
                        theme::help(ui, t!("Haz clic en un archivo para verlo (texturas, imágenes y textos).", "Click a file to view it (textures, images and text)."));
                    }
                }
            }
        });
        self.details_filter = file_filter;
        self.files_height = files_h;
        if self.preview.is_none() {
            self.preview = preview;
        }
        if save_h {
            GuiState::update(|s| s.files_height = Some(files_h));
        }
    }

    /// Addons con los que choca `id`: otro → (archivos que le gana, archivos que pierde).
    pub(super) fn rivals(&self, id: &str) -> BTreeMap<String, (usize, usize)> {
        let mut out: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        for g in self.analysis.iter().flat_map(|a| &a.groups) {
            let n = g.files.len();
            if g.winner == id {
                for l in &g.losers {
                    out.entry(l.clone()).or_default().0 += n;
                }
            } else if g.losers.iter().any(|l| l == id) {
                out.entry(g.winner.clone()).or_default().1 += n;
            }
        }
        out
    }
}

/// `paths` más las otras piezas de los modelos que toquen (un modelo sin su .vvd o .vtx se rompe).
fn with_models(paths: &[String], files: &[(String, u64)]) -> Vec<String> {
    let groups: HashSet<String> = paths.iter().filter_map(|p| l4d2mm_core::merge::model_group(p)).collect();
    let mut out: Vec<String> = paths.to_vec();
    if !groups.is_empty() {
        out.extend(
            files
                .iter()
                .map(|(p, _)| p)
                .filter(|p| l4d2mm_core::merge::model_group(p).is_some_and(|g| groups.contains(&g)))
                .cloned(),
        );
        out.sort();
        out.dedup();
    }
    out
}

/// Barra para cambiar el alto de la lista de archivos arrastrándola (doble clic = tamaño normal).
/// Devuelve `true` al soltarla (para guardar el alto).
fn resize_handle(ui: &mut egui::Ui, height: &mut f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 14.0), egui::Sense::click_and_drag());
    let active = resp.hovered() || resp.dragged();
    let color = if active { theme::TEXT } else { theme::BORDER };
    let c = rect.center();
    for dy in [-2.0, 2.0] {
        ui.painter().hline(c.x - 24.0..=c.x + 24.0, c.y + dy, egui::Stroke::new(1.5, color));
    }
    if resp.dragged() {
        *height = (*height + resp.drag_delta().y).clamp(FILES_MIN_H, FILES_MAX_H);
    }
    if resp.double_clicked() {
        *height = FILES_DEFAULT_H;
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::ResizeVertical).on_hover_text(t!(
        "Arrastra para hacer la lista más alta o más baja · doble clic = tamaño normal",
        "Drag to make the list taller or shorter · double-click = normal size"
    ));
    resp.drag_stopped() || resp.double_clicked()
}
