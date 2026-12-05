//! Dibuja el icono de L4D2MM (letras hechas a mano con polígonos, sin fuentes).
use tiny_skia::*;

const S: f32 = 1024.0;
const T: f32 = 0.30; // grosor del trazo (en unidades de letra)
const H: f32 = 1.45; // alto de letra (ancho = 1)

type Poly = Vec<(f32, f32)>;

fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Poly {
    vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
}

/// Piezas de cada letra. Cada entrada: (polígonos, par-impar?).
fn letter(c: char) -> (Vec<Poly>, f32) {
    let m = 0.62 * H; // altura de la barra del 4
    match c {
        'L' => (vec![rect(0.0, 0.0, T, H - T - 0.07), rect(0.0, H - T, 0.95, H)], 1.0),
        '4' => (
            vec![
                // Diagonal de la punta del palo a la barra.
                vec![(0.0, m), (0.62, 0.0), (0.62, T * 1.7), (T * 1.25, m)],
                rect(0.0, m, 1.0, m + T),
                rect(0.62, 0.0, 0.62 + T, H),
            ],
            1.0,
        ),
        'D' => {
            let c = 0.32;
            let k = T * 0.42;
            (
                vec![
                    vec![(0.0, 0.0), (1.0 - c, 0.0), (1.0, c), (1.0, H - c), (1.0 - c, H), (0.0, H)],
                    vec![
                        (T, T),
                        (1.0 - c - k, T),
                        (1.0 - T, c + k),
                        (1.0 - T, H - c - k),
                        (1.0 - c - k, H - T),
                        (T, H - T),
                    ],
                ],
                1.0,
            )
        }
        '2' => {
            let h2 = H / 2.0;
            (
                vec![
                    rect(0.0, 0.0, 1.0, T),
                    rect(1.0 - T, 0.0, 1.0, h2 + T / 2.0),
                    rect(0.0, h2 - T / 2.0, 1.0, h2 + T / 2.0),
                    rect(0.0, h2 - T / 2.0, T, H),
                    rect(0.0, H - T, 1.0, H),
                ],
                1.0,
            )
        }
        'M' => {
            let w = 1.25;
            (
                vec![vec![
                    (0.0, H),
                    (0.0, 0.0),
                    (T, 0.0),
                    (w / 2.0, 0.46 * H),
                    (w - T, 0.0),
                    (w, 0.0),
                    (w, H),
                    (w - T, H),
                    (w - T, 0.36 * H),
                    (w / 2.0, 0.78 * H),
                    (T, 0.36 * H),
                    (T, H),
                ]],
                w,
            )
        }
        _ => unreachable!(),
    }
}

fn path_of(polys: &[Poly], x: f32, y: f32, u: f32) -> Path {
    let mut pb = PathBuilder::new();
    for p in polys {
        pb.move_to(x + p[0].0 * u, y + p[0].1 * u);
        for &(px, py) in &p[1..] {
            pb.line_to(x + px * u, y + py * u);
        }
        pb.close();
    }
    pb.finish().unwrap()
}

fn word(pm: &mut Pixmap, text: &str, u: f32, gap: f32, y: f32, paint: &Paint) {
    let widths: Vec<f32> = text.chars().map(|c| letter(c).1 * u).collect();
    let total: f32 = widths.iter().sum::<f32>() + gap * (widths.len() - 1) as f32;
    let mut x = (S - total) / 2.0;
    for (c, w) in text.chars().zip(widths) {
        let (polys, _) = letter(c);
        pm.fill_path(&path_of(&polys, x, y, u), paint, FillRule::EvenOdd, Transform::identity(), None);
        x += w + gap;
    }
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish().unwrap()
}

fn solid(r: u8, g: u8, b: u8, a: u8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(r, g, b, a);
    p.anti_alias = true;
    p
}

/// Arañazo: un huso delgado de (x0,y0) a (x1,y1).
fn scratch(x0: f32, y0: f32, x1: f32, y1: f32, w: f32) -> Path {
    let (dx, dy) = (x1 - x0, y1 - y0);
    let len = (dx * dx + dy * dy).sqrt();
    let (nx, ny) = (-dy / len * w / 2.0, dx / len * w / 2.0);
    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.quad_to(mx + nx * 2.0, my + ny * 2.0, x1, y1);
    pb.quad_to(mx - nx * 2.0, my - ny * 2.0, x0, y0);
    pb.close();
    pb.finish().unwrap()
}

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).expect("carpeta de salida"));
    let mut pm = Pixmap::new(S as u32, S as u32).unwrap();
    let id = Transform::identity();

    // Fondo: cuadrado redondeado negro cálido con borde.
    let bg = rounded(16.0, 16.0, S - 32.0, S - 32.0, 190.0);
    let mut p = Paint::default();
    p.anti_alias = true;
    p.shader = LinearGradient::new(
        Point::from_xy(0.0, 0.0),
        Point::from_xy(0.0, S),
        vec![
            GradientStop::new(0.0, Color::from_rgba8(0x24, 0x1a, 0x17, 255)),
            GradientStop::new(1.0, Color::from_rgba8(0x0d, 0x0a, 0x09, 255)),
        ],
        SpreadMode::Pad,
        id,
    )
    .unwrap();
    pm.fill_path(&bg, &p, FillRule::Winding, id, None);
    // Resplandor rojo detrás de las letras.
    p.shader = RadialGradient::new(
        Point::from_xy(512.0, 250.0),
        Point::from_xy(512.0, 250.0),
        460.0,
        vec![
            GradientStop::new(0.0, Color::from_rgba8(0xb3, 0x26, 0x1e, 90)),
            GradientStop::new(1.0, Color::from_rgba8(0xb3, 0x26, 0x1e, 0)),
        ],
        SpreadMode::Pad,
        id,
    )
    .unwrap();
    pm.fill_path(&bg, &p, FillRule::Winding, id, None);
    let stroke = Stroke { width: 14.0, ..Stroke::default() };
    pm.stroke_path(&bg, &solid(0x4a, 0x2a, 0x24, 255), &stroke, id, None);

    // "L4D2" arriba, hueso.
    word(&mut pm, "L4D2", 190.0, 34.0, 100.0, &solid(0xec, 0xe4, 0xd8, 255));

    // Banda roja con "MM" oscuro.
    let band = rounded(84.0, 452.0, S - 168.0, 470.0, 80.0);
    p.shader = LinearGradient::new(
        Point::from_xy(0.0, 452.0),
        Point::from_xy(0.0, 922.0),
        vec![
            GradientStop::new(0.0, Color::from_rgba8(0xc8, 0x2c, 0x22, 255)),
            GradientStop::new(1.0, Color::from_rgba8(0x86, 0x18, 0x12, 255)),
        ],
        SpreadMode::Pad,
        id,
    )
    .unwrap();
    pm.fill_path(&band, &p, FillRule::Winding, id, None);
    word(&mut pm, "MM", 200.0, 44.0, 542.0, &solid(0x14, 0x0e, 0x0d, 255));

    // Tres arañazos sobre "4D".
    let cut = solid(0x16, 0x10, 0x0f, 255);
    for i in 0..3 {
        let o = i as f32 * 78.0;
        pm.fill_path(&scratch(760.0 - o, 60.0, 470.0 - o, 420.0, 20.0), &cut, FillRule::Winding, id, None);
    }

    std::fs::create_dir_all(&out).unwrap();
    let big = out.join("icon_1024.png");
    pm.save_png(&big).unwrap();
    let img = image::open(&big).unwrap().to_rgba8();
    std::fs::remove_file(&big).unwrap();
    let resize = |n: u32| image::imageops::resize(&img, n, n, image::imageops::FilterType::Lanczos3);
    resize(256).save(out.join("icon.png")).unwrap();
    let frames: Vec<_> = [16u32, 24, 32, 48, 64, 128, 256]
        .iter()
        .map(|&n| {
            let r = resize(n);
            image::codecs::ico::IcoFrame::as_png(r.as_raw(), n, n, image::ExtendedColorType::Rgba8).unwrap()
        })
        .collect();
    let f = std::fs::File::create(out.join("icon.ico")).unwrap();
    image::codecs::ico::IcoEncoder::new(f).encode_images(&frames).unwrap();
    println!("listo");
}
