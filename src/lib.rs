pub mod app;
pub mod apps;
pub mod art;
pub mod bar;
pub mod calendar;
pub mod clock;
pub mod crash;
pub mod dock;
pub mod genie;
pub mod gfx;
pub mod icons;
pub mod menus;
pub mod motion;
pub mod notes;
pub mod pages;
pub mod panel;
pub mod pictures;
pub mod prefs;
pub mod registry;
pub mod scene;
pub mod screens;
pub mod settings;
pub mod start;
pub mod status;
pub mod system;
pub mod taskbar;
pub mod ui;
pub mod user;
pub mod version;
pub mod wallpaper;
pub mod winkey;
pub mod work;

/// A debug build has its own names and settings, so it can be tried out beside
/// the real dock.
pub const TRIAL: bool = cfg!(debug_assertions);

/// Where the dock keeps its files: notes about failures, and pictures the user chose.
pub fn folder() -> std::path::PathBuf {
    let name = if TRIAL { "GlassDockTrial" } else { "GlassDock" };
    std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(name)
}
