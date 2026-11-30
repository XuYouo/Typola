#![recursion_limit = "256"]

/// Single source of truth for the version shown in the About tab and bundle.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod actions;
pub mod assets;
pub mod editor_engine;
pub mod frame_probe;
mod latex;
pub use latex::{is_pdf, open_pdf_file};
pub mod local_images;
#[cfg(target_os = "macos")]
pub mod native_menu;
pub mod platform;
pub mod state;
pub mod syntax;
pub mod theme;
pub mod updater;
pub mod views;
pub mod welcome;
pub mod wallpaper;
