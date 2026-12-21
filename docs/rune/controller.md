# Experimental project controller

Expose `pub mod controller;` from the experimental package. `Controller` is an
alias for `controller::DocumentController`. It uses `rizz_core::edit::apply`
and `UndoStack` directly. The production `rizz_ui::model::DocumentController`
also owns egui projections and selection, so it cannot be linked here without
bringing in that framework. Neither UI framework is needed to build or test
this module.

```rust
let mut ctl = controller::Controller::open(path, true)?; // timed null output
let track = ctl.project().tracks()[0].id(); // for a nonempty example project
ctl.set_volume(track, -6.0)?;
ctl.seek(960)?;
ctl.play()?;
// Each display frame, poll once and share the result among views:
let frame = ctl.telemetry();
// Later:
ctl.stop()?;
let copy = ctl.save_copy()?;
```

## Core API

See [integrated workflows](studio-parity.md) for the additional editing,
rendering, sequencer and project commands in the controller submodules.

All fallible calls return `anyhow::Result`. Use `{err:#}` for full error
context. The owner is single-threaded; never call these methods from audio.

| Method | Result / meaning |
| --- | --- |
| `Controller::open(path: impl AsRef<Path>, null_audio: bool)` | `Result<Self>`; `.rizz` or `.rizz.json`. `false` opens the default CPAL output; failure is explicit. `true` uses the engine with a 48 kHz timed null driver, without device enumeration. |
| `project()` | `&Arc<Document>`; clone the Arc for an immutable snapshot. Get track/clip IDs from the document. |
| `source()`, `warnings()` | `&Path`, `&[String]`; absolute source path and load/import/compile warnings. |
| `native_audio(MediaId)` | `Option<Arc<rizz_media::DecodedBuffer>>`; native-rate channels for waveforms. |
| `play()`, `stop()`, `seek(i64)` | `Result<()>`; queued transport. Seek uses nonnegative ticks (960 per beat). Stop returns to the play start after the engine fade. |
| `telemetry()` | `Telemetry`; polls device state and drains the engine queues. |
| `set_volume(TrackId, f32)`, `set_pan(TrackId, f32)`, `set_clip_gain(ClipId, f32)` | `Result<()>`; absolute values. Track dB through +6, pan -1 to +1, clip dB -120 through +24. Negative infinity is silence. |
| `begin_gesture(impl Into<String>)`, `end_gesture()` | `()`; bracket a continuous drag to coalesce history. |
| `undo()`, `redo()` | `Result<bool>`; false when nothing to restore. |
| `undo_stack()` | `&UndoStack` for dirty state, labels and availability. |
| `save_copy()`, `save_copy_to(impl AsRef<Path>)` | `Result<PathBuf>`; generate a name or pass a full new sibling `.rizz` path. Returns the absolute path published. |

`Telemetry` has `status: rizz_core::engine_api::EngineStatusSnapshot`
(including `playing`, `position_samples`, `sample_rate`, `block_size`, load,
xruns, clip count and fault flag), `position_ticks: i64`, latest linear meters
`master: Option<MeterFrame>` and `tracks: HashMap<TrackId, MeterFrame>`,
new mono `scope: Vec<f32>` samples, `null_audio: bool` and `device_lost: bool`.
Poll even when stopped. Commands take effect at block boundaries; telemetry is
observed state, not an immediate acknowledgment. Report queue errors and retry
on a later frame. Device loss (`device_lost`), an audio fault or an engine
replacement after a rate change (`status.fault_reset`) closes the stream and
clears live readings. Transport, mix, clip and history changes then fail.
Save a copy to retain any prior edits and reopen to start a new engine.

## Boundaries

- Loading, decoding, graph compilation and saving are synchronous control-side
  operations. Plan for their cost outside the display hot path. All media is
  resident; missing or mismatched media prevents opening. Paths are resolved by
  hash, relative first. There is no streaming or relink. Rune-only
  [recovery checkpoints](recovery.md) and [WAV export](export.md) run against
  immutable snapshots on dedicated workers.
- Newer read-only schemas and external plugin slots on tracks or master
  (including bypassed ones) are refused before opening output. The compiler
  uses `NoPlugins`. The engine's transitive plugin dependencies still build;
  there is no plugin scanner or host in this controller.
- Mix edits use validated commands and the engine's atomic parameter slots.
  CR-011 rejects clip gain on frozen tracks and finite requests below -120 dB,
  even for equal values. Existing lower levels remain readable. Valid equal
  edits preserve redo and dirty state. Even an empty undo or redo ends a gesture.
  Clip gain, undo and redo recompile against the submitted plan. History is
  committed only after successful submission. The engine, null/device stream
  and retired-plan collector are released by dropping the controller.
- Copy preserves extensions, identity and media references. It does not
  collect media, switch the source or clear dirty state. `save_atomic` verifies
  a staged generation in a fresh directory next to the source. A hard link
  publishes it without replacing an existing entry, even in a race. Filesystems
  without hard links fail rather than falling back to overwrite. Directory sync
  and staging cleanup are best effort.

## Resident media admission

Each project has a **512 MiB** admission budget for resident audio and import
buffers. Before decoding, reserve 8 MiB for scratch and charge every media ID
for native PCM (frames × channels × 4 bytes). When rates differ, also charge
the engine-rate PCM, rounding `frames × engine_rate / native_rate` up to a
whole frame. Equal rates share the native buffer. Arithmetic overflow, zero
rates and upsampling beyond 96× fail admission.

Imports run serially. The remaining space must fit temporary planar copies of
the largest converted item (native plus output). The same space is available
for one `VerifiedSnapshot` at a time, capped at 256 MiB per file, because the
decoder releases the snapshot before resampling. Capture checks actual file
size and digest; import checks the saved audio geometry. This is a conservative
admission estimate, not a limit on process memory, decoder internals or UI data.

`demo_projects_fit_resident_budget` checks the 48 kHz reservation and captures
every verified file in Night Market, Afterglow Mix, Gravity, Neon Cathedral
and Paper Lanterns. The largest PCM reservation is Paper Lanterns at 187,142,908
bytes (about 178.5 MiB).

Direct dependencies: `rizz-core`, `rizz-dsp`, `rizz-media`, `rizz-engine`,
`rizz-audio-io`, `rizz-persist`, `anyhow`, and `serde_json` for tests. A
standalone package should mirror the root `cpal` patch. Run the module tests
with the package's `cargo test controller::tests`; they use temporary copies
of repository fixtures and the timed null driver.
