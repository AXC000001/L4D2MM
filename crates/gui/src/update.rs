//! Aviso de nueva versión: pregunta a GitHub cuál es el último release publicado.
//! Solo se hace una petición a api.github.com (sin datos tuyos) y se puede apagar en Configuración.

use std::time::Duration;

/// Repositorio en GitHub (dueño/nombre).
pub const REPO: &str = "AXC000001/MML4D2";
/// Versión de esta app.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// Una versión más nueva que la instalada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewVersion {
    pub tag: String,
    pub url: String,
}

/// `Ok(Some)` si hay una versión más nueva; `Ok(None)` si estás al día (o aún no hay releases).
pub fn check() -> Result<Option<NewVersion>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(10))).build().into();
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let resp = agent
        .get(&url)
        .header("User-Agent", "MML4D2-update-check")
        .header("Accept", "application/vnd.github+json")
        .call();
    let mut resp = match resp {
        Ok(r) => r,
        // Sin releases publicados todavía: no hay nada que avisar.
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let body = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let json: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let tag = json["tag_name"].as_str().unwrap_or_default().to_string();
    let page = json["html_url"].as_str().unwrap_or_default().to_string();
    Ok(is_newer(&tag, CURRENT).then_some(NewVersion { tag, url: page }))
}

/// `"v1.2.3"` → `[1, 2, 3]` (lo que no sea número cuenta como 0).
fn parse(v: &str) -> [u64; 3] {
    let core = v.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next().unwrap_or("");
    let mut out = [0; 3];
    for (o, part) in out.iter_mut().zip(core.split('.')) {
        *o = part.parse().unwrap_or(0);
    }
    out
}

/// ¿`tag` es una versión más nueva que `current`?
pub fn is_newer(tag: &str, current: &str) -> bool {
    !tag.trim().is_empty() && parse(tag) > parse(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Consulta de verdad a GitHub (necesita internet): `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn consulta_github() {
        check().unwrap();
    }

    #[test]
    fn compara_versiones() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("v0.1.10", "0.1.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("v0.0.9", "0.1.0"));
        assert!(!is_newer("", "0.1.0"));
        assert!(!is_newer("v0.1.0-beta", "0.1.0"));
    }
}
