//! Núcleo de l4d2mm: lectura/escritura de VPK, fusión de addons y aplicación al juego.

pub mod addon;
pub mod addonlist;
pub mod apply;
pub mod error;
pub mod gameinfo;
pub mod i18n;
pub mod kv;
pub mod merge;
pub mod profile;
pub mod share;
pub mod steam;
pub mod vpk;
pub mod vtf;

pub use error::{Error, Result};
