# RizzDAW

**A fast, modern, open-source digital audio workstation written in Rust.**

RizzDAW pairs a real-time-safe audio engine with a GPU-rendered interface
(egui + wgpu). It is built around a simple idea: the audio thread never waits,
never allocates, and never blocks — everything else is designed around that.

> **Status: early prototype, under active construction.**
> The engine, DSP, persistence, media import, CLAP hosting, and UI shell are
> implemented and tested. The application shell is being wired together now.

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
- **Crash-proof projects** — `.rizz` files are compressed JSON written
  atomically and verified by re-decoding before replacing the original;
  autosave + recovery means a crash never loses work. Unlimited snapshot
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

These are the current UI shell rendering a synthetic 32-track demo project
(the real arrange/mixer wiring is in progress):

![Arrange view and mixer](docs/screenshots/arrange-mixer.png)

![GPU waveform rendering, zoomed in](docs/screenshots/waveform-detail.png)

![Design system gallery](docs/screenshots/design-system.png)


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

Windows 10/11, Rust (pinned in `rust-toolchain.toml`), MSVC build tools:

```powershell
cargo build --workspace
./scripts/check.ps1   # fmt + clippy + tests + license/advisory audit + repo hygiene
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
