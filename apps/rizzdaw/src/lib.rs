//! RizzDAW's native and headless UI composition root (T-22).

#[cfg(all(test, windows))]
mod acceptance_tests;
mod app;
mod audio;
mod canvas;
pub mod capture;
mod coach;
mod export;
pub mod instrument;
mod link;
mod media;
pub mod midi;
mod plugins;
mod project;
pub mod sampler;
mod session;
mod starter;
mod studio;
mod windows;

pub use app::RizzApp;
pub use audio::soak;
pub use export::{WavExport, WavOptions};
pub use project::{AppPaths, SaveKind};
pub use session::Session;
pub use starter::Starter;

#[derive(Default, Debug, Clone, Copy)]
pub enum RecoveryPolicy {
    #[default]
    Ask,
    Defer,
    Restore,
    Discard,
}

#[derive(Default, Debug, Clone)]
pub struct AppOptions {
    pub recovery: RecoveryPolicy,
    pub no_start_dialog: bool,
    pub null_audio: bool,
    pub dev_gallery: bool,
    pub project: Option<std::path::PathBuf>,
    pub paths: Option<AppPaths>,
    pub scanner: Option<std::path::PathBuf>,
    /// Harness opt-in: only these absolute CLAP files, even on manual rescan.
    /// Requires an explicit profile and scanner. An empty list discovers nothing.
    pub isolated_clap_files: Option<Vec<std::path::PathBuf>>,
}
