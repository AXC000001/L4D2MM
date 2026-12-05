//! Núcleo de l4d2mm: lectura/escritura de VPK, fusión de addons y aplicación al juego.

pub mod addon;
pub mod addonlist;
pub mod apply;
pub mod error;
pub mod gameinfo;
pub mod kv;
pub mod merge;
pub mod profile;
pub mod steam;
pub mod vpk;

pub use error::{Error, Result};
