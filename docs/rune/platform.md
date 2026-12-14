# Rune platform smoke (R-01)

`experimental/rune` is a separate Cargo workspace. Its original Rust 2024 smoke binary,
`rizzdaw-rune`. Use its manifest and lockfile explicitly. The binary uses
Rune's native window and headless renderer with the same view. The six
RizzDAW libraries are path dependencies; the smoke opens no audio device.
The graph excludes `rizz-ui`, `egui` and `eframe`.

## Run from the repository root

Use the repository toolchain (`rustc 1.100.1`; Rune itself pins 1.99.1).
On Windows use the x64 MSVC toolchain, C++ build tools and Windows SDK.
On Linux install a C toolchain, pkg-config, ALSA and Fontconfig development
files, X11 or Wayland runtime libraries and a Vulkan driver. A software Vulkan
driver is sufficient for a headless smoke. Fetching the lockfile's sources
for the first time needs GitHub and crates.io access.

```sh
cargo build -j 2 --locked --manifest-path experimental/rune/Cargo.toml
cargo run -j 2 --locked --manifest-path experimental/rune/Cargo.toml --bin rizzdaw-rune -- --snap experimental/rune/target/smoke.png --tree experimental/rune/target/smoke.json
cargo run -j 2 --locked --manifest-path experimental/rune/Cargo.toml --bin rizzdaw-rune
```

The snapshot and tree paths are relative to the working directory. If using
an external `CARGO_TARGET_DIR`, choose an existing output directory instead.
Look for the centered RizzDAW label in the PNG and its text in the JSON.
The last command opens the native window and runs until closed.

## Source and licensing

[Rune](https://github.com/anomalyco/rune/tree/be411453add75cc6c9fae62d627a54d7a4e9a8a3)
and its five patched crates (`wgpu-hal`, `naga`, `winit`, `sctk-adwaita`,
`parley_engine`) are pinned together at `be411453add75cc6c9fae62d627a54d7a4e9a8a3`.
Update all six revisions together and review the nested lockfile. Cargo only
honors workspace-root patches, so this manifest also repeats the repository's
local `cpal` patch for the Windows stream fix. Rune defaults are off; we opt
into embedded fonts, PNG, tooling, X11 and Wayland client-side titles.

Rune is MIT (2026 Anomaly); its five patches declare MIT and/or Apache-2.0.
The embedded Inter fonts use SIL OFL 1.1 (`crates/rune/assets/Inter-LICENSE.txt`
upstream). Include these notices in any distribution review.

```sh
cargo deny --locked --manifest-path experimental/rune/Cargo.toml --config deny.toml --target x86_64-unknown-linux-gnu check licenses
cargo deny --locked --manifest-path experimental/rune/Cargo.toml --config deny.toml check licenses
cargo deny --locked --manifest-path experimental/rune/Cargo.toml --config deny.toml check sources
```

The Linux license check passes. **Distribution is blocked under the current
policy:** the desktop license check rejects `clipboard-win` 5.5.0 and
`error-code` 3.4.0 (Boost Software License 1.0) through `rune-transfer` →
`arboard` on Windows. The source check rejects the Rune Git URL. Resolve
these with the owner before production adoption.
