//! Vista previa de un archivo dentro de un addon: texturas (.vtf), imágenes y textos.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use eframe::egui::{self, RichText};
use l4d2mm_core::vpk::{VpkArchive, normalize_path};
use l4d2mm_core::{kv, t, tr, vtf};

use crate::{theme, work};

/// Más grande que esto no se lee para la vista previa.
const MAX_BYTES: u64 = 64 * 1024 * 1024;
/// De un texto solo se muestra el principio.
const MAX_TEXT: usize = 200 * 1024;

const TEXT_EXTS: &[&str] = &[
    "txt",
    "vmt",
    "res",
    "cfg",
    "nut",
    "vdf",
    "lst",
    "json",
    "ini",
    "kv",
    "qc",
    "lua",
    "inf",
    "vbsp",
    "rad",
    "nav_txt",
    "cache_txt",
    "ctx",
    "pcf_txt",
    "scr",
    "vfe",
    "vmf",
];
const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "tga", "gif"];

pub(super) enum Data {
    Text {
        text: String,
        truncated: bool,
    },
    Image {
        image: egui::ColorImage,
        info: String,
    },
    /// Algo que no se puede mostrar (con la razón).
    Note(String),
}

enum State {
    Loading(Receiver<Data>),
    Ready(Data),
}

pub(super) struct Preview {
    /// Addon (id) y ruta interna del archivo.
    pub addon: String,
    pub path: String,
    state: State,
    texture: Option<egui::TextureHandle>,
    /// Desplazar el panel para que se vea, una vez cargada.
    scroll_pending: bool,
}

impl Preview {
    pub fn start(ctx: &egui::Context, addon: String, source: PathBuf, path: String) -> Self {
        let p = path.clone();
        let rx = work::spawn(ctx, move || load(&source, &p));
        Self { addon, path, state: State::Loading(rx), texture: None, scroll_pending: true }
    }

    /// Dibuja la vista previa. Devuelve `true` si el usuario la cerró.
    pub fn show(&mut self, ui: &mut egui::Ui) -> bool {
        let r = ui.scope(|ui| self.contents(ui));
        if self.scroll_pending && matches!(self.state, State::Ready(_)) {
            self.scroll_pending = false;
            ui.scroll_to_rect(r.response.rect, Some(egui::Align::Center));
        }
        r.inner
    }

    fn contents(&mut self, ui: &mut egui::Ui) -> bool {
        if let State::Loading(rx) = &self.state
            && let Ok(d) = rx.try_recv()
        {
            self.state = State::Ready(d);
        }
        let mut close = false;
        ui.horizontal(|ui| {
            ui.strong(t!("Vista previa", "Preview"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close =
                    ui.add(theme::icon("×")).on_hover_text(t!("Cerrar la vista previa", "Close the preview")).clicked();
                ui.add(egui::Label::new(RichText::new(&self.path).monospace().small().weak()).truncate());
            });
        });
        match &self.state {
            State::Loading(_) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(t!("Leyendo…", "Reading…"));
                });
            }
            State::Ready(Data::Note(n)) => {
                ui.label(RichText::new(n).weak());
            }
            State::Ready(Data::Text { text, truncated }) => {
                if *truncated {
                    theme::help(
                        ui,
                        t!(
                            "Es muy largo: solo se muestra el principio.",
                            "It's very long: only the beginning is shown."
                        ),
                    );
                }
                egui::ScrollArea::both().id_salt("preview_text").max_height(420.0).show(ui, |ui| {
                    let mut t = text.as_str();
                    ui.add(
                        egui::TextEdit::multiline(&mut t).code_editor().desired_width(f32::INFINITY).desired_rows(4),
                    );
                });
            }
            State::Ready(Data::Image { image, info }) => {
                let tex = self.texture.get_or_insert_with(|| {
                    ui.ctx().load_texture(format!("preview/{}", self.path), image.clone(), egui::TextureOptions::LINEAR)
                });
                ui.label(RichText::new(info).small().weak());
                let size = tex.resolution_vec2();
                let w = ui.available_width().min(size.x.max(64.0) * 4.0);
                let scale = (w / size.x).min(420.0 / size.y);
                let shown = size * scale;
                // Fondo de cuadritos para que se note la transparencia.
                let (rect, _) = ui.allocate_exact_size(shown, egui::Sense::hover());
                checkerboard(ui, rect);
                ui.painter().image(
                    tex.id(),
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
            }
        }
        close
    }
}

fn checkerboard(ui: &egui::Ui, rect: egui::Rect) {
    let p = ui.painter().with_clip_rect(rect);
    let s = 8.0;
    let (a, b) = (egui::Color32::from_gray(60), egui::Color32::from_gray(90));
    let mut y = rect.top();
    let mut row = 0;
    while y < rect.bottom() {
        let mut x = rect.left();
        let mut col = row;
        while x < rect.right() {
            let c = if col % 2 == 0 { a } else { b };
            p.rect_filled(egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(s, s)), 0.0, c);
            x += s;
            col += 1;
        }
        y += s;
        row += 1;
    }
}

/// Lee el archivo `path` del VPK `source` y lo prepara para mostrarlo (en otro hilo).
pub(super) fn load(source: &Path, path: &str) -> Data {
    let archive = match VpkArchive::open(source) {
        Ok(a) => a,
        Err(e) => return Data::Note(tr!("No se pudo abrir el addon: {e}", "Couldn't open the addon: {e}")),
    };
    let Some(entry) = archive.entries().iter().find(|e| normalize_path(&e.path).is_ok_and(|p| p == path)) else {
        return Data::Note(t!("El archivo ya no está en el addon.", "The file is no longer in the addon.").into());
    };
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "wav" | "mp3" | "ogg" => {
            return Data::Note(
                t!("Es un sonido: aquí no se puede reproducir.", "It's a sound: it can't be played here.").into(),
            );
        }
        "mdl" | "vvd" | "vtx" | "phy" | "ani" => {
            return Data::Note(
                t!("Es parte de un modelo 3D: no tiene vista previa.", "It's part of a 3D model: no preview.").into(),
            );
        }
        "pcf" => {
            return Data::Note(
                t!("Es un sistema de partículas: no tiene vista previa.", "It's a particle system: no preview.").into(),
            );
        }
        "bsp" | "nav" => return Data::Note(t!("Es un mapa: no tiene vista previa.", "It's a map: no preview.").into()),
        _ => {}
    }
    if entry.size() > MAX_BYTES {
        return Data::Note(t!("Es demasiado grande para la vista previa.", "It's too big for the preview.").into());
    }
    let bytes = match archive.reader().read(entry) {
        Ok(b) => b,
        Err(e) => return Data::Note(tr!("No se pudo leer: {e}", "Couldn't read: {e}")),
    };
    if ext == "vtf" {
        return match vtf::decode(&bytes) {
            Ok(img) => Data::Image {
                image: egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba),
                info: format!("{}×{} · {}", img.width, img.height, img.format),
            },
            Err(e) => Data::Note(tr!("No se pudo mostrar la textura: {e}", "Couldn't show the texture: {e}")),
        };
    }
    if IMAGE_EXTS.contains(&ext.as_str()) {
        return match image::load_from_memory(&bytes) {
            Ok(img) => {
                let rgba = img.to_rgba8();
                let (w, h) = (rgba.width(), rgba.height());
                Data::Image {
                    image: egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw()),
                    info: format!("{w}×{h} · {}", ext.to_uppercase()),
                }
            }
            Err(e) => Data::Note(tr!("No se pudo mostrar la imagen: {e}", "Couldn't show the image: {e}")),
        };
    }
    let looks_text = TEXT_EXTS.contains(&ext.as_str()) || is_probably_text(&bytes);
    if !looks_text {
        return Data::Note(tr!("Archivo .{ext} sin vista previa.", ".{ext} file without preview."));
    }
    let mut text = kv::decode_text(&bytes);
    let truncated = text.len() > MAX_TEXT;
    if truncated {
        let mut cut = MAX_TEXT;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
    }
    Data::Text { text, truncated }
}

/// Sin bytes nulos y casi todo imprimible (o con BOM de texto).
fn is_probably_text(b: &[u8]) -> bool {
    if b.starts_with(&[0xEF, 0xBB, 0xBF]) || b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) {
        return true;
    }
    let sample = &b[..b.len().min(4096)];
    !sample.is_empty()
        && !sample.contains(&0)
        && sample.iter().filter(|&&c| c < 9 || (c > 13 && c < 32)).count() * 100 / sample.len() < 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detecta_texto() {
        assert!(is_probably_text(b"\"VertexLitGeneric\"\r\n{\r\n\t\"$basetexture\" \"x\"\r\n}\r\n"));
        assert!(!is_probably_text(b"IDST\x2c\x00\x00\x00\x01\x02"));
        assert!(!is_probably_text(b""));
    }
}
