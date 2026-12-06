//! Abrir carpetas y enlaces con el programa del sistema.

use std::path::Path;
use std::process::Command;

/// Quita el prefijo `\?\` que deja `canonicalize` en Windows (el Explorador no lo entiende).
fn plain(path: &Path) -> String {
    let s = path.display().to_string();
    s.strip_prefix(r"\?\").map(str::to_string).unwrap_or(s)
}

/// Abre el explorador de archivos con `path` seleccionado.
#[cfg(windows)]
pub fn reveal(path: &Path) -> std::io::Result<()> {
    // explorer devuelve código 1 aunque funcione: no se revisa.
    Command::new("explorer").arg(format!("/select,{}", plain(path))).spawn().map(|_| ())
}

/// Abre el explorador de archivos con `path` seleccionado.
///
/// En Linux se pide por D-Bus (`FileManager1.ShowItems`, lo entienden Dolphin, Nautilus, Nemo, Thunar…);
/// si no hay quien responda, se abre la carpeta con `xdg-open`. Va en otro hilo para no trabar la ventana.
#[cfg(not(windows))]
pub fn reveal(path: &Path) -> std::io::Result<()> {
    use std::process::Stdio;
    let uri = file_uri(path);
    let dir = path.parent().unwrap_or(path).to_path_buf();
    std::thread::spawn(move || {
        let shown = Command::new("dbus-send")
            .args([
                "--session",
                "--print-reply",
                "--reply-timeout=3000",
                "--dest=org.freedesktop.FileManager1",
                "/org/freedesktop/FileManager1",
                "org.freedesktop.FileManager1.ShowItems",
                &format!("array:string:{uri}"),
                "string:",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !shown {
            let _ = Command::new("xdg-open").arg(&dir).spawn().and_then(|mut c| c.wait());
        }
    });
    Ok(())
}

/// `/home/yo/Mis mods` → `file:///home/yo/Mis%20mods`
#[cfg(not(windows))]
fn file_uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut uri = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            uri.push(b as char);
        } else {
            uri.push_str(&format!("%{b:02X}"));
        }
    }
    uri
}

/// Abre una carpeta.
pub fn open_dir(path: &Path) -> std::io::Result<()> {
    let program = if cfg!(windows) { "explorer" } else { "xdg-open" };
    Command::new(program).arg(plain(path)).spawn().map(|_| ())
}

/// Abre un enlace (https:// o steam://) con el programa predeterminado.
pub fn open_url(url: &str) -> std::io::Result<()> {
    if cfg!(windows) {
        Command::new("explorer").arg(url).spawn().map(|_| ())
    } else {
        Command::new("xdg-open").arg(url).spawn().map(|_| ())
    }
}

/// Si el nombre del archivo es un número (ID del Workshop), su página en Steam.
pub fn workshop_id(path: &Path) -> Option<String> {
    l4d2mm_core::share::workshop_id(path)
}

pub fn workshop_url(id: &str) -> String {
    format!("steam://url/CommunityFilePage/{id}")
}

#[cfg(all(test, not(windows)))]
mod tests {
    #[test]
    fn uri_de_archivo() {
        let p = std::path::Path::new("/home/yo/Mis mods/ñ#1.vpk");
        assert_eq!(super::file_uri(p), "file:///home/yo/Mis%20mods/%C3%B1%231.vpk");
    }
}
