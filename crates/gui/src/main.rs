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
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("L4D2MM")
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).expect("icono válido"))
            // En Linux, que quepa entera en la pantalla del Steam Deck (1280×800).
            .with_inner_size(if cfg!(windows) { [1320.0, 840.0] } else { [1260.0, 760.0] })
            .with_min_inner_size([900.0, 580.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    #[cfg(target_os = "linux")]
    prefer_x11(&mut options);
    eframe::run_native("l4d2mm", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

/// En Linux abre la ventana por X11 (en Wayland, por XWayland), aunque la sesión sea Wayland.
/// Con Wayland directo la librería de ventanas (winit) no recibe archivos arrastrados y el escritorio no
/// encuentra el icono. Si no hay X11 se usa Wayland; `L4D2MM_WAYLAND=1` fuerza Wayland.
#[cfg(target_os = "linux")]
fn prefer_x11(options: &mut eframe::NativeOptions) {
    let has_x11 = std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty());
    let force_wayland = std::env::var_os("L4D2MM_WAYLAND").is_some_and(|v| v == "1");
    if has_x11 && !force_wayland {
        options.event_loop_builder = Some(Box::new(|builder| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            builder.with_x11();
        }));
    }
}
