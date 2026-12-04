//! Reglas y metadatos de un addon.

use serde::{Deserialize, Serialize};

use crate::kv;
use crate::vpk::VpkArchive;

/// Archivos propios del addon (metadatos) que nunca deben entrar al pak fusionado.
pub fn is_addon_metadata(path: &str) -> bool {
    let p = path.replace('\\', "/").trim_start_matches('/').to_ascii_lowercase();
    matches!(p.as_str(), "addoninfo.txt" | "addonimage.jpg" | "addonimage.vtf")
}

/// Datos de `addoninfo.txt`. Cada campo es opcional: muchos addons lo traen incompleto o roto.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddonInfo {
    pub title: Option<String>,
    pub author: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
}

impl AddonInfo {
    /// Interpreta el contenido de un `addoninfo.txt`. Nunca falla.
    pub fn parse(bytes: &[u8]) -> Self {
        let text = kv::decode_text(bytes);
        let pairs = kv::pairs(&text);
        let field = |k: &str| {
            kv::get(&pairs, k)
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
        };
        Self {
            title: field("addontitle"),
            author: field("addonauthor"),
            version: field("addonversion"),
            description: field("addondescription"),
        }
    }

    /// Lee el `addoninfo.txt` de la raíz del VPK; si falta o no se puede leer, devuelve vacío.
    pub fn from_archive(archive: &VpkArchive) -> Self {
        archive
            .find("addoninfo.txt")
            .and_then(|e| archive.reader().read(e).ok())
            .map(|b| Self::parse(&b))
            .unwrap_or_default()
    }
}
