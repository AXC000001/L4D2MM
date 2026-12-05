//! Estilo visual de la app ("Left 4 Dead": negro cálido y rojo sangre).
//!
//! Todos los colores y medidas viven aquí: ninguna pantalla debería inventar los suyos.
//! Para cambiar el aspecto de toda la app basta con tocar las constantes de este archivo.

use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, RichText, Stroke, TextStyle, Vec2};

// ---------------------------------------------------------------- colores

/// Fondo de los paneles (lo más oscuro).
pub const BG: Color32 = Color32::from_rgb(20, 19, 18);
/// Tarjetas, filas y ventanas: un escalón más claro que el fondo.
pub const SURFACE: Color32 = Color32::from_rgb(30, 28, 26);
/// Botones en reposo.
pub const CONTROL: Color32 = Color32::from_rgb(44, 40, 37);
/// Botones con el ratón encima.
pub const CONTROL_HOVER: Color32 = Color32::from_rgb(58, 53, 48);
/// Bordes finos.
pub const BORDER: Color32 = Color32::from_rgb(56, 51, 46);
/// Cuadros de texto (más oscuros que el fondo, para que se vea dónde se escribe).
pub const FIELD: Color32 = Color32::from_rgb(13, 12, 11);

/// Texto normal (blanco hueso).
pub const TEXT: Color32 = Color32::from_rgb(232, 226, 217);
/// Texto secundario.
pub const TEXT_WEAK: Color32 = Color32::from_rgb(150, 142, 133);

/// Rojo sangre: el color de la app (botón principal, selección, pestaña activa).
pub const ACCENT: Color32 = Color32::from_rgb(178, 46, 36);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(204, 62, 48);

/// Estados: bien, cuidado y error.
pub const OK: Color32 = Color32::from_rgb(132, 190, 96);
pub const WARN: Color32 = Color32::from_rgb(232, 172, 64);
pub const ERROR: Color32 = Color32::from_rgb(240, 96, 80);

// ---------------------------------------------------------------- medidas

/// Esquinas de botones, filas y tarjetas.
pub const RADIUS: u8 = 6;
/// Alto de todos los botones y cuadros de texto.
pub const CONTROL_H: f32 = 34.0;
/// Separación entre secciones.
pub const GAP: f32 = 14.0;

/// Tamaños de letra: solo estos.
pub const SIZE_TITLE: f32 = 22.0;
pub const SIZE_BODY: f32 = 16.5;
pub const SIZE_SMALL: f32 = 14.5;
/// Botón principal, pestañas y títulos de tarjeta.
pub const SIZE_BIG: f32 = 18.5;

/// Aplica el estilo a toda la app.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, style);
}

fn style(s: &mut egui::Style) {
    use egui::FontFamily::{Monospace, Proportional};
    s.text_styles = [
        (TextStyle::Heading, FontId::new(SIZE_TITLE, Proportional)),
        (TextStyle::Body, FontId::new(SIZE_BODY, Proportional)),
        (TextStyle::Button, FontId::new(SIZE_BODY, Proportional)),
        (TextStyle::Small, FontId::new(SIZE_SMALL, Proportional)),
        (TextStyle::Monospace, FontId::new(SIZE_SMALL + 1.0, Monospace)),
    ]
    .into();

    let sp = &mut s.spacing;
    sp.item_spacing = Vec2::new(10.0, 7.0);
    sp.button_padding = Vec2::new(12.0, 5.0);
    sp.interact_size = Vec2::new(CONTROL_H, CONTROL_H);
    sp.window_margin = Margin::same(16);
    sp.menu_margin = Margin::same(10);
    sp.combo_height = 300.0;
    sp.icon_width = 19.0;
    sp.icon_width_inner = 11.0;

    let v = &mut s.visuals;
    let r = CornerRadius::same(RADIUS);
    v.dark_mode = true;
    v.override_text_color = None;
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = r;
    v.faint_bg_color = SURFACE;
    v.extreme_bg_color = FIELD;
    v.text_edit_bg_color = Some(FIELD);
    v.hyperlink_color = ACCENT_HOVER;
    v.warn_fg_color = WARN;
    v.error_fg_color = ERROR;
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = Stroke::new(1.0, TEXT);
    v.slider_trailing_fill = true;
    v.collapsing_header_frame = true;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = SURFACE;
    w.noninteractive.weak_bg_fill = SURFACE;
    w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    w.noninteractive.corner_radius = r;

    for (wv, fill, stroke) in [
        (&mut w.inactive, CONTROL, BORDER),
        (&mut w.hovered, CONTROL_HOVER, TEXT_WEAK),
        (&mut w.active, CONTROL_HOVER, ACCENT_HOVER),
        (&mut w.open, CONTROL_HOVER, BORDER),
    ] {
        wv.bg_fill = fill;
        wv.weak_bg_fill = fill;
        wv.bg_stroke = Stroke::new(1.0, stroke);
        wv.fg_stroke = Stroke::new(1.5, TEXT);
        wv.corner_radius = r;
        wv.expansion = 0.0;
    }
    // Las casillas y los deslizadores usan `bg_fill` para su interior.
    w.inactive.bg_fill = FIELD;
}

// ---------------------------------------------------------------- piezas

/// El botón importante de la pantalla (solo debería haber uno a la vista).
pub fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).size(SIZE_BIG).color(Color32::WHITE).strong())
        .fill(ACCENT)
        .stroke(Stroke::new(1.0, ACCENT_HOVER))
}

/// Un botón que borra o quita algo.
pub fn danger(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.into()).color(ERROR))
}

/// Botón cuadrado para un icono (▲ ▼ ✖…), todos del mismo tamaño.
pub fn icon(text: &str) -> egui::Button<'static> {
    let size = if text == "×" { 23.0 } else { 17.0 };
    egui::Button::new(RichText::new(text).size(size)).min_size(Vec2::splat(CONTROL_H))
}

/// Pestaña: texto grande; la activa va subrayada en rojo.
pub fn tab(ui: &mut egui::Ui, selected: bool, text: impl Into<String>) -> egui::Response {
    let color = if selected { TEXT } else { TEXT_WEAK };
    let resp = ui.add(
        egui::Button::new(RichText::new(text.into()).size(SIZE_BIG).color(color))
            .frame(false)
            .min_size(Vec2::new(0.0, CONTROL_H + 4.0)),
    );
    if selected {
        let r = resp.rect;
        ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(2.5, ACCENT));
    } else if resp.hovered() {
        let r = resp.rect;
        ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.5, BORDER));
    }
    resp
}

/// Tarjeta: un recuadro con título para agrupar opciones.
pub fn card<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(RADIUS + 2))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).size(SIZE_BIG).strong().color(TEXT));
            ui.add_space(4.0);
            add(ui)
        })
        .inner
}

/// Texto de ayuda debajo de una opción.
pub fn help(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).small().color(TEXT_WEAK)).wrap());
}

/// Marco de los paneles grandes (lista, conflictos…).
pub fn panel_frame(fill: Color32) -> egui::Frame {
    egui::Frame::new().fill(fill).inner_margin(Margin::same(12))
}

/// Marco de las barras de arriba y abajo: un poco más claras que el resto.
pub fn bar_frame() -> egui::Frame {
    egui::Frame::new().fill(SURFACE).stroke(Stroke::new(1.0, BORDER)).inner_margin(Margin::symmetric(12, 8))
}

/// Marco de una fila de la lista de addons.
pub fn row_frame(selected: bool, hovered: bool) -> egui::Frame {
    let (fill, stroke) = if selected {
        (Color32::from_rgb(52, 26, 22), ACCENT)
    } else if hovered {
        (Color32::from_rgb(36, 33, 31), BORDER)
    } else {
        (SURFACE, Color32::from_rgb(40, 37, 34))
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(Margin::symmetric(8, 4))
}
