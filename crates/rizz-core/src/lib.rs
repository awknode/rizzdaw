//! RizzDAW core contracts (SPEC §3, owned by T-02, frozen at tag `contracts-v1`).
//!
//! Pure Rust, no I/O. Modules:
//!
//! - [`ids`]: 128-bit random entity IDs (§3.1).
//! - [`time`]: ticks, samples, tempo, and tick/sample conversion (§3.1, D-9).
//! - [`document`]: the immutable `Arc` document tree (§3.2, R-DOC-01).
//! - [`mod@validate`]: whole-document invariant checks (§3.2).
//! - [`params`]: parameter descriptors (§3.3).
//! - [`processor`]: built-in DSP trait and the atomic `ParamBlock` (§2.1, R-RT-01).
//! - [`engine_api`]: engine command sink, transport, status, meters (§3.5).
//! - [`plugin_api`]: plugin host abstraction (§3.6).
//! - [`edit`], [`undo`]: edit commands and undo stack (§3.4), owned by T-17.
//!
//! After the freeze, changes to public items require a change record
//! (`docs/changes/`, §3.7).

pub mod document;
pub mod edit;
pub mod engine_api;
pub mod ids;
pub mod params;
pub mod plugin_api;
pub mod processor;
pub mod time;
pub mod undo;
pub mod validate;

pub use document::{
    BuiltinKind, Clip, Db, DeviceKind, DeviceSlot, Document, FadeShape, MasterBus, MediaRef,
    NativeInstrumentSlot, ParamValues, Passthrough, ProjectMeta, Rgb, Track, TrackKind,
};
pub use ids::{ClipId, DeviceId, MediaId, PluginInstanceId, ProjectId, TrackId};
pub use time::{ConstantTempoMap, PPQ, Samples, TempoBpm, Ticks, TimeMap};
pub use validate::{Issue, validate};
