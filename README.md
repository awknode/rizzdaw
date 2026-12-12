# RizzDAW

[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![Rust](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](rust-toolchain.toml)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-informational.svg)](#building)

**A fast, modern, open-source digital audio workstation written in Rust.**

RizzDAW pairs a real-time-safe audio engine with a GPU-rendered interface
(egui + wgpu). It is built around a simple idea: the audio thread never waits,
never allocates, and never blocks — everything else is designed around that.

> **Status: prototype, feature-complete through Wave 3.**
> The native Windows application is integrated and verified: the six-stage
> gate passes on the reference machine (Windows 11, RTX 4070 Laptop), all
> 14 end-to-end journeys pass, and release binaries build, package and
> launch. WAV export, CLAP hosting with state-safe saves, crash recovery
> and audio fault recovery are all in. Manual acceptance items (listening
> tests, physical device handling, third-party plugin editors) remain with
> the owner — see [`docs/STATUS.md`](docs/STATUS.md) and
> [`docs/evidence/windows-integration.md`](docs/evidence/windows-integration.md).

## Highlights

- **Real-time-safe engine** — no allocation, locks, or I/O in the audio
  callback, proven by allocation-guard tests. Edits are compiled into
  immutable render plans and swapped in without clicks; DSP state survives
  recompilation.
- **Sample-accurate transport** — looping, seeking, and clip playback land on
  exact samples regardless of block size, and offline renders are
  bit-identical across runs.
- **Plugin-delay compensation** — every device reports its latency and tracks
  are automatically aligned, even when bypassed.
- **Built-in DSP** — gain/pan, a full RBJ biquad filter (7 modes, 12/24
  dB/oct) with a live response curve, and a soft-knee compressor with proper
  detector ballistics.
- **Verified project saves** — `.rizz` files are compressed JSON written
  atomically and verified by re-decoding before replacing the original;
  recovery can restore the newest completed autosave. Snapshot-based
  undo/redo with gesture coalescing.
- **CLAP plugins** — scanning is crash-isolated in a child process, with
  per-plugin failure attribution; in-process hosting with editors in native
  windows (out-of-process sandboxing is on the roadmap).
- **Media import** — WAV/FLAC/MP3/OGG decode, high-quality sinc resampling,
  and waveform peak pyramids cached on disk for instant zooming at any scale.
- **A UI worth looking at** — dark, minimal chrome; waveform-first timeline;
  GPU-drawn waveforms, meters, and visualizer; command palette; full keyboard
  navigation; screen-reader support through AccessKit.

## Screenshots

Native Linux application on the integration checkout, playing the 32-track
performance fixture through null audio. See [test evidence](docs/evidence/linux-integration.md).

![Native application playing the generated project](docs/screenshots/linux-native-play.png)

The UI shell rendering a synthetic 32-track demo project (2560×1440, live
device chains, mixer, and arrange interactions wired):

![Arrange view and mixer](docs/screenshots/arrange-mixer.png)

Device chain cards with a live filter response curve and compressor transfer
curve, driven by the real DSP code they control:

![Device chain](docs/screenshots/device-chain.png)

![GPU waveform rendering, zoomed in](docs/screenshots/waveform-detail.png)

![Design system gallery](docs/screenshots/design-system.png)


## Try it

For the native GUI, use a checkout of `task/T-22` and run
`cargo run --locked -p rizzdaw -- --null-audio`. Append a `.rizz` path to
open a project. Null audio advances the engine without producing sound.
The Wave 2a `main` revision (`4d6f776`) only prints a version for this command.

The **headless CLI** is available on both branches:

```powershell
cargo run -p rizzdaw-cli -- render mysong.rizz out.wav --pcm24
cargo run -p rizzdaw-cli -- validate mysong.rizz
cargo run -p rizzdaw-cli -- info mysong.rizz
cargo run -p rizzdaw-cli -- scan-plugins
```

- `render` decodes and resamples media, runs built-in processors and writes
  Float32 or dithered PCM24 WAV. Choose a new output path. `main` and
  `task/T-22` use `NoPlugins`; `task/T-35` adds CLAP processing and refuses
  an existing destination. Scan trusted plugins first. A missing or changed
  plugin stops the Wave 3 export with a diagnostic.
- `validate` reports structural problems with exit code 2 on failure.
- `scan-plugins` scans your CLAP folders in a crash-isolated child process
  and caches the results.

### Export from the Wave 3 app

Use the [Wave 3 preview instructions](docs/HANDOFF.md#build-a-wave-3-preview-without-merging)
to create a checkout with the app, engine, host and exporter together.
Build both binaries together with `cargo build --locked -p rizzdaw -p rizzdaw-cli`.
Choose **Project → Export WAV…**, select the sample rate, block size and format,
and enter a new filename on a filesystem that supports hard links. The export
includes unsaved edits. Keep the CLI next to the GUI executable.
[Linux verification and screenshot](docs/evidence/wave3-linux.md#native-export-smoke-test)

## Documentation

| Document | What it is |
|---|---|
| [`docs/SPEC.md`](docs/SPEC.md) | The authoritative specification: numbered requirements, worked numeric examples, task definitions |
| [`docs/STATUS.md`](docs/STATUS.md) | What is implemented, what is next, known caveats |
| [`docs/HANDOFF.md`](docs/HANDOFF.md) | How to resume development — integration recipes and next-wave plan |
| [`AGENTS.md`](AGENTS.md) | Working rules for agents and contributors |
| [`docs/changes/`](docs/changes/) | Contract change records for the frozen core API |

## Layout

| Path | Purpose |
|---|---|
| `crates/rizz-core` | Document model, IDs, time, parameters, engine/plugin contracts, edit commands, undo |
| `crates/rizz-dsp` | Built-in DSP processors (gain/pan, filter, compressor, metering) |
| `crates/rizz-media` | Decoding, resampling, media cache, waveform peaks |
| `crates/rizz-engine` | Plan compiler, real-time renderer, transport, PDC, offline render |
| `crates/rizz-audio-io` | Audio device I/O (WASAPI via cpal), device-loss handling |
| `crates/rizz-persist` | `.rizz` project format, atomic verified saves, autosave/recovery, presets |
| `crates/rizz-plugin`, `crates/rizz-plugin-clap` | Plugin host abstraction, scan cache, CLAP hosting |
| `crates/rizz-ui` | Design system, widgets, app shell, GPU waveform rendering |
| `apps/rizzdaw`, `apps/rizzdaw-cli` | GUI application and headless CLI |
| `test-support/*` | CLAP test plugin and synthetic audio fixtures |

## Building

Linux development uses the same Rust pin as Windows. See the
[integration instructions](docs/HANDOFF.md) for setup, branch dependencies
and the Linux preflight. Windows 10/11 with MSVC remains the merge gate:

```powershell
cargo build --workspace
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
```

## Project files

RizzDAW projects use the `.rizz` extension: a small binary header with a
BLAKE3 checksum over zstd-compressed JSON. `.rizz.json` is the human-readable
debug form of the same schema, and `.rizzpreset` stores device presets.

## Roadmap

- **Phase 1 (now):** arrange view, mixer, built-in devices, CLAP hosting,
  save/load, offline render.
- **Phase 2:** out-of-process plugin sandboxing, MIDI and instruments,
  recording, sends/groups, multithreaded rendering, render-ahead, versioned
  project history.
- **Phase 3:** neural amp modelling, convolution reverb, multiband dynamics.
- **Phase 4:** VST3 and LV2 hosting, more export formats.
- **Phase 5:** sandboxed extensions, macOS/Linux.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option. Unless you explicitly state
otherwise, any contribution intentionally submitted for inclusion in this work
shall be dual licensed as above, without any additional terms or conditions.

Bundled fonts (Inter, JetBrains Mono) are licensed under the SIL Open Font
License; icons are Lucide (ISC). See `crates/rizz-ui/assets/`.
