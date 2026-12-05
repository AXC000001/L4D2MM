//! Diálogo "Addons del juego": elegir .vpk de addons/ y addons/workshop/ viendo foto, título y autor.

use super::*;
use crate::sys;
use crate::work::Peek;

const ROW_H: f32 = 44.0;

pub(super) struct ImportDialog {
    items: Vec<Item>,
    rx: Receiver<(usize, Peek)>,
    loaded: usize,
    filter: String,
    only_checked: bool,
}

struct Item {
    path: PathBuf,
    checked: bool,
    peek: Option<Peek>,
}

impl Item {
    fn file_label(&self) -> String {
        let parent = self.path.parent().and_then(|d| d.file_name()).map(|d| d.to_string_lossy()).unwrap_or_default();
        let name = self.path.file_name().map(|f| f.to_string_lossy()).unwrap_or_default();
        format!("{parent}/{name}")
    }

    fn title(&self) -> String {
        self.peek
            .as_ref()
            .and_then(|p| p.title.clone())
            .unwrap_or_else(|| self.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default())
    }

    fn matches(&self, filter: &str) -> bool {
        filter.is_empty()
            || self.title().to_lowercase().contains(filter)
            || self.file_label().to_lowercase().contains(filter)
            || self.peek.as_ref().and_then(|p| p.author.as_ref()).is_some_and(|a| a.to_lowercase().contains(filter))
    }
}

pub(super) enum ImportOutcome {
    Keep,
    Close,
    Add(Vec<PathBuf>),
}

impl ImportDialog {
    pub(super) fn new(ctx: &egui::Context, paths: Vec<PathBuf>) -> Self {
        let rx = work::peek_many(ctx, paths.clone());
        Self {
            items: paths.into_iter().map(|path| Item { path, checked: false, peek: None }).collect(),
            rx,
            loaded: 0,
            filter: String::new(),
            only_checked: false,
        }
    }

    pub(super) fn show(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) -> ImportOutcome {
        while let Ok((i, peek)) = self.rx.try_recv() {
            if let Some(item) = self.items.get_mut(i) {
                item.peek = Some(peek);
                self.loaded += 1;
            }
        }
        let mut outcome = ImportOutcome::Keep;
        let mut open = true;
        egui::Window::new(t!("Addons del juego", "Game addons"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([780.0, 600.0])
            .min_size([520.0, 360.0])
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                ui.label(t!("Estos addons están en la carpeta del juego (addons y workshop) y aún no están en tu lista. Marca los que quieras agregar:", "These addons are in the game folder (addons and workshop) and aren't in your list yet. Check the ones you want to add:"));
                ui.horizontal(|ui| {
                    ui.label("🔍");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.filter)
                            .hint_text(t!("Buscar por título, autor o ID…", "Search by title, author or ID…"))
                            .desired_width(240.0),
                    );
                    ui.checkbox(&mut self.only_checked, t!("Solo marcados", "Only checked"));
                    if self.loaded < self.items.len() {
                        ui.spinner();
                        ui.label(RichText::new(tr!("Leyendo {}/{}…", "Reading {}/{}…", self.loaded, self.items.len())).weak());
                    }
                });

                let filter = self.filter.to_lowercase();
                let visible: Vec<usize> = (0..self.items.len())
                    .filter(|&i| self.items[i].matches(&filter) && (!self.only_checked || self.items[i].checked))
                    .collect();
                ui.horizontal(|ui| {
                    if ui.button(tr!("Marcar los {} visibles", "Check the {} visible", visible.len())).clicked() {
                        visible.iter().for_each(|&i| self.items[i].checked = true);
                    }
                    if ui.button(t!("Desmarcar todo", "Uncheck all")).clicked() {
                        self.items.iter_mut().for_each(|i| i.checked = false);
                    }
                });
                ui.separator();

                let footer = 40.0;
                egui::ScrollArea::vertical()
                    .id_salt("import_list")
                    .auto_shrink([false, false])
                    .max_height(ui.available_height() - footer)
                    .show_rows(ui, ROW_H, visible.len(), |ui, range| {
                        for &i in &visible[range] {
                            self.row(ui, i, actions);
                        }
                    });

                ui.separator();
                let chosen: Vec<PathBuf> = self.items.iter().filter(|i| i.checked).map(|i| i.path.clone()).collect();
                ui.horizontal(|ui| {
                    let label = match chosen.len() {
                        0 => t!("Agregar", "Add").to_string(),
                        1 => t!("Agregar 1 addon", "Add 1 addon").to_string(),
                        k => tr!("Agregar {k} addons", "Add {k} addons"),
                    };
                    if ui.add_enabled(!chosen.is_empty(), theme::primary(&label)).clicked() {
                        outcome = ImportOutcome::Add(chosen.clone());
                    }
                    if ui.button(t!("Cancelar", "Cancel")).clicked() {
                        outcome = ImportOutcome::Close;
                    }
                });
            });
        if !open {
            outcome = ImportOutcome::Close;
        }
        outcome
    }

    fn row(&mut self, ui: &mut egui::Ui, i: usize, actions: &mut Vec<Action>) {
        let item = &self.items[i];
        let scope = ui.scope_builder(egui::UiBuilder::new().sense(egui::Sense::click()), |ui| {
            ui.set_height(ROW_H - 4.0);
            ui.horizontal(|ui| {
                let mut checked = item.checked;
                let changed = ui.checkbox(&mut checked, "").changed();
                let key = format!("import/{}", item.file_label());
                list::thumb_image(ui, &key, item.peek.as_ref().and_then(|p| p.thumb.as_ref()));
                ui.vertical(|ui| {
                    let mut title = RichText::new(item.title()).strong();
                    if item.peek.as_ref().is_some_and(|p| p.error.is_some()) {
                        title = title.color(theme::ERROR);
                    }
                    ui.add(egui::Label::new(title).selectable(false));
                    let sub = match &item.peek {
                        None => tr!("{} · leyendo…", "{} · reading…", item.file_label()),
                        Some(p) if p.error.is_some() => {
                            tr!("{} · no se puede abrir", "{} · can't be opened", item.file_label())
                        }
                        Some(p) => {
                            let author = p.author.as_deref().map(|a| format!("{a} · ")).unwrap_or_default();
                            tr!(
                                "{author}{} · {} archivos · {}",
                                "{author}{} · {} files · {}",
                                item.file_label(),
                                p.files,
                                human(p.size)
                            )
                        }
                    };
                    ui.add(egui::Label::new(RichText::new(sub).small().weak()).selectable(false));
                });
                changed.then_some(checked)
            })
            .inner
        });
        let resp = scope.response;
        // Clic en cualquier parte de la fila marca/desmarca.
        if let Some(c) = scope.inner {
            self.items[i].checked = c;
        } else if resp.clicked() {
            self.items[i].checked = !self.items[i].checked;
        }
        if let Some(e) = self.items[i].peek.as_ref().and_then(|p| p.error.clone()) {
            resp.clone().on_hover_text(e);
        }
        let path = self.items[i].path.clone();
        resp.context_menu(|ui| {
            if ui.button(t!("📂 Abrir carpeta contenedora", "📂 Open containing folder")).clicked() {
                actions.push(Action::Reveal(path.clone()));
                ui.close();
            }
            if let Some(id) = sys::workshop_id(&path)
                && ui.button(t!("🌐 Ver en el Steam Workshop", "🌐 View on the Steam Workshop")).clicked()
            {
                actions.push(Action::OpenUrl(sys::workshop_url(&id)));
                ui.close();
            }
        });
    }
}
