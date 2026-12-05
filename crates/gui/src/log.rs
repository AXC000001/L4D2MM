//! Registro (log) en `<config>/l4d2mm/l4d2mm.log`: los avisos que salen en la ventana y los
//! cierres inesperados, con fecha y hora. Sirve para reportar un problema.
//! Pasando de 1 MB se renombra a `l4d2mm.log.old` y se empieza otro.

use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use l4d2mm_core::profile::Profile;

const MAX_BYTES: u64 = 1024 * 1024;

/// Ruta del archivo de registro.
pub fn path() -> PathBuf {
    Profile::default_path().with_file_name("l4d2mm.log")
}

/// Agrega una línea. Si no se puede escribir, no pasa nada (el log nunca debe tumbar la app).
pub fn write(level: &str, msg: &str) {
    // Las pruebas no deben llenar el log de verdad.
    if cfg!(test) {
        return;
    }
    let path = path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(&path, path.with_extension("log.old"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{} [{level}] {}", now_utc(), msg.replace('\n', " | "));
    }
}

/// Al abrir: deja constancia de la versión y anota en el log si la app se cae.
pub fn start() {
    write("INFO", &format!("L4D2MM {} abierto", env!("CARGO_PKG_VERSION")));
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        write("FALLO", &format!("La app se cerró por un error: {info}"));
        default(info);
    }));
}

/// `2026-12-04 18:05:09 UTC` sin depender de otra librería.
fn now_utc() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil_from_days(days as i64);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC", rest / 3600, rest % 3600 / 60, rest % 60)
}

/// Días desde 1970-01-01 → (año, mes, día). Algoritmo de Howard Hinnant.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fechas() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_791), (2026, 12, 4));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
    }
}
