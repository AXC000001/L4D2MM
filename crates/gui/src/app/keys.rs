//! Atajos de teclado.

use eframe::egui::{Key, KeyboardShortcut, Modifiers};

use super::*;

pub(super) const UNDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
pub(super) const REDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Y);
const REDO_ALT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);
const FIND: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::F);
const SELECT_ALL: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::A);
const APPLY: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::D);
const RESTORE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::R);
const REFRESH: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F5);
/// Se atrapa antes que egui (que lo mandaría a 100 %) para volver al tamaño Normal.
const ZOOM_RESET: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Num0);

/// Texto de ayuda con todos los atajos.
pub(super) const HELP: &[(&str, &str)] = &[
    ("Ctrl+D", "Aplicar al juego"),
    ("Ctrl+R", "Restaurar vanilla (pide confirmación)"),
    ("F5", "Volver a leer los addons y el estado del juego"),
    ("Ctrl+Z", "Deshacer"),
    ("Ctrl+Y", "Rehacer"),
    ("Ctrl+F", "Buscar addon"),
    ("↑ / ↓", "Seleccionar el addon de arriba / abajo"),
    ("Alt+↑ / Alt+↓", "Subir / bajar lo seleccionado"),
    ("Espacio", "Activar / desactivar lo seleccionado"),
    ("Supr", "Quitar lo seleccionado de la lista"),
    ("Ctrl+clic", "Sumar o quitar un addon de la selección"),
    ("Mayús+clic, Mayús+↑/↓", "Seleccionar un rango"),
    ("Ctrl+A", "Seleccionar todos"),
    ("Esc", "Quitar la selección"),
    ("Doble clic", "Activar / desactivar un addon"),
    ("Arrastrar fila", "Cambiar la prioridad"),
    ("Ctrl + / Ctrl −", "Agrandar / achicar la interfaz"),
    ("Ctrl+0", "Tamaño Normal de la interfaz (90 %)"),
];

pub(super) fn search_id() -> egui::Id {
    egui::Id::unique("addon_search")
}

impl App {
    pub(super) fn keyboard(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let pressed = |s: KeyboardShortcut| ctx.input_mut(|i| i.consume_shortcut(&s));
        if pressed(FIND) {
            ctx.memory_mut(|m| m.request_focus(search_id()));
            return;
        }
        // Estos funcionan aunque se esté escribiendo (no chocan con ningún cuadro de texto).
        if pressed(APPLY) {
            if self.can_apply() && matches!(self.dialog, Dialog::None) {
                actions.push(Action::Apply);
            }
            return;
        }
        if pressed(RESTORE) {
            actions.push(Action::AskRestore);
            return;
        }
        if pressed(ZOOM_RESET) {
            ctx.set_zoom_factor(DEFAULT_SCALE);
            return;
        }
        if pressed(REFRESH) {
            actions.push(Action::Refresh);
            return;
        }
        // Mientras se escribe en un cuadro de texto, las teclas son del cuadro.
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        // Rehacer antes que Deshacer: Ctrl+Shift+Z también contiene Ctrl+Z.
        if pressed(REDO_ALT) || pressed(REDO) {
            actions.push(Action::Redo);
            return;
        }
        if pressed(UNDO) {
            actions.push(Action::Undo);
            return;
        }

        let n = self.profile.addons.len();
        let sel = self.selected.as_deref().and_then(|id| self.pos(id));
        let ids = self.selection_ids();
        let multi = self.picked.len() > 1;
        // Posición del primero seleccionado (para mover varios juntos).
        let first = ids.first().and_then(|id| self.pos(id));
        let key = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let id_at = |i: usize| self.profile.addons[i].id.clone();

        if pressed(SELECT_ALL) {
            if n > 0 {
                actions.push(Action::SelectIds(self.profile.addons.iter().map(|r| r.id.clone()).collect()));
            }
        } else if key(Modifiers::ALT, Key::ArrowUp) {
            if multi {
                if let Some(f) = first.filter(|&f| f > 0) {
                    actions.push(Action::MoveBlock(ids, f - 1));
                }
            } else if let Some(i) = sel.filter(|&i| i > 0) {
                actions.push(Action::Move(i, i - 1));
            }
            self.scroll_to_selected = true;
        } else if key(Modifiers::ALT, Key::ArrowDown) {
            if multi {
                if let Some(f) = first.filter(|&f| f + ids.len() < n) {
                    actions.push(Action::MoveBlock(ids, f + 1));
                }
            } else if let Some(i) = sel.filter(|&i| i + 1 < n) {
                actions.push(Action::Move(i, i + 1));
            }
            self.scroll_to_selected = true;
        } else if key(Modifiers::SHIFT, Key::ArrowUp) {
            if let Some(i) = sel.filter(|&i| i > 0) {
                actions.push(Action::Pick(id_at(i - 1), PickMode::Range));
                self.scroll_to_selected = true;
            }
        } else if key(Modifiers::SHIFT, Key::ArrowDown) {
            if let Some(i) = sel.filter(|&i| i + 1 < n) {
                actions.push(Action::Pick(id_at(i + 1), PickMode::Range));
                self.scroll_to_selected = true;
            }
        } else if key(Modifiers::NONE, Key::ArrowUp) {
            if n > 0 {
                let i = sel.map_or(n - 1, |i| i.saturating_sub(1));
                actions.push(Action::Select(Some(id_at(i))));
                self.scroll_to_selected = true;
            }
        } else if key(Modifiers::NONE, Key::ArrowDown) {
            if n > 0 {
                let i = sel.map_or(0, |i| (i + 1).min(n - 1));
                actions.push(Action::Select(Some(id_at(i))));
                self.scroll_to_selected = true;
            }
        } else if key(Modifiers::NONE, Key::Space) {
            if multi {
                // Si alguno está apagado, prender todos; si no, apagar todos.
                let on = ids.iter().any(|id| self.pos(id).is_some_and(|i| !self.profile.addons[i].enabled));
                actions.push(Action::SetEnabled(ids, on));
            } else if let Some(i) = sel {
                actions.push(Action::Toggle(i, !self.profile.addons[i].enabled));
            }
        } else if key(Modifiers::NONE, Key::Delete) {
            if multi {
                actions.push(Action::RemoveIds(ids));
            } else if let Some(i) = sel {
                actions.push(Action::Remove(i));
            }
        } else if key(Modifiers::NONE, Key::Escape) {
            self.drag = None;
            actions.push(Action::Select(None));
        }
    }
}
