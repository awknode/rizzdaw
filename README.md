# RizzDAW

RizzDAW is an open-source digital audio workstation written in Rust, with a
GPU-rendered user interface (egui + wgpu). It is a clean-room project: its
behaviour is defined only by its own specification, public standards (CLAP,
WAV, ...), public library documentation, and general audio-engineering
knowledge.

Status: Phase 1 prototype, under construction.

## Layout

| Path | Purpose |
|---|---|
| `crates/rizz-core` | Document model, IDs, time, parameters, engine/plugin contracts |
| `crates/rizz-dsp` | Built-in DSP processors |
| `crates/rizz-media` | Decoding, resampling, peaks |
| `crates/rizz-engine` | Plan compiler and real-time renderer |
| `crates/rizz-audio-io` | Audio device I/O |
| `crates/rizz-persist` | `.rizz` project files, autosave, presets |
| `crates/rizz-plugin`, `crates/rizz-plugin-clap` | Plugin host abstraction and CLAP hosting |
| `crates/rizz-ui` | User interface |
| `apps/rizzdaw`, `apps/rizzdaw-cli` | GUI application and headless CLI |
| `test-support/*` | Test plugin and fixture generators |

## Building and checking

```powershell
./scripts/check.ps1   # fmt, clippy -D warnings, tests, cargo-deny, clean-room check
```

Toolchain is pinned in `rust-toolchain.toml`. See `docs/environment.md`.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option. Unless you explicitly state
otherwise, any contribution intentionally submitted for inclusion in this work
shall be dual licensed as above, without any additional terms or conditions.
