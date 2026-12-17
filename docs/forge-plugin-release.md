# Forge VST3 release packaging and validation

Status: draft release procedure. Forge is not yet release-approved. This file
defines how a candidate package is assembled and what evidence is required;
it is not itself compatibility evidence.

## Package contract

A candidate directory contains:

- `Forge.vst3/` with platform modules in the canonical VST3 architecture
  directories;
- `LICENSE-APACHE` and `LICENSE-MIT` for Forge/RizzDAW;
- `THIRD_PARTY_LICENSES.md` generated with `cargo-about` or an equivalent
  reviewed license inventory;
- `manifest.json` with module hashes, architecture paths, source commit,
  notice hash and caller-supplied validation metadata;
- zip and tar.gz archives of that exact staging tree.

The packager never builds a module implicitly and never treats compilation,
bundle layout or a hash match as host compatibility. Modules must be supplied
explicitly so the builder can distinguish debug, release, GNU and MSVC
artifacts.

## Assembly

From the integrated repository checkout:

```sh
cd plugins/forge-vst3

# Linux release evidence and report
FORGE_PLUGINVAL=/path/to/pluginval \
  cargo test --locked --release machine_readable_parity_report -- --nocapture

# Package the exact release module and the report just written.
python3 package.py \
  --linux target/release/libforge_vst3.so \
  --parity-report target/forge-parity-report.json
```

Windows modules must come from the authoritative Windows/MSVC validation
environment. A `x86_64-pc-windows-gnu` compile may be used only as
compile/export plumbing evidence, never as the release-compatibility claim.
When a validated DLL is available, add it explicitly:

```sh
python3 package.py \
  --linux target/release/libforge_vst3.so \
  --windows /path/to/validated/forge_vst3.dll \
  --parity-report target/forge-parity-report.json
```

The output defaults to `target/forge-vst3-dist`. The script refuses to replace
a non-generated output directory unless `--force` is given, refuses final
output symlinks, builds in a temporary sibling directory and restores the prior
generated output if replacement fails.

## Manifest interpretation

`validation.status: caller_supplied` means the packager copied and hashed a
parity report; it does not prove that report is fresh or was produced on the
release machine. Check at least:

- `validation.report_source_commit`;
- `validation.source_commit_matches_package`;
- `validation.audio_comparison_count`;
- module `sha256`, `bytes`, `architecture` and `bundle_path`;
- `third_party_notices.sha256` and `source`.

A commit mismatch is not automatically fatal for docs-only later commits, but
the release manager must understand and record the reason. For a release
candidate, regenerate the report and package at the exact candidate commit.

## Required release gates

A release candidate must not ship until all applicable rows are green:

| Gate | Required evidence |
| --- | --- |
| Shared architecture | no copied Forge DSP/preset implementation in adapter crates |
| Linux harness | full `forge-vst3` suite with actual `.so` load and bitwise parity |
| External validator | pluginval strictness 5 executed against the actual release module |
| Native host | RizzDAW scans and renders the compiled VST3 through its host path |
| Windows | MSVC build, actual DLL load, pluginval/host matrix and timing evidence |
| State/automation | complete session restore, preset replacement, dense automation and drift matrix |
| Realtime | no audio-callback allocation/lock/I/O violations in harness coverage |
| Performance | release build measured on target machines, not only a development VM |
| Licenses | generated third-party notices shipped and hash-recorded |
| Packaging | correct architecture layout, module hashes and non-destructive replacement behavior |
| Editor | shared professional editor embedded and validated in named hosts |
| Documentation | install, upgrade, known-limitation and rollback notes finalized |

macOS requires its own module, signing/notarization decision, host validation
and package layout before it can be listed as supported.

## Install locations

After release approval, install the entire `Forge.vst3` directory, not just
the inner binary:

- Windows: `C:\Program Files\Common Files\VST3\Forge.vst3` for system-wide
  installation, or `%LOCALAPPDATA%\Programs\Common\VST3\Forge.vst3` for
  one user where the host scans the user location;
- macOS: `/Library/Audio/Plug-ins/VST3/Forge.vst3` system-wide or
  `~/Library/Audio/Plug-ins/VST3/Forge.vst3` for one user;
- Linux: `~/.vst3/Forge.vst3` for one user, or the distribution-appropriate
  `/usr/lib/vst3`, `/usr/lib64/vst3`, `/usr/local/lib/vst3` or
  `/usr/local/lib64/vst3` location.

Rescan plugins in the host after replacement. Keep the prior generated package
until the host validates the replacement.
