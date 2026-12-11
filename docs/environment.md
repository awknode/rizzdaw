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
| cargo-about | 0.9.3 (`cargo about --version`, checked during T-02; no `about.toml` yet) |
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

## Dependency policy exceptions and notes

- **serde_json 1.0.157** (published 2026-12-07) is pinned although it is less
  than 7 days old at adoption. Reason: 1.0.154 (the newest release that
  satisfied D-10) is affected by RUSTSEC-2026-0649, RUSTSEC-2026-0650 and
  RUSTSEC-2026-0659 (all patched in 1.0.157), which makes
  `cargo deny check advisories` fail. Security fixes override the 7-day rule;
  the integrator should confirm this exception.
- **assert_no_alloc 1.1.2** is licensed BSD-1-Clause, which is not in the D-7
  allowlist. It is listed in `[workspace.dependencies]` for visibility only
  and is not used by any crate. Using it (R-RT-01 allocation guard) needs an
  owner decision to add BSD-1-Clause to the allowlist, or an in-house
  global-allocator guard instead.
- **wgpu** is pinned to 30.0.2 (not the newest 31.x) because egui-wgpu 0.38
  requires `wgpu ^30.0`.
- `cargo deny` reports a `syn` duplicate (2.x via serde_derive, 3.x via
  thiserror-impl) as a warning; `multiple-versions = "warn"`.
- Cargo 1.100 warns about workspace dependencies not yet used by any member;
  this is expected until Wave 1 crates adopt them.
