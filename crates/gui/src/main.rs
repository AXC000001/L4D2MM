// En release no abrir una consola negra junto a la ventana.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod log;
mod sys;
mod theme;
mod update;
mod work;

fn main() -> eframe::Result<()> {
    log::start();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("L4D2MM")
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).expect("icono válido"))
            .with_inner_size([1320.0, 840.0])
            .with_min_inner_size([900.0, 580.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native("l4d2mm", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
