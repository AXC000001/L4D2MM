//! Lista de addons: filas, selección múltiple, grupos, arrastre en vivo y menú de clic derecho.

use super::*;
use crate::sys;

/// Fila(s) que se están arrastrando.
pub(super) struct Drag {
    /// Fila agarrada.
    pub from: usize,
    /// Distancia del puntero al borde de arriba de la fila al agarrarla.
    pub grab_dy: f32,
    /// Filas que se mueven juntas (la agarrada y, si estaba en la selección, las demás seleccionadas).
    pub block: Vec<usize>,
    /// Si se agarró el encabezado de un grupo: su nombre (se mueve el grupo entero).
    pub group: Option<String>,
}

struct RowOut {
    rect: egui::Rect,
    /// Altura del puntero si en este cuadro se empezó a arrastrar la fila.
    drag_start_y: Option<f32>,
}

/// Ancho a partir del cual los botones de agregar caben en la misma línea que el título.
const WIDE_HEADER: f32 = 1100.0;

impl App {
    pub(super) fn addons_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let n = self.profile.addons.len();
        let active = self.profile.addons.iter().filter(|r| r.enabled).count();
        let wide = ui.available_width() >= WIDE_HEADER;
        ui.horizontal(|ui| {
            ui.strong(tr!("Addons ({active} activos de {n})", "Addons ({active} enabled of {n})"));
            if n > 0 {
                if ui
                    .add_enabled(active < n, egui::Button::new(t!("Todos", "All")))
                    .on_hover_text(t!("Activar todos", "Enable all"))
                    .clicked()
                {
                    actions.push(Action::SetAll(true));
                }
                if ui
                    .add_enabled(active > 0, egui::Button::new(t!("Ninguno", "None")))
                    .on_hover_text(t!("Desactivar todos", "Disable all"))
                    .clicked()
                {
                    actions.push(Action::SetAll(false));
                }
                // Se queda abierto al elegir, para poder invertir con otro clic.
                let keep_open = egui::containers::menu::MenuConfig::new()
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                egui::containers::menu::MenuButton::new(t!("Ordenar…", "Sort…")).config(keep_open).ui(ui, |ui| {
                    ui.label(
                        RichText::new(t!(
                            "Cambia la prioridad de toda la lista. Clic otra vez = al revés. Ctrl+Z deshace.",
                            "Changes the priority of the whole list. Click again = reverse. Ctrl+Z undoes."
                        ))
                        .small()
                        .weak(),
                    );
                    for by in SortBy::ALL {
                        // La opción que ya está aplicada lleva ✔ y, al pulsarla, se invierte.
                        let current = self.sorted_as(by);
                        let (text, hover) = match current {
                            Some(rev) => (format!("✔ {}", by.label(rev)), tr!("Clic: {}", "Click: {}", by.label(!rev))),
                            None => (
                                format!("    {}", by.label(false)),
                                t!("Clic otra vez para invertir", "Click again to reverse").to_string(),
                            ),
                        };
                        let button = egui::Button::new(text).selected(current.is_some());
                        let useful = self.sort_matters(by);
                        if ui
                            .add_enabled(useful, button)
                            .on_hover_text(hover)
                            .on_disabled_hover_text(by.why_useless())
                            .clicked()
                        {
                            actions.push(Action::Sort(by, current == Some(false)));
                        }
                    }
                });
            }
            if wide {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.add_buttons(ui, true, actions);
                });
            }
        });
        if !wide {
            ui.horizontal(|ui| self.add_buttons(ui, false, actions));
        }
        ui.horizontal(|ui| {
            ui.label("🔍");
            ui.add(
                egui::TextEdit::singleline(&mut self.filter)
                    .id(keys::search_id())
                    .hint_text(t!("Buscar nombre o grupo… (Ctrl+F)", "Search name or group… (Ctrl+F)"))
                    .desired_width(220.0),
            );
            if !self.filter.is_empty()
                && ui.add(theme::icon("×")).on_hover_text(t!("Borrar búsqueda", "Clear search")).clicked()
            {
                self.filter.clear();
            }
            let with = self.analysis.as_ref().map_or(0, |a| a.per_addon.len());
            ui.checkbox(&mut self.only_conflicts, tr!("Solo con conflictos ({with})", "Only with conflicts ({with})"))
                .on_hover_text(t!(
                    "Mostrar solo los addons que chocan con otro",
                    "Show only addons that conflict with another"
                ));
            // Se recorta si no cabe (antes empujaba la lista y cortaba los botones de las filas).
            ui.add(
                egui::Label::new(
                    RichText::new(t!(
                        "Arriba gana · arrastra para ordenar · Ctrl/Mayús+clic = varios · clic derecho = más",
                        "Top wins · drag to reorder · Ctrl/Shift+click = several · right-click = more"
                    ))
                    .weak(),
                )
                .truncate(),
            );
        });
        if self.picked.len() > 1 {
            self.selection_bar(ui, actions);
        }
        ui.separator();

        if n == 0 {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(t!("No hay addons en este perfil.", "There are no addons in this profile."))
                        .size(theme::SIZE_BIG),
                );
                ui.label(t!(
                    "Arrastra archivos .vpk a esta ventana, o usa los botones de arriba.",
                    "Drag .vpk files onto this window, or use the buttons above."
                ));
            });
            return;
        }

        let filter = self.filter.to_lowercase();
        let only_conflicts = self.only_conflicts;
        let can_drag = filter.is_empty() && !only_conflicts;
        let drag = self
            .drag
            .as_ref()
            .filter(|d| can_drag && d.block.contains(&d.from) && d.block.iter().all(|&b| b < n))
            .map(|d| (d.from, d.grab_dy, d.block.clone(), d.group.clone()));
        if drag.is_none() {
            self.drag = None;
        }
        let pointer = ui.ctx().pointer_latest_pos();

        // Mientras se arrastra, la lista se muestra como quedaría al soltar aquí.
        let target = drag.as_ref().map(|(from, _, block, _)| {
            let k = block.len();
            // La fila agarrada va bajo el puntero; las demás del bloque, pegadas a ella.
            let j = block.iter().position(|b| b == from).unwrap_or(0);
            slot_index(&self.slots, pointer.map(|p| p.y), n).map(|p| p.saturating_sub(j)).unwrap_or(block[0]).min(n - k)
        });
        let order: Vec<usize> = match (&drag, target) {
            (Some((_, _, block, _)), Some(to)) => {
                let mut o: Vec<usize> = (0..n).filter(|i| !block.contains(i)).collect();
                o.splice(to..to, block.iter().copied());
                o
            }
            _ => (0..n).collect(),
        };
        let accent = ui.visuals().selection.bg_fill;

        // Los encabezados de grupo solo se ven con la lista completa (sin búsqueda ni filtro).
        let headers = can_drag;
        let (slots, started, started_group) = egui::ScrollArea::vertical()
            .id_salt("addons")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut slots = Vec::with_capacity(n);
                let mut started = None;
                let mut started_group = None;
                let mut prev_group: Option<&str> = None;
                let mut header_rect = egui::Rect::NOTHING;
                for (pos, &i) in order.iter().enumerate() {
                    let r = &self.profile.addons[i];
                    let group = r.group.as_deref().filter(|_| headers);
                    if let Some(g) = group
                        && prev_group != Some(g)
                    {
                        // Primer addon de un tramo del grupo: encabezado.
                        let run: Vec<usize> = order[pos..]
                            .iter()
                            .copied()
                            .take_while(|&j| self.profile.addons[j].group.as_deref() == Some(g))
                            .collect();
                        let placeholder = drag
                            .as_ref()
                            .is_some_and(|(_, _, block, dg)| dg.as_deref() == Some(g) && *block == sorted(&run));
                        let builder =
                            if placeholder { egui::UiBuilder::new().invisible() } else { egui::UiBuilder::new() };
                        let out =
                            ui.scope_builder(builder, |ui| self.group_header(ui, g, &run, true, false, actions)).inner;
                        if placeholder {
                            drop_hint(ui, out.rect, accent);
                        }
                        if let Some(y) = out.drag_start_y {
                            started_group = Some((sorted(&run), g.to_string(), y - out.rect.top()));
                        }
                        header_rect = out.rect;
                    }
                    prev_group = group;
                    if let Some(g) = group
                        && self.profile.collapsed.contains(g)
                    {
                        // Plegado: el addon "vive" en el encabezado (para saber dónde se suelta).
                        slots.push(header_rect);
                        continue;
                    }
                    if !filter.is_empty()
                        && !r.display_name().to_lowercase().contains(&filter)
                        && !r.id.to_lowercase().contains(&filter)
                        && !r.group.as_ref().is_some_and(|g| g.to_lowercase().contains(&filter))
                    {
                        continue;
                    }
                    if only_conflicts && !self.analysis.as_ref().is_some_and(|a| a.per_addon.contains_key(&r.id)) {
                        continue;
                    }
                    let placeholder = drag.as_ref().is_some_and(|(_, _, block, _)| block.contains(&i));
                    let builder = if placeholder { egui::UiBuilder::new().invisible() } else { egui::UiBuilder::new() };
                    let out =
                        ui.scope_builder(builder, |ui| self.addon_row(ui, i, pos, can_drag, false, actions)).inner;
                    if placeholder {
                        drop_hint(ui, out.rect, accent);
                    } else if let Some(g) = group {
                        // Rayita del color del grupo a la izquierda de sus addons.
                        let r = out.rect;
                        ui.painter().rect_filled(
                            egui::Rect::from_min_max(r.left_top(), egui::pos2(r.left() + 4.0, r.bottom())),
                            egui::CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 },
                            group_color(g),
                        );
                    }
                    if let Some(y) = out.drag_start_y {
                        started = Some((i, y - out.rect.top()));
                    }
                    slots.push(out.rect);
                    ui.separator();
                }
                // Cerca del borde de arriba/abajo, desplazar la lista sola.
                if drag.is_some()
                    && let Some(p) = pointer
                {
                    let clip = ui.clip_rect();
                    let edge = 48.0;
                    if p.y < clip.top() + edge {
                        ui.scroll_with_delta(egui::vec2(0.0, 10.0));
                    } else if p.y > clip.bottom() - edge {
                        ui.scroll_with_delta(egui::vec2(0.0, -10.0));
                    }
                }
                (slots, started, started_group)
            })
            .inner;

        self.scroll_to_selected = false;
        if can_drag {
            self.slots = slots;
        }
        if let Some((from, grab_dy)) = started {
            let id = self.profile.addons[from].id.clone();
            // Si agarras uno de varios seleccionados, se mueven todos juntos.
            let block = if self.picked.contains(&id) {
                (0..n).filter(|&j| self.is_selected(&self.profile.addons[j].id)).collect()
            } else {
                actions.push(Action::Select(Some(id)));
                vec![from]
            };
            self.drag = Some(Drag { from, grab_dy, block, group: None });
        }
        if let Some((block, g, grab_dy)) = started_group
            && let Some(&from) = block.first()
        {
            self.drag = Some(Drag { from, grab_dy, block, group: Some(g) });
        }
        let (Some((from, grab_dy, block, dgroup)), Some(to)) = (drag, target) else { return };
        let j = block.iter().position(|&b| b == from).unwrap_or(0);

        // La fila agarrada flota bajo el puntero.
        let ctx = ui.ctx().clone();
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        if let (Some(p), Some(first)) = (pointer, self.slots.first().copied()) {
            egui::Area::new(egui::Id::unique("addon_drag_float"))
                .order(egui::Order::Tooltip)
                .fixed_pos(egui::pos2(first.left(), p.y - grab_dy))
                .interactable(false)
                .show(&ctx, |ui| {
                    egui::Frame::popup(ui.style()).inner_margin(egui::Margin::ZERO).show(ui, |ui| {
                        ui.set_width(first.width());
                        let mut ignored = Vec::new();
                        if let Some(g) = &dgroup {
                            self.group_header(ui, g, &block, false, true, &mut ignored);
                        } else {
                            self.addon_row(ui, from, to + j, false, true, &mut ignored);
                        }
                        if block.len() > 1 && dgroup.is_none() {
                            ui.label(
                                RichText::new(tr!(
                                    "   + {} más seleccionados",
                                    "   + {} more selected",
                                    block.len() - 1
                                ))
                                .strong(),
                            );
                        }
                    });
                });
        }
        ctx.request_repaint();

        if ui.input(|i| i.pointer.any_released() || !i.pointer.primary_down()) {
            self.drag = None;
            if order.iter().enumerate().any(|(a, &b)| a != b) {
                let ids = block.iter().map(|&b| self.profile.addons[b].id.clone()).collect();
                actions.push(Action::MoveBlock(ids, to));
            }
        }
    }

    /// Encabezado de un tramo de grupo: plegar/desplegar, activar todo, arrastrar el grupo entero.
    /// `run` = índices de sus addons. `floating` = copia que sigue al puntero.
    fn group_header(
        &self,
        ui: &mut egui::Ui,
        g: &str,
        run: &[usize],
        can_drag: bool,
        floating: bool,
        actions: &mut Vec<Action>,
    ) -> RowOut {
        let color = group_color(g);
        let collapsed = self.profile.collapsed.contains(g);
        let ids: Vec<String> = run.iter().map(|&j| self.profile.addons[j].id.clone()).collect();
        let on = run.iter().filter(|&&j| self.profile.addons[j].enabled).count();
        let sense = if floating {
            egui::Sense::hover()
        } else if can_drag {
            egui::Sense::click_and_drag()
        } else {
            egui::Sense::click()
        };
        let scope = ui.scope_builder(egui::UiBuilder::new().sense(sense), |ui| {
            let hovered = !floating && ui.response().hovered();
            let fill = if hovered { Color32::from_rgb(40, 36, 33) } else { Color32::from_rgb(33, 30, 28) };
            egui::Frame::new()
                .fill(fill)
                .stroke(egui::Stroke::new(1.0, color.gamma_multiply(0.6)))
                .corner_radius(egui::CornerRadius::same(theme::RADIUS))
                .inner_margin(egui::Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let grip = grip(ui, g, can_drag && !floating, floating);
                        let start = if grip.drag_started() { grip.interact_pointer_pos().map(|p| p.y) } else { None };
                        let arrow = if collapsed { "▶" } else { "▼" };
                        let tip = if collapsed {
                            t!("Desplegar el grupo", "Expand the group")
                        } else {
                            t!("Plegar el grupo", "Collapse the group")
                        };
                        if ui
                            .add(egui::Button::new(RichText::new(arrow).color(color)).frame(false))
                            .on_hover_text(tip)
                            .clicked()
                        {
                            actions.push(Action::ToggleCollapsed(g.to_string()));
                        }
                        ui.add(egui::Label::new(RichText::new(g).strong().color(color)).selectable(false));
                        ui.add(
                            egui::Label::new(
                                RichText::new(tr!("{} addons · {on} activos", "{} addons · {on} enabled", run.len()))
                                    .weak(),
                            )
                            .selectable(false),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let mut all = on == run.len();
                            let cb = egui::Checkbox::new(&mut all, "").indeterminate(on > 0 && on < run.len());
                            if ui
                                .add(cb)
                                .on_hover_text(t!(
                                    "Activar / desactivar todo el grupo",
                                    "Enable / disable the whole group"
                                ))
                                .changed()
                            {
                                actions.push(Action::SetEnabled(ids.clone(), all));
                            }
                        });
                        start
                    })
                    .inner
                })
                .inner
        });
        let resp = scope.response;
        let rect = resp.rect;
        let mut drag_start_y = scope.inner;
        if !floating {
            if resp.drag_started() && drag_start_y.is_none() {
                drag_start_y = resp.interact_pointer_pos().map(|p| p.y);
            }
            if resp.clicked() {
                actions.push(Action::ToggleCollapsed(g.to_string()));
            }
            if can_drag && resp.hovered() && !ui.ctx().is_being_dragged(resp.id) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            let resp = resp.on_hover_text(t!(
                "Clic: plegar/desplegar · arrastra para mover todo el grupo · clic derecho = más",
                "Click: collapse/expand · drag to move the whole group · right-click = more"
            ));
            resp.context_menu(|ui| {
                ui.label(RichText::new(tr!("Grupo «{g}»", "Group “{g}”")).strong().color(color));
                ui.separator();
                if ui.button(t!("Seleccionar sus addons", "Select its addons")).clicked() {
                    actions.push(Action::SelectIds(ids.clone()));
                    ui.close();
                }
                if ui.button(t!("⤒ Mover arriba del todo", "⤒ Move to the top")).clicked() {
                    actions.push(Action::MoveBlock(ids.clone(), 0));
                    ui.close();
                }
                if ui.button(t!("⤓ Mover abajo del todo", "⤓ Move to the bottom")).clicked() {
                    actions.push(Action::MoveBlock(ids.clone(), usize::MAX));
                    ui.close();
                }
                ui.separator();
                if ui.button(t!("Plegar todos los grupos", "Collapse all groups")).clicked() {
                    actions.push(Action::SetAllCollapsed(true));
                    ui.close();
                }
                if ui.button(t!("Desplegar todos los grupos", "Expand all groups")).clicked() {
                    actions.push(Action::SetAllCollapsed(false));
                    ui.close();
                }
                ui.separator();
                if ui
                    .button(t!("Deshacer el grupo", "Ungroup"))
                    .on_hover_text(t!("Los addons se quedan donde están", "The addons stay where they are"))
                    .clicked()
                {
                    actions.push(Action::SetGroup(ids.clone(), None));
                    ui.close();
                }
            });
        }
        RowOut { rect, drag_start_y }
    }

    /// Botones de agregar addons. `rtl` = se dibujan de derecha a izquierda.
    fn add_buttons(&mut self, ui: &mut egui::Ui, rtl: bool, actions: &mut Vec<Action>) {
        let order: [u8; 3] = if rtl { [2, 1, 0] } else { [0, 1, 2] };
        for b in order {
            match b {
                0 => {
                    if ui.button(t!("📄 Agregar .vpk…", "📄 Add .vpk…")).clicked()
                        && let Some(files) = rfd::FileDialog::new().add_filter("Addon VPK", &["vpk"]).pick_files()
                    {
                        actions.push(Action::AddPaths(files));
                    }
                }
                1 => {
                    if ui.button(t!("📁 Agregar carpeta…", "📁 Add folder…")).clicked()
                        && let Some(dir) = rfd::FileDialog::new().pick_folder()
                    {
                        actions.push(Action::AddPaths(vec![dir]));
                    }
                }
                _ => {
                    let new = self.game.as_ref().map_or(0, |g| g.new_vpks.len());
                    let label = if new > 0 {
                        tr!("🎮 Del juego ({new} nuevos)", "🎮 From the game ({new} new)")
                    } else {
                        t!("🎮 Del juego", "🎮 From the game").into()
                    };
                    if ui
                        .add_enabled(new > 0, egui::Button::new(label))
                        .on_hover_text(t!(
                            "Elegir addons de left4dead2/addons y addons/workshop que aún no están en la lista",
                            "Choose addons from left4dead2/addons and addons/workshop that are not in the list yet"
                        ))
                        .clicked()
                        && let Some(g) = &self.game
                    {
                        self.dialog = Dialog::Import(import::ImportDialog::new(ui.ctx(), g.new_vpks.clone()));
                    }
                }
            }
        }
    }

    /// Barra con acciones para varios addons seleccionados.
    fn selection_bar(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let ids = self.selection_ids();
        theme::row_frame(true, false).inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(tr!("{} seleccionados:", "{} selected:", ids.len()));
                if ui.button(t!("Activar", "Enable")).clicked() {
                    actions.push(Action::SetEnabled(ids.clone(), true));
                }
                if ui.button(t!("Desactivar", "Disable")).clicked() {
                    actions.push(Action::SetEnabled(ids.clone(), false));
                }
                ui.menu_button(t!("Grupo…", "Group…"), |ui| self.group_menu(ui, &ids, actions));
                if ui
                    .button(t!("⤒ Arriba", "⤒ Top"))
                    .on_hover_text(t!("Mover arriba del todo", "Move to the top"))
                    .clicked()
                {
                    actions.push(Action::MoveBlock(ids.clone(), 0));
                }
                if ui
                    .button(t!("⤓ Abajo", "⤓ Bottom"))
                    .on_hover_text(t!("Mover abajo del todo", "Move to the bottom"))
                    .clicked()
                {
                    actions.push(Action::MoveBlock(ids.clone(), usize::MAX));
                }
                if ui
                    .button(RichText::new(t!("Quitar", "Remove")).color(theme::ERROR))
                    .on_hover_text(t!(
                        "Quitar de la lista (no borra los archivos)",
                        "Remove from the list (does not delete the files)"
                    ))
                    .clicked()
                {
                    actions.push(Action::RemoveIds(ids.clone()));
                }
                if ui.button(t!("× Deseleccionar", "× Deselect")).on_hover_text("Esc").clicked() {
                    actions.push(Action::Select(None));
                }
            });
        });
    }

    /// Dibuja la fila del addon `i` en la posición `pos`. `floating` = copia que sigue al puntero.
    fn addon_row(
        &self,
        ui: &mut egui::Ui,
        i: usize,
        pos: usize,
        can_drag: bool,
        floating: bool,
        actions: &mut Vec<Action>,
    ) -> RowOut {
        let n = self.profile.addons.len();
        let r = &self.profile.addons[i];
        let error = self.analysis.as_ref().and_then(|a| a.broken.get(&r.id));
        // Toda la fila se puede agarrar (no solo las rayitas); los botones de dentro siguen funcionando.
        let sense = if floating {
            egui::Sense::hover()
        } else if can_drag {
            egui::Sense::click_and_drag()
        } else {
            egui::Sense::click()
        };
        let selected = !floating && self.is_selected(&r.id);
        // Choques con el addon seleccionado (si hay uno solo y está activo):
        // (archivos que el seleccionado le gana a esta fila, archivos que esta fila le gana a él).
        let rival = self
            .selected
            .as_deref()
            .filter(|s| !floating && r.enabled && self.picked.len() <= 1 && *s != r.id)
            .filter(|s| self.pos(s).is_some_and(|j| self.profile.addons[j].enabled))
            .and_then(|s| self.rivals(s).get(&r.id).copied());

        let scope = ui.scope_builder(egui::UiBuilder::new().sense(sense), |ui| {
            let hovered = !floating && ui.response().hovered();
            theme::row_frame(selected || floating, hovered)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.set_min_height(40.0);
                        let g = grip(ui, r.display_name(), can_drag && !floating, floating);
                        let start = if g.drag_started() { g.interact_pointer_pos().map(|p| p.y) } else { None };
                        ui.add(egui::Label::new(RichText::new(format!("{:>2}", pos + 1)).monospace().weak()).selectable(false));
                        let mut on = r.enabled;
                        if ui.checkbox(&mut on, "").on_hover_text(t!("Usar este addon", "Use this addon")).changed() {
                            actions.push(Action::Toggle(i, on));
                        }
                        thumb_image(ui, &format!("thumb/{}", r.id), self.thumbs.get(&r.id).and_then(Option::as_ref));

                        // Primero lo de la derecha (botones y ⚠), así nunca se corta: el texto usa lo que sobre.
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(theme::icon("×")).on_hover_text(t!("Quitar de la lista (no borra el archivo)", "Remove from the list (does not delete the file)")).clicked() {
                                actions.push(Action::Remove(i));
                            }
                            if ui.add_enabled(i + 1 < n, theme::icon("▼")).on_hover_text(t!("Bajar", "Move down")).clicked() {
                                actions.push(Action::Move(i, i + 1));
                            }
                            if ui.add_enabled(i > 0, theme::icon("▲")).on_hover_text(t!("Subir", "Move up")).clicked() {
                                actions.push(Action::Move(i, i - 1));
                            }
                            if let Some((beaten, beats)) = rival {
                                // Verde: el seleccionado le gana · rojo: le gana al seleccionado.
                                if beats > 0 {
                                    ui.add(rival_chip(tr!("Le gana al seleccionado ({beats})", "Beats the selected one ({beats})"), theme::ERROR));
                                }
                                if beaten > 0 {
                                    ui.add(rival_chip(tr!("El seleccionado le gana ({beaten})", "The selected one beats it ({beaten})"), theme::OK));
                                }
                            } else if r.enabled
                                && let Some(c) = self.analysis.as_ref().and_then(|a| a.per_addon.get(&r.id))
                            {
                                let color = if c.loses > 0 { theme::WARN } else { ui.visuals().weak_text_color() };
                                ui.add(
                                    egui::Label::new(RichText::new(format!("⚠ {}", c.total())).small().color(color))
                                        .selectable(false),
                                )
                                .on_hover_text(tr!("Choca con otros addons en {} archivos: gana {} y pierde {}.\nHaz clic en la fila para ver con quién.", "Conflicts with other addons in {} files: wins {} and loses {}.\nClick the row to see with which.",
                                    c.total(),
                                    c.wins,
                                    c.loses
                                ));
                            }
                            let w = ui.available_width().max(40.0);
                            ui.allocate_ui_with_layout(egui::vec2(w, 40.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.set_width(w);
                                ui.horizontal(|ui| {
                                    // Con encabezados a la vista el chip sobra.
                                    if let Some(gname) = r.group.as_ref().filter(|_| !can_drag)
                                        && group_chip(ui, gname).clicked()
                                    {
                                        let members = self
                                            .profile
                                            .addons
                                            .iter()
                                            .filter(|x| x.group.as_ref() == Some(gname))
                                            .map(|x| x.id.clone())
                                            .collect();
                                        actions.push(Action::SelectIds(members));
                                    }
                                    let mut title = RichText::new(r.display_name()).strong();
                                    if !r.enabled {
                                        title = title.weak();
                                    }
                                    if error.is_some() {
                                        title = title.color(theme::ERROR);
                                    }
                                    ui.add(egui::Label::new(title).selectable(false).truncate());
                                });
                                let mut sub = tr!("{} · {} archivos · {}", "{} · {} files · {}", r.id, r.files, human(r.size));
                                if !r.excluded.is_empty() {
                                    sub.push_str(&tr!(" · ✂ {} excluidos", " · ✂ {} excluded", r.excluded.len()));
                                }
                                if let Some(a) = &r.author {
                                    sub = format!("{a} · {sub}");
                                }
                                ui.add(egui::Label::new(RichText::new(sub).small().weak()).selectable(false).truncate());
                                if let Some(e) = error {
                                    ui.add(egui::Label::new(RichText::new(format!("⚠ {e}")).small().color(theme::ERROR)).truncate());
                                }
                            });
                        });
                        start
                    })
                    .inner
                })
                .inner
        });
        let resp = scope.response;
        if let Some((beaten, beats)) = rival {
            let color = match (beaten > 0, beats > 0) {
                (true, false) => theme::OK,
                (false, true) => theme::ERROR,
                _ => theme::WARN,
            };
            ui.painter().rect_stroke(resp.rect, theme::RADIUS, egui::Stroke::new(2.0, color), egui::StrokeKind::Inside);
        }
        let mut drag_start_y = scope.inner;
        if !floating {
            if resp.drag_started() && drag_start_y.is_none() {
                drag_start_y = resp.interact_pointer_pos().map(|p| p.y);
            }
            let mods = ui.input(|i| i.modifiers);
            if resp.double_clicked() {
                actions.push(Action::Toggle(i, !r.enabled));
            } else if resp.clicked() {
                if mods.command {
                    actions.push(Action::Pick(r.id.clone(), PickMode::Toggle));
                } else if mods.shift {
                    actions.push(Action::Pick(r.id.clone(), PickMode::Range));
                } else {
                    actions.push(Action::Select(Some(r.id.clone())));
                }
            }
            if can_drag && resp.hovered() && !ui.ctx().is_being_dragged(resp.id) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            if selected && self.scroll_to_selected && self.selected.as_deref() == Some(r.id.as_str()) {
                ui.scroll_to_rect(resp.rect, None);
            }
            resp.context_menu(|ui| self.row_menu(ui, i, actions));
        }
        RowOut { rect: resp.rect, drag_start_y }
    }

    /// Menú de clic derecho de una fila (o de todos los seleccionados, si la fila es parte de ellos).
    fn row_menu(&self, ui: &mut egui::Ui, i: usize, actions: &mut Vec<Action>) {
        let n = self.profile.addons.len();
        let r = &self.profile.addons[i];
        if self.picked.len() > 1 && self.picked.contains(&r.id) {
            let ids = self.selection_ids();
            ui.label(RichText::new(tr!("{} addons seleccionados", "{} addons selected", ids.len())).strong());
            ui.separator();
            if ui.button(t!("⤒ Mover arriba del todo", "⤒ Move to the top")).clicked() {
                actions.push(Action::MoveBlock(ids.clone(), 0));
                ui.close();
            }
            if ui.button(t!("⤓ Mover abajo del todo", "⤓ Move to the bottom")).clicked() {
                actions.push(Action::MoveBlock(ids.clone(), usize::MAX));
                ui.close();
            }
            if ui.button(t!("Activarlos", "Enable them")).clicked() {
                actions.push(Action::SetEnabled(ids.clone(), true));
                ui.close();
            }
            if ui.button(t!("Desactivarlos", "Disable them")).clicked() {
                actions.push(Action::SetEnabled(ids.clone(), false));
                ui.close();
            }
            ui.menu_button(t!("Grupo", "Group"), |ui| self.group_menu(ui, &ids, actions));
            ui.separator();
            if ui.add(theme::danger(tr!("× Quitar {} de la lista", "× Remove {} from the list", ids.len()))).clicked()
            {
                actions.push(Action::RemoveIds(ids));
                ui.close();
            }
            return;
        }

        ui.label(RichText::new(r.display_name()).strong());
        ui.separator();
        if ui.button(t!("📂 Abrir carpeta contenedora", "📂 Open containing folder")).clicked() {
            actions.push(Action::Reveal(r.source.clone()));
            ui.close();
        }
        if let Some(id) = sys::workshop_id(&r.source)
            && ui.button(t!("🌐 Ver en el Steam Workshop", "🌐 View on the Steam Workshop")).clicked()
        {
            actions.push(Action::OpenUrl(sys::workshop_url(&id)));
            ui.close();
        }
        if ui.button(t!("📋 Copiar ruta del archivo", "📋 Copy file path")).clicked() {
            let path = r.source.display().to_string();
            ui.ctx().copy_text(path.strip_prefix(r"\\?\").unwrap_or(&path).to_string());
            ui.close();
        }
        ui.separator();
        if ui.add_enabled(i > 0, egui::Button::new(t!("⤒ Mover arriba del todo", "⤒ Move to the top"))).clicked() {
            actions.push(Action::Move(i, 0));
            ui.close();
        }
        if ui.add_enabled(i + 1 < n, egui::Button::new(t!("⤓ Mover abajo del todo", "⤓ Move to the bottom"))).clicked()
        {
            actions.push(Action::Move(i, n - 1));
            ui.close();
        }
        let toggle = if r.enabled { t!("Desactivar", "Disable") } else { t!("Activar", "Enable") };
        if ui.button(toggle).clicked() {
            actions.push(Action::Toggle(i, !r.enabled));
            ui.close();
        }
        ui.menu_button(t!("Grupo", "Group"), |ui| self.group_menu(ui, std::slice::from_ref(&r.id), actions));
        ui.separator();
        if ui.add(theme::danger(t!("× Quitar de la lista", "× Remove from the list"))).clicked() {
            actions.push(Action::Remove(i));
            ui.close();
        }
    }

    /// Submenú para poner `ids` en un grupo existente o nuevo, o sacarlos.
    fn group_menu(&self, ui: &mut egui::Ui, ids: &[String], actions: &mut Vec<Action>) {
        ui.label(
            RichText::new(t!(
                "Los grupos solo ordenan la lista: los addons del grupo quedan juntos.",
                "Groups only organize the list: the group's addons stay together."
            ))
            .small()
            .weak(),
        );
        let groups = self.profile.groups();
        for g in &groups {
            if ui.add(egui::Button::new(RichText::new(format!("● {g}")).color(group_color(g)))).clicked() {
                actions.push(Action::SetGroup(ids.to_vec(), Some(g.clone())));
                ui.close();
            }
        }
        if !groups.is_empty() {
            ui.separator();
        }
        // El texto del grupo nuevo vive en la memoria de egui (el menú no puede cambiar `self`).
        let text_id = egui::Id::unique("new_group_name");
        let mut text: String = ui.data(|d| d.get_temp(text_id)).unwrap_or_default();
        let mut create = false;
        ui.horizontal(|ui| {
            let edit = ui.add(
                egui::TextEdit::singleline(&mut text).hint_text(t!("Grupo nuevo…", "New group…")).desired_width(140.0),
            );
            create = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            create |= ui.add_enabled(!text.trim().is_empty(), egui::Button::new(t!("Crear", "Create"))).clicked();
        });
        if create && !text.trim().is_empty() {
            actions.push(Action::SetGroup(ids.to_vec(), Some(text.trim().to_string())));
            text.clear();
            ui.close();
        }
        ui.data_mut(|d| d.insert_temp(text_id, text));
        let in_group = ids.iter().any(|id| self.pos(id).is_some_and(|i| self.profile.addons[i].group.is_some()));
        if let Some(g) = ids.first().and_then(|id| self.pos(id)).and_then(|i| self.profile.addons[i].group.clone())
            && ui
                .button(tr!("Volver a juntar «{g}»", "Regroup “{g}”"))
                .on_hover_text(t!(
                    "Pone todo el grupo junto, donde está su primer addon",
                    "Puts the whole group together, where its first addon is"
                ))
                .clicked()
        {
            actions.push(Action::JoinGroup(g));
            ui.close();
        }
        if in_group && ui.button(t!("Sacar del grupo", "Remove from group")).clicked() {
            actions.push(Action::SetGroup(ids.to_vec(), None));
            ui.close();
        }
    }
}

/// Etiqueta de choque con el addon seleccionado.
fn rival_chip(text: String, color: Color32) -> egui::Label {
    egui::Label::new(RichText::new(text).small().strong().color(color)).selectable(false)
}

fn sorted(v: &[usize]) -> Vec<usize> {
    let mut v = v.to_vec();
    v.sort_unstable();
    v
}

/// Recuadro del hueco donde caerá lo que se arrastra.
fn drop_hint(ui: &egui::Ui, rect: egui::Rect, accent: Color32) {
    ui.painter().rect(
        rect.expand2(egui::vec2(0.0, 2.0)),
        6.0,
        accent.gamma_multiply(0.12),
        egui::Stroke::new(1.5, accent),
        egui::StrokeKind::Inside,
    );
}

/// Color fijo para cada nombre de grupo.
pub(super) fn group_color(name: &str) -> Color32 {
    const PALETTE: [Color32; 6] = [
        Color32::from_rgb(110, 170, 255),
        Color32::from_rgb(120, 210, 140),
        Color32::from_rgb(240, 170, 90),
        Color32::from_rgb(220, 120, 200),
        Color32::from_rgb(110, 210, 210),
        Color32::from_rgb(230, 220, 110),
    ];
    let h = name.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    PALETTE[h as usize % PALETTE.len()]
}

/// Etiqueta de grupo junto al título; al hacer clic se selecciona todo el grupo.
fn group_chip(ui: &mut egui::Ui, name: &str) -> egui::Response {
    let color = group_color(name);
    ui.add(egui::Button::new(RichText::new(name).small().color(Color32::BLACK)).fill(color).corner_radius(8.0).small())
        .on_hover_text(tr!(
            "Grupo «{name}». Clic: seleccionar todo el grupo (luego lo puedes arrastrar junto).",
            "Group “{name}”. Click: select the whole group (then you can drag it together)."
        ))
}

/// Miniatura en un recuadro fijo de 72×40 (o "VPK" si no hay). Al pasar el ratón se ve en grande.
/// `key` debe ser único por imagen.
pub(super) fn thumb_image(ui: &mut egui::Ui, key: &str, bytes: Option<&Arc<[u8]>>) -> egui::Response {
    let size = egui::vec2(72.0, 40.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().rect_filled(rect, 3.0, ui.visuals().faint_bg_color);
    let Some(bytes) = bytes else {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "VPK",
            egui::FontId::proportional(theme::SIZE_SMALL - 1.0),
            ui.visuals().weak_text_color(),
        );
        return resp;
    };
    let image = || {
        egui::Image::from_bytes(format!("bytes://{key}.{}", image_ext(bytes)), egui::load::Bytes::Shared(bytes.clone()))
    };
    // Centrada y sin deformar, aunque sea cuadrada o muy ancha.
    ui.put(rect, image().max_size(size).corner_radius(3.0));
    resp.on_hover_ui(|ui| {
        ui.add(image().max_size(egui::vec2(360.0, 360.0)).corner_radius(4.0));
    })
}

/// Extensión real de una imagen según sus primeros bytes (las del workshop dicen .jpg y a veces son PNG o GIF).
pub(super) fn image_ext(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG") {
        "png"
    } else if bytes.starts_with(b"GIF8") {
        "gif"
    } else {
        "jpg"
    }
}

/// Asa para arrastrar una fila (tres rayitas).
fn grip(ui: &mut egui::Ui, name: &str, enabled: bool, active: bool) -> egui::Response {
    let sense = if enabled { egui::Sense::drag() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(22.0, 36.0), sense);
    if !active {
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, enabled, tr!("Arrastrar {name}", "Drag {name}"))
        });
    }
    let color = if active || (enabled && resp.hovered()) {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    for dy in [-6.0, 0.0, 6.0] {
        let y = rect.center().y + dy;
        ui.painter().hline(rect.center().x - 7.0..=rect.center().x + 7.0, y, egui::Stroke::new(2.0, color));
    }
    if active {
        resp
    } else if enabled {
        resp.on_hover_cursor(egui::CursorIcon::Grab)
            .on_hover_text(t!("Arrastra para cambiar la prioridad", "Drag to change the priority"))
    } else {
        resp.on_hover_text(t!("Borra la búsqueda para poder ordenar", "Clear the search to be able to reorder"))
    }
}

/// Posición (0..n) del hueco bajo la altura `y`, según los huecos del cuadro anterior.
/// `None` si no hay datos de todas las filas.
pub(super) fn slot_index(slots: &[egui::Rect], y: Option<f32>, n: usize) -> Option<usize> {
    let y = y?;
    if slots.len() != n || n == 0 {
        return None;
    }
    Some(slots.iter().filter(|r| r.bottom() < y).count().min(n - 1))
}
