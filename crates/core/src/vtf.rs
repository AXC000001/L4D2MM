//! Lector de texturas `.vtf` de Source: solo lo necesario para ver una vista previa.
//! Decodifica el primer cuadro / primera cara de la imagen más grande a RGBA de 8 bits.
//!
//! Formato (VTF 7.0 – 7.5): cabecera → miniatura de baja resolución → mipmaps de la más
//! chica a la más grande (cada una con todos sus cuadros, caras y capas). En 7.3+ la
//! posición de los datos viene en una tabla de recursos.

use std::fmt;

/// Imagen decodificada: `rgba` tiene `width * height * 4` bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VtfImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Nombre del formato original (para mostrarlo).
    pub format: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VtfError {
    NotVtf,
    Truncated,
    Unsupported(String),
}

impl fmt::Display for VtfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VtfError::NotVtf => f.write_str(crate::t!("no es una textura VTF", "not a VTF texture")),
            VtfError::Truncated => f.write_str(crate::t!("la textura está incompleta", "the texture is incomplete")),
            VtfError::Unsupported(s) => {
                f.write_str(&crate::tr!("formato de textura no soportado: {s}", "unsupported texture format: {s}"))
            }
        }
    }
}

impl std::error::Error for VtfError {}

/// Lado máximo que se decodifica (las texturas más grandes se ven en su mipmap más chico que quepa).
const MAX_SIDE: u32 = 4096;
const FLAG_ENVMAP: u32 = 0x4000;
const RESOURCE_HIGH_RES: u32 = 0x30;

#[derive(Clone, Copy)]
enum Fmt {
    Rgba8888,
    Abgr8888,
    Rgb888,
    Bgr888,
    Rgb565,
    I8,
    Ia88,
    A8,
    Argb8888,
    Bgra8888,
    Dxt1,
    Dxt3,
    Dxt5,
    Bgrx8888,
    Bgr565,
    Bgrx5551,
    Bgra4444,
    Bgra5551,
    Uv88,
    Uvwq8888,
}

impl Fmt {
    fn from_id(id: i32) -> Result<Self, VtfError> {
        Ok(match id {
            0 => Fmt::Rgba8888,
            1 => Fmt::Abgr8888,
            2 | 9 => Fmt::Rgb888,
            3 | 10 => Fmt::Bgr888,
            4 => Fmt::Rgb565,
            5 => Fmt::I8,
            6 => Fmt::Ia88,
            8 => Fmt::A8,
            11 => Fmt::Argb8888,
            12 => Fmt::Bgra8888,
            13 | 20 => Fmt::Dxt1,
            14 => Fmt::Dxt3,
            15 => Fmt::Dxt5,
            16 => Fmt::Bgrx8888,
            17 => Fmt::Bgr565,
            18 => Fmt::Bgrx5551,
            19 => Fmt::Bgra4444,
            21 => Fmt::Bgra5551,
            22 => Fmt::Uv88,
            23 | 26 => Fmt::Uvwq8888,
            -1 => return Err(VtfError::Unsupported("ninguno".into())),
            7 => return Err(VtfError::Unsupported("P8".into())),
            24 | 25 => return Err(VtfError::Unsupported(crate::t!("HDR de 16 bits", "16-bit HDR").into())),
            n => return Err(VtfError::Unsupported(format!("#{n}"))),
        })
    }

    fn name(self) -> &'static str {
        match self {
            Fmt::Rgba8888 => "RGBA8888",
            Fmt::Abgr8888 => "ABGR8888",
            Fmt::Rgb888 => "RGB888",
            Fmt::Bgr888 => "BGR888",
            Fmt::Rgb565 => "RGB565",
            Fmt::I8 => "I8",
            Fmt::Ia88 => "IA88",
            Fmt::A8 => "A8",
            Fmt::Argb8888 => "ARGB8888",
            Fmt::Bgra8888 => "BGRA8888",
            Fmt::Dxt1 => "DXT1",
            Fmt::Dxt3 => "DXT3",
            Fmt::Dxt5 => "DXT5",
            Fmt::Bgrx8888 => "BGRX8888",
            Fmt::Bgr565 => "BGR565",
            Fmt::Bgrx5551 => "BGRX5551",
            Fmt::Bgra4444 => "BGRA4444",
            Fmt::Bgra5551 => "BGRA5551",
            Fmt::Uv88 => "UV88",
            Fmt::Uvwq8888 => "UVWQ8888",
        }
    }

    /// Bytes que ocupa una imagen de `w`×`h` en este formato.
    fn size(self, w: u32, h: u32) -> usize {
        let (w, h) = (w.max(1) as usize, h.max(1) as usize);
        let blocks = w.div_ceil(4) * h.div_ceil(4);
        match self {
            Fmt::Dxt1 => blocks * 8,
            Fmt::Dxt3 | Fmt::Dxt5 => blocks * 16,
            _ => w * h * self.bpp(),
        }
    }

    fn bpp(self) -> usize {
        match self {
            Fmt::Rgba8888 | Fmt::Abgr8888 | Fmt::Argb8888 | Fmt::Bgra8888 | Fmt::Bgrx8888 | Fmt::Uvwq8888 => 4,
            Fmt::Rgb888 | Fmt::Bgr888 => 3,
            Fmt::Rgb565 | Fmt::Bgr565 | Fmt::Ia88 | Fmt::Bgrx5551 | Fmt::Bgra4444 | Fmt::Bgra5551 | Fmt::Uv88 => 2,
            Fmt::I8 | Fmt::A8 => 1,
            Fmt::Dxt1 | Fmt::Dxt3 | Fmt::Dxt5 => 0,
        }
    }
}

fn u16_at(b: &[u8], o: usize) -> Result<u16, VtfError> {
    b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]])).ok_or(VtfError::Truncated)
}

fn u32_at(b: &[u8], o: usize) -> Result<u32, VtfError> {
    b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).ok_or(VtfError::Truncated)
}

/// Lee un `.vtf` y devuelve su imagen principal en RGBA.
pub fn decode(bytes: &[u8]) -> Result<VtfImage, VtfError> {
    if bytes.get(0..4) != Some(b"VTF\0") {
        return Err(VtfError::NotVtf);
    }
    let major = u32_at(bytes, 4)?;
    let minor = u32_at(bytes, 8)?;
    if major != 7 {
        return Err(VtfError::Unsupported(crate::tr!("versión {major}.{minor}", "version {major}.{minor}")));
    }
    let header_size = u32_at(bytes, 12)? as usize;
    let width = u32::from(u16_at(bytes, 16)?);
    let height = u32::from(u16_at(bytes, 18)?);
    let flags = u32_at(bytes, 20)?;
    let frames = u32::from(u16_at(bytes, 24)?.max(1));
    let first_frame = u16_at(bytes, 26)?;
    let format = Fmt::from_id(u32_at(bytes, 52)? as i32)?;
    let mips = u32::from(*bytes.get(56).ok_or(VtfError::Truncated)?).max(1);
    let low_fmt = u32_at(bytes, 57)? as i32;
    let low_w = u32::from(*bytes.get(61).ok_or(VtfError::Truncated)?);
    let low_h = u32::from(*bytes.get(62).ok_or(VtfError::Truncated)?);
    let depth = if minor >= 2 { u32::from(u16_at(bytes, 63)?.max(1)) } else { 1 };
    if width == 0 || height == 0 {
        return Err(VtfError::Truncated);
    }
    let faces = if flags & FLAG_ENVMAP != 0 { if minor < 5 && first_frame != 0xFFFF { 7 } else { 6 } } else { 1 };

    // Dónde empiezan los mipmaps.
    let data_start = if minor >= 3 {
        let count = u32_at(bytes, 68)? as usize;
        let mut found = None;
        for i in 0..count.min(32) {
            let o = 80 + i * 8;
            let tag = u32_at(bytes, o)? & 0x00FF_FFFF;
            if tag == RESOURCE_HIGH_RES {
                found = Some(u32_at(bytes, o + 4)? as usize);
            }
        }
        found.ok_or(VtfError::Truncated)?
    } else {
        let low = if low_fmt < 0 || low_w == 0 { 0 } else { Fmt::from_id(low_fmt).map_or(0, |f| f.size(low_w, low_h)) };
        header_size + low
    };

    // Mipmap a mostrar: el más grande que no pase de MAX_SIDE.
    let dims = |m: u32| ((width >> m).max(1), (height >> m).max(1), (depth >> m).max(1));
    let mut level = 0;
    while level + 1 < mips && (dims(level).0 > MAX_SIDE || dims(level).1 > MAX_SIDE) {
        level += 1;
    }
    // Los mipmaps van del más chico (último nivel) al más grande (nivel 0).
    let mut offset = data_start;
    for m in (level + 1..mips).rev() {
        let (w, h, d) = dims(m);
        offset += format.size(w, h) * (frames * faces * d) as usize;
    }
    let (w, h, _) = dims(level);
    let len = format.size(w, h);
    let data = bytes.get(offset..offset + len).ok_or(VtfError::Truncated)?;
    Ok(VtfImage { width: w, height: h, rgba: to_rgba(format, data, w, h), format: format.name() })
}

fn to_rgba(format: Fmt, data: &[u8], w: u32, h: u32) -> Vec<u8> {
    let n = (w * h) as usize;
    let mut out = vec![0u8; n * 4];
    match format {
        Fmt::Dxt1 | Fmt::Dxt3 | Fmt::Dxt5 => decode_dxt(format, data, w as usize, h as usize, &mut out),
        _ => {
            let bpp = format.bpp();
            for (px, o) in data.chunks_exact(bpp).zip(out.as_chunks_mut::<4>().0.iter_mut()) {
                *o = pixel(format, px);
            }
        }
    }
    out
}

fn pixel(format: Fmt, p: &[u8]) -> [u8; 4] {
    let x5 = |v: u16| ((v & 31) as u8) << 3 | ((v & 31) as u8) >> 2;
    let x6 = |v: u16| ((v & 63) as u8) << 2 | ((v & 63) as u8) >> 4;
    let x4 = |v: u16| ((v & 15) as u8) * 17;
    let le16 = || u16::from_le_bytes([p[0], p[1]]);
    match format {
        Fmt::Rgba8888 | Fmt::Uvwq8888 => [p[0], p[1], p[2], p[3]],
        Fmt::Abgr8888 => [p[3], p[2], p[1], p[0]],
        Fmt::Argb8888 => [p[1], p[2], p[3], p[0]],
        Fmt::Bgra8888 => [p[2], p[1], p[0], p[3]],
        Fmt::Bgrx8888 => [p[2], p[1], p[0], 255],
        Fmt::Rgb888 => [p[0], p[1], p[2], 255],
        Fmt::Bgr888 => [p[2], p[1], p[0], 255],
        Fmt::Rgb565 => {
            let v = le16();
            [x5(v >> 11), x6(v >> 5), x5(v), 255]
        }
        Fmt::Bgr565 => {
            let v = le16();
            [x5(v), x6(v >> 5), x5(v >> 11), 255]
        }
        Fmt::Bgrx5551 | Fmt::Bgra5551 => {
            let v = le16();
            let a = if matches!(format, Fmt::Bgra5551) && v & 0x8000 == 0 { 0 } else { 255 };
            [x5(v >> 10), x5(v >> 5), x5(v), a]
        }
        Fmt::Bgra4444 => {
            let v = le16();
            [x4(v >> 8), x4(v >> 4), x4(v), x4(v >> 12)]
        }
        Fmt::I8 => [p[0], p[0], p[0], 255],
        Fmt::Ia88 => [p[0], p[0], p[0], p[1]],
        Fmt::A8 => [255, 255, 255, p[0]],
        Fmt::Uv88 => [p[0], p[1], 0, 255],
        Fmt::Dxt1 | Fmt::Dxt3 | Fmt::Dxt5 => [0, 0, 0, 0],
    }
}

/// Color de 16 bits (5-6-5) a RGB.
fn rgb565(v: u16) -> [u8; 3] {
    let r = ((v >> 11) & 31) as u32;
    let g = ((v >> 5) & 63) as u32;
    let b = (v & 31) as u32;
    [(r * 255 / 31) as u8, (g * 255 / 63) as u8, (b * 255 / 31) as u8]
}

fn decode_dxt(format: Fmt, data: &[u8], w: usize, h: usize, out: &mut [u8]) {
    let block_bytes = if matches!(format, Fmt::Dxt1) { 8 } else { 16 };
    let bw = w.div_ceil(4);
    for (bi, block) in data.chunks_exact(block_bytes).enumerate() {
        let (bx, by) = (bi % bw * 4, bi / bw * 4);
        let (alpha, color) = if block_bytes == 16 { block.split_at(8) } else { (&[][..], block) };
        let c0 = u16::from_le_bytes([color[0], color[1]]);
        let c1 = u16::from_le_bytes([color[2], color[3]]);
        let (a, b) = (rgb565(c0), rgb565(c1));
        let mix = |x: u8, y: u8, wx: u32, wy: u32, d: u32| ((x as u32 * wx + y as u32 * wy) / d) as u8;
        let mut pal = [[a[0], a[1], a[2], 255], [b[0], b[1], b[2], 255], [0; 4], [0; 4]];
        if c0 > c1 || block_bytes == 16 {
            pal[2] = [mix(a[0], b[0], 2, 1, 3), mix(a[1], b[1], 2, 1, 3), mix(a[2], b[2], 2, 1, 3), 255];
            pal[3] = [mix(a[0], b[0], 1, 2, 3), mix(a[1], b[1], 1, 2, 3), mix(a[2], b[2], 1, 2, 3), 255];
        } else {
            pal[2] = [mix(a[0], b[0], 1, 1, 2), mix(a[1], b[1], 1, 1, 2), mix(a[2], b[2], 1, 1, 2), 255];
            pal[3] = [0, 0, 0, 0];
        }
        let bits = u32::from_le_bytes([color[4], color[5], color[6], color[7]]);
        // Alfa de DXT5: dos extremos + 3 bits por píxel.
        let a5 = if matches!(format, Fmt::Dxt5) {
            let (a0, a1) = (alpha[0] as u32, alpha[1] as u32);
            let mut t = [0u8; 8];
            t[0] = a0 as u8;
            t[1] = a1 as u8;
            if a0 > a1 {
                for i in 1..7 {
                    t[i + 1] = (((7 - i) as u32 * a0 + i as u32 * a1) / 7) as u8;
                }
            } else {
                for i in 1..5 {
                    t[i + 1] = (((5 - i) as u32 * a0 + i as u32 * a1) / 5) as u8;
                }
                t[6] = 0;
                t[7] = 255;
            }
            let mut idx = 0u64;
            for (k, &byte) in alpha[2..8].iter().enumerate() {
                idx |= (byte as u64) << (8 * k);
            }
            Some((t, idx))
        } else {
            None
        };
        for py in 0..4 {
            for px in 0..4 {
                let (x, y) = (bx + px, by + py);
                if x >= w || y >= h {
                    continue;
                }
                let i = py * 4 + px;
                let mut c = pal[((bits >> (2 * i)) & 3) as usize];
                match format {
                    Fmt::Dxt3 => {
                        let nib = (alpha[i / 2] >> (4 * (i % 2))) & 15;
                        c[3] = nib * 17;
                    }
                    Fmt::Dxt5 => {
                        let (t, idx) = a5.unwrap();
                        c[3] = t[((idx >> (3 * i)) & 7) as usize];
                    }
                    _ => {}
                }
                let o = (y * w + x) * 4;
                out[o..o + 4].copy_from_slice(&c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cabecera VTF 7.2 (80 bytes) con miniatura vacía.
    fn header(w: u16, h: u16, fmt: i32, mips: u8, minor: u32) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"VTF\0");
        b.extend_from_slice(&7u32.to_le_bytes());
        b.extend_from_slice(&minor.to_le_bytes());
        b.extend_from_slice(&80u32.to_le_bytes()); // tamaño de cabecera
        b.extend_from_slice(&w.to_le_bytes());
        b.extend_from_slice(&h.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes()); // flags
        b.extend_from_slice(&1u16.to_le_bytes()); // cuadros
        b.extend_from_slice(&0u16.to_le_bytes()); // primer cuadro
        b.extend_from_slice(&[0u8; 4]); // relleno
        b.extend_from_slice(&[0u8; 12]); // reflectividad
        b.extend_from_slice(&[0u8; 4]); // relleno
        b.extend_from_slice(&1f32.to_le_bytes()); // bumpmap scale
        b.extend_from_slice(&fmt.to_le_bytes());
        b.push(mips);
        b.extend_from_slice(&(-1i32).to_le_bytes()); // sin miniatura
        b.push(0);
        b.push(0);
        b.extend_from_slice(&1u16.to_le_bytes()); // depth (7.2)
        b.resize(80, 0);
        b
    }

    #[test]
    fn bgra_con_mipmaps_toma_el_grande() {
        // 2×2 BGRA8888 con 2 mipmaps: primero el de 1×1, después el de 2×2.
        let mut b = header(2, 2, 12, 2, 2);
        b.extend_from_slice(&[9, 9, 9, 9]); // mip 1×1
        b.extend_from_slice(&[0, 0, 255, 255, 0, 255, 0, 255, 255, 0, 0, 255, 0, 0, 0, 128]);
        let img = decode(&b).unwrap();
        assert_eq!((img.width, img.height, img.format), (2, 2, "BGRA8888"));
        assert_eq!(&img.rgba[0..4], &[255, 0, 0, 255], "rojo");
        assert_eq!(&img.rgba[4..8], &[0, 255, 0, 255], "verde");
        assert_eq!(&img.rgba[8..12], &[0, 0, 255, 255], "azul");
        assert_eq!(&img.rgba[12..16], &[0, 0, 0, 128]);
    }

    #[test]
    fn dxt1_bloque_de_dos_colores() {
        // 4×4 DXT1: color0 = blanco, color1 = negro; índices 0 y 1 alternados por fila.
        let mut b = header(4, 4, 13, 1, 2);
        b.extend_from_slice(&0xFFFFu16.to_le_bytes());
        b.extend_from_slice(&0x0000u16.to_le_bytes());
        b.extend_from_slice(&[0b0101_0101, 0, 0b0101_0101, 0]);
        let img = decode(&b).unwrap();
        assert_eq!(img.format, "DXT1");
        assert_eq!(&img.rgba[0..4], &[0, 0, 0, 255], "índice 1 = negro");
        assert_eq!(&img.rgba[16..20], &[255, 255, 255, 255], "fila 2: índice 0 = blanco");
    }

    #[test]
    fn dxt5_alfa() {
        let mut b = header(4, 4, 15, 1, 2);
        b.extend_from_slice(&[255, 0, 0, 0, 0, 0, 0, 0]); // alfa: todo índice 0 → 255
        b.extend_from_slice(&0xF800u16.to_le_bytes()); // rojo
        b.extend_from_slice(&0x0000u16.to_le_bytes());
        b.extend_from_slice(&[0, 0, 0, 0]);
        let img = decode(&b).unwrap();
        assert_eq!(&img.rgba[0..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn rechaza_basura_y_truncado() {
        assert_eq!(decode(b"PNG...").unwrap_err(), VtfError::NotVtf);
        let b = header(64, 64, 12, 1, 2); // sin datos
        assert_eq!(decode(&b).unwrap_err(), VtfError::Truncated);
    }
}
