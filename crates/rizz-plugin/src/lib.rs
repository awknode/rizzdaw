//! Format-agnostic plugin hosting support (SPEC §2.2, §3.6, R-PLUG-01..06).
//!
//! The host-abstraction traits themselves live in [`rizz_core::plugin_api`]
//! and are re-exported here. This crate adds the format-independent pieces:
//!
//! - [`paths`]: CLAP and VST3 search paths and binary discovery (R-PLUG-01).
//! - [`cache`]: the JSON scan cache keyed by path + size + modification time,
//!   including failed entries with a reason and a retry flag (R-PLUG-01).
//! - [`scan`]: crash-isolated scanning: the parent-side child-process
//!   orchestration (`scan-plugins --one <path> --out <json>`, 20 s timeout)
//!   and the child-side report writer (R-PLUG-01).
//! - [`registry`]: the [`PluginRegistry`] of formats and known plugins.
//!
//! Format backends (e.g. `rizz-plugin-clap`) implement
//! [`PluginFormat`]/[`PluginInstance`]/[`PluginProcessor`].

pub mod cache;
pub mod layout;
pub mod paths;
pub mod registry;
pub mod scan;
pub mod scan_service;
mod vst3;

pub use cache::{CacheEntry, CacheError, EntryStatus, FileKey, ScanCache};
pub use paths::{MAX_SCAN_DEPTH, SearchPaths, find_hosted_plugin_files, find_plugin_files};
pub use registry::PluginRegistry;
pub use rizz_core::plugin_api::*;
pub use scan::{ChildScanner, ProbeOutcome, ScanOneReport, ScanSummary, scan_with_cache};
pub use scan_service::{ScanProgress, ScanService, ScanServiceError, ScanServiceEvent};
pub use vst3::is_vst3_binary;
