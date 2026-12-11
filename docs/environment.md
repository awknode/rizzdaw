# Build environment (T-00 record)

Recorded 2026-12-11 on the reference machine (owner's laptop, Windows 11 x64,
RTX 4070 Laptop GPU).

| Component | Version / status |
|---|---|
| rustup toolchain | stable, MSVC host (`x86_64-pc-windows-msvc`), installed under `%USERPROFILE%\.cargo\bin` |
| rustc | 1.100.1 (20ddd0171 2026-11-25) |
| cargo | 1.100.1 (3acc79c0c 2026-11-05) |
| Pinned toolchain | `rust-toolchain.toml` → `1.100.1` with `rustfmt`, `clippy` |
| MSVC Build Tools | 14.44.35207 |
| Windows SDK | 10.0.26100.0 |
| cargo-deny | 0.22.3 |
| cargo-about | installation in progress during T-01 (see below) |
| eframe smoke test | eframe 0.38 window on the wgpu backend built and ran successfully (exit code 0) — performed by the integrator in T-00 |

## Notes

- In Git Bash shells, run `export PATH="$HOME/.cargo/bin:$PATH"` first.
  `scripts/check.ps1` adds `%USERPROFILE%\.cargo\bin` to `PATH` itself.
- Because `rust-toolchain.toml` pins `1.100.1` by number, rustup installs a
  toolchain named `1.100.1-x86_64-pc-windows-msvc` alongside `stable` (same
  compiler version) the first time cargo runs in the repository.
- Dependency versions follow D-10 (latest release published at least 7 days
  before adoption). Versions were checked against the crates.io API on
  2026-12-11 (cut-off 2026-12-04) and are pinned with `=` in the workspace
  `Cargo.toml` and locked in `Cargo.lock`.
