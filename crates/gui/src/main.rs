// En release no abrir una consola negra junto a la ventana.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod work;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("L4D2 Mod Merger")
            .with_inner_size([1200.0, 760.0])
            .with_min_inner_size([820.0, 520.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "l4d2mm",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
