//! Idioma de los mensajes: español (por defecto) o inglés.
//!
//! Cada texto se escribe en los dos idiomas en el mismo lugar donde se usa:
//!
//! ```
//! use l4d2mm_core::{t, tr};
//! let a: &str = t!("Cerrar", "Close"); // texto fijo
//! let n = 3;
//! let b: String = tr!("{n} archivos", "{n} files"); // con datos, como format!
//! ```
//!
//! Así, al agregar un texto nuevo es imposible olvidarse de la otra traducción: no compila.

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// Idiomas disponibles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Es,
    En,
}

impl Lang {
    /// Código corto ("es" / "en"), el que se guarda en la configuración.
    pub fn code(self) -> &'static str {
        match self {
            Lang::Es => "es",
            Lang::En => "en",
        }
    }

    /// Lee un código ("es", "en", "es-MX", "en_US"…). Lo que no sea español es inglés.
    pub fn from_code(code: &str) -> Lang {
        if code.trim().to_ascii_lowercase().starts_with("es") { Lang::Es } else { Lang::En }
    }

    /// Nombre del idioma escrito en ese mismo idioma.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::Es => "Español",
            Lang::En => "English",
        }
    }
}

/// Cambia el idioma de toda la app (afecta a los textos que se generen desde ahora).
pub fn set(lang: Lang) {
    ENGLISH.store(lang == Lang::En, Ordering::Relaxed);
}

/// Idioma actual.
pub fn get() -> Lang {
    if english() { Lang::En } else { Lang::Es }
}

/// ¿Está en inglés? (lo usan las macros `t!` y `tr!`).
pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Texto fijo en los dos idiomas: `t!("español", "english")` → `&'static str`.
#[macro_export]
macro_rules! t {
    ($es:literal, $en:literal $(,)?) => {
        if $crate::i18n::english() { $en } else { $es }
    };
}

/// Texto con datos, como `format!`: `tr!("{n} archivos", "{n} files")` → `String`.
#[macro_export]
macro_rules! tr {
    ($es:literal, $en:literal $(,)?) => {
        if $crate::i18n::english() { ::std::format!($en) } else { ::std::format!($es) }
    };
    ($es:literal, $en:literal, $($arg:tt)*) => {
        if $crate::i18n::english() { ::std::format!($en, $($arg)*) } else { ::std::format!($es, $($arg)*) }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codigos() {
        assert_eq!(Lang::from_code("es-MX"), Lang::Es);
        assert_eq!(Lang::from_code("ES"), Lang::Es);
        assert_eq!(Lang::from_code("en-US"), Lang::En);
        assert_eq!(Lang::from_code("pt-BR"), Lang::En);
        assert_eq!(Lang::from_code(Lang::En.code()), Lang::En);
    }

    #[test]
    fn macros() {
        // Los tests corren en paralelo y el idioma es global: aquí solo se prueba el español (el de siempre).
        let n = 2;
        assert_eq!(t!("hola", "hi"), "hola");
        assert_eq!(tr!("{n} archivos", "{n} files"), "2 archivos");
        assert_eq!(tr!("{} de {}", "{} of {}", 1, n), "1 de 2");
    }
}
