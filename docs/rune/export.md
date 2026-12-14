# Rune stereo WAV export

`DocumentController::export_wav()` writes a new `Rune Mix <id>.wav` next to
the open project and returns its absolute `PathBuf`. It renders from tick zero
to the end of the last clip, including gaps, with no extra tail. The default
is 32-bit floating point stereo at the playback engine rate (48 kHz with the
null driver). It includes unsaved edits and ignores the transport position and
playback loop. Export leaves the source, dirty state, history and transport alone.

## UI integration

Expose `pub mod export;` in `controller.rs`. Use the worker methods on the UI
thread. All `Result` types below are `anyhow::Result`.

```rust
use crate::controller::export::{WavDepth, WavRange};

let job = controller.export_wav_async_with(WavRange::Loop, WavDepth::Pcm24)?;
// Store this JoinHandle<Result<PathBuf>>. On a subsequent display tick:
if job.is_finished() {
    let path = job.join().map_err(|_| anyhow::anyhow!("WAV worker panicked"))??;
    // Show path.display() in the completion message.
}
```

`export_wav_async(&self)` uses the full-song defaults. Both worker calls return
`Result<std::thread::JoinHandle<Result<PathBuf>>>`. Handle spawn failures
immediately and report render errors on completion. Keep the handle until
completion; dropping it detaches the worker. There is no cancellation or
progress channel. The blocking counterparts `export_wav()` and
`export_wav_with(range, depth)` return `Result<PathBuf>`. Never call any of
these methods from the audio callback.

- `WavRange::Song` requires at least one clip. `Loop` renders the stored loop
  once, even if disabled, and fails if none is set. `Ticks(start, end)` uses
  absolute project ticks, start inclusive and end exclusive. Both endpoints
  are converted separately through the tempo map. Ranges must be nonnegative
  and contain at least one frame. Rendering starts at zero and discards the
  pre-roll to preserve processor and automation history.
- `WavDepth::Float32` preserves finite overs. `Pcm24` and `Pcm16` apply
  deterministic triangular dither and saturate at integer full scale. No
  normalization is applied. The RIFF size limit also bounds work including
  pre-roll: the end frame must fit a WAV measured from zero.

The worker retains the document snapshot and [verified resident media](controller.md)
from the time of the call. It never reopens media paths. It compiles a new
plan with fresh built-in processors and `NoPlugins`, then drives the engine's
`OfflineRenderer` in 512-frame blocks. Missing media or devices, engine faults
and non-finite output abort publication. The writer flushes and syncs a fresh
temporary file before publishing by hard link. Existing entries are never
replaced; filesystems without hard links fail. Temporary cleanup is best effort.

After wiring the module, run `cargo test --manifest-path experimental/rune/Cargo.toml --lib controller::export::tests`
in a checkout containing the Afterglow example. Tests use isolated temporary
folders, the null driver and the media decoder to check the actual WAVs.
