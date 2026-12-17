# T-284 · V10 Forge editor essentials · Linux review

Code `e4c97ece4150968db9ba08b0d3d3b2c167e2f62a`, including the U2 preset
request at `7db848bc`. The framework-free draft, editor views, desktop
Forge window and print worker match those in the tested combined tree
`737a61624b85265d05d02ae4427a63078ce45ec1` (`44e0affc`). The combined
host also exercises a second style and saved-copy workshop review.

## Four pages at 1280 × 720

Open each image at native size. These are captures of the rendered editor
fixture with Wobble 1/8T, two different oscillators and distinct filters.

| Page | Review | SHA-256 prefix |
|---|---|---|
| [Simple](nl1-visuals/forge/simple-1280x720.png) | Preset search, waveform, four mapped controls and all eight macro sources visible | `308b9fc8e499f45c` |
| [Oscillators](nl1-visuals/forge/oscillators-1280x720.png) | Basic and Square Sail use independent frames and controls | `110063a035f087a9` |
| [Filter](nl1-visuals/forge/filter-1280x720.png) | Low-pass at 800 Hz and high-pass at 125 Hz follow their own panels | `25d6a96a2b509a1f` |
| [Mod](nl1-visuals/forge/mod-1280x720.png) | LFO divisions, envelope stages and route source, destination and depth visible | `2505703ace896d8e` |

The first review found a filter panel indexing error. `5a449001` fixed
it and added an independent test. The four recaptures from `44e0affc`
match the corrected `cfdbe465` + `41e9ef9e` images byte for byte. The
fixture uses `RIZZ_FORGE_CAPTURE` set to an unused absolute directory.

## Host and view checks

`nl1-studioguard-45b1736f02` ran these commands under Xvfb in one Linux
build slot. All **112** desktop, Welcome, view and shell tests run passed.

| Command | Passed | Ignored |
|---|---:|---:|
| `cargo test --locked -p rizzdaw --lib -- forge app::library browser session::lanes session::rack app::trusted project_menu_opens --test-threads=1` | 61 | 2 |
| `cargo test --locked -p rizzdaw --bin rizzdaw -- welcome::tests --include-ignored --test-threads=1` | 9 | 0 |
| `cargo test --locked -p rizz-ui --lib -- browser library model::controller forge --test-threads=1` | 39 | 0 |
| `cargo test --locked -p rizz-ui --test shell -- close_guard unsaved_guard --test-threads=1` | 3 | 0 |

`cargo fmt --check` and `cargo clippy --locked -p rizzdaw -p rizz-ui -p rizz-engine -p rizzdaw-cli --all-targets -- -D warnings` passed. The two
ignored tests require the external Flow and CLAP fixtures. The **overall
batch failed** in separate CLI targets: two critique expectations (installed
Dubstep and saved revision) and one workshop Forge compatibility-print test.
Those are tracked on G1 and A9. The live stdio tests passed on this tree.

The original Enter test referenced missing audio; the resulting modal
blocked input. With a real hashed WAV, Enter and lane drop reached the
bound draft. Cancel leaves the song alone. Explicit Apply, conversion,
post-decode failure, retry, undo, verified reopen and all 128 presets passed.
Independent review found that a veto could leave an earlier close authorized.
`e4c97ece` consumes confirmation once and revokes permission on veto. Tests
now cover a later dirty edit, delayed style completion, replacement, Escape,
same-path reset and a close arriving after a result was already installed.
Grit unlinking, rate-pattern preservation and keyboard navigation passed.

## Expanded host check · `0609c773`

In `nl1-studioexpand-0609c77301`, `cargo test --locked -p rizzdaw -p rizz-ui --no-fail-fast`
passed 764, failed four and ignored 20 executions. The four page PNGs
matched the gallery byte for byte. All Forge editor tests, the browser
handoff and the MIDI veto of both pending preset queues passed. Timing
for `arrange_build_times_32_tracks` reached 104.35 ms p95 against a
100 ms debug ceiling. Three Flow/Forge tests failed during temporary
storage exhaustion: teardown, substituted print (OS error 28) and the
selector's history count. The separate ignored Pressure Lock audition
failed with companion status 4. A CLI roll test reported OS error 28.

## Disk-backed host checks · `901a40a5` · 2026-12-15

`nl1-studiohost-901a40a519` ran on commit
`901a40a5193f29ae6a70fd42c86a8ab6f0cbe8fc`, tree
`704f51043c33914bd7656d5597c9479bf6e39394`. The combined code matches
`ea5f4e45` outside `docs/`. This run used an isolated disk-backed `TMPDIR`,
one test thread, Xvfb and the [same release companion](T-288-review-linux.md).
`cargo fmt --all -- --check` and
`cargo clippy --locked -p rizzdaw -p rizz-ui --all-targets -- -D warnings`
passed. The earlier workspace Clippy check also passed on `0609c773`.

| Command | Passed | Ignored |
|---|---:|---:|
| `cargo test --locked -p rizz-ui --lib -- browser library forge guard` | 35 | 0 |
| `cargo test --locked -p rizzdaw --lib -- app::library forge session::lanes` | 68 | 2 |
| `cargo test --locked -p rizzdaw --bin rizzdaw -- welcome::tests --include-ignored --test-threads=1` | 11 | 0 |
| `cargo test --locked -p rizz-ui --test shell -- --test-threads=1` | 19 | 0 |
| `cargo test --locked -p rizz-ui --test arrange_perf -- --nocapture --test-threads=1` | 1 | 0 |
| `cargo test --locked -p rizzdaw-cli --test agent -- two_roll_chunks_share_the_absolute_rounded_drop_grid` | 1 | 0 |

**135 passed, zero failed.** Both ignored tests need external Flow/CLAP
fixtures. All six previous failures passed here. The four pages again
matched the gallery byte for byte. The checks cover independent filter
curves, step and matrix keyboard labels, rate help, Grit unlinking,
failed Apply and retry, a subsequent dirty close after a veto, and
generation completing as the user releases Cancel. The companion generated
480,000 stereo frames for the Pressure Lock drop, above −20 dBFS RMS,
ending at zero, and cleared its staging area.

The debug arrangement test measured p50 19.34 ms, p95 46.38 ms, p99
62.79 ms and max 92.84 ms. The original `0609c773` binary (SHA-256
`74bfb21e0c2eefaf171a8cb573a8ad378b8d1eb444e23e85786f204e5439f143`)
also ran three times with `arrange_build_times_32_tracks --exact --nocapture --test-threads=1`.
Its p95 values were 44.63, 54.32 and **135.34 ms**: the third run failed.
The 100 ms ceiling is unchanged. A single passing host rerun cannot
establish a stable timing margin or attribute the variance to a code change.

### Alternating comparison with the published preview

`nl1-arrangepair-068d781190` used the same benchmark blob `f4c42f69` on
both sides. `cargo test --locked -p rizzdaw -p rizz-ui --test arrange_perf
--no-run --message-format=json` produced the published debug test (SHA-256
`acd5c0f0abac8acfa296499684c162296d7a9d62ded9fde4d56aecc2856223eb`).
The candidate was the retained `0609c773` binary above. Each pair ran
`arrange_build_times_32_tracks --exact --nocapture --test-threads=1` once
per binary on the same host under Xvfb, alternating which went first.

| Debug p95 (ms) | Pair 1 | Pair 2 | Pair 3 | Pair 4 | Median p95 |
|---|---:|---:|---:|---:|---:|
| Published `068d7811` | 47.92 | 60.54 | 44.50 | 46.23 | 47.075 |
| Candidate `0609c773` | 46.76 | 47.31 | 47.41 | 52.36 | 47.360 |

All eight passed the original limit. The medians differ by 0.285 ms;
the four pairs do not show a consistent slowdown. The prior two failures
remain recorded. Keep checking the integrated tree at the same threshold.

## Verified print decoding · `ff55f8f0` · 2026-12-17

The desktop worker now uses `VerifiedSnapshot::capture` and imports exactly
the captured bytes, retaining the existing receipt freshness and cache guards.
The new regression replaces a WAV with same-format audio after capture. Both
native and engine-rate cache entries must contain the original PCM, and
recapturing the substitute with the original identity must fail. The encoded
snapshot adds temporary worker memory capped at the smaller of eight bytes
per expected frame and 2 GiB, plus 16 KiB for the header.

`ff55f8f08b227ad59d5d8eb3c3bfb133dde88263` integrated with `8ae5e2d9`
as tree `75ae76286dcb4395b90e3d75718e1d59b8cd0812`. Linux passed:

- `cargo fmt --check -p rizzdaw`
- `cargo test --locked -p rizzdaw --lib -- forge --test-threads=1` (32/32 under Xvfb)
- `cargo clippy --locked -p rizzdaw --lib --tests -- -D warnings`
- `cargo check --locked --target x86_64-pc-windows-gnu --all-targets -p rizzdaw` (compilation only)

Results SHA-256 `dca3222dbb87d7bfa331d1e20254d7326b4941b62a6eec452b7c8d7c7d389d2e`.

## Asynchronous recipe host · `d52aee79`

`RecipeScore::stage` returns the verified document and its `PendingPrint`.
It is for saved-score edits such as rack changes that modify the render key.
The existing synchronous `publish` keeps the receipt immediately, as before.
An asynchronous host must retain it in the queued result, check `current()`
before installation and call `keep()` only after successful publication.
Dropping a rejected result rolls back its owned output. Recipe staging does
not authenticate the previous WAV: use `ProjectForge::stage_patch` for a
typed instrument patch that must bind the original backing too.

`d52aee79512b5a008782310c507541dd3cd43474` integrated with `a0df6d78` as
tree `d89f96f0d001ab69f63863277edd49eaebcbe8f8`. Linux passed:

- `cargo fmt --check -p rizzdaw-cli`
- `cargo test --locked -p rizzdaw-cli -- --test-threads=2` (206 passed, five ignored)
- `cargo clippy --locked -p rizzdaw-cli --all-targets -- -D warnings`
- `cargo check --locked --target x86_64-pc-windows-gnu --all-targets -p rizzdaw-cli` (compilation only)

Verified the saved-lane reprint, rack macro, stale-wrapper rejection and
failed-batch cleanup cases. Audit SHA-256
`9d1adad93c85893670628edf7a1a5258058e8f3fe74fc0ee5897bd785a56e33f`.

## Rune consumer · Linux host checks

Windows [delegated the deep editor](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7790995495)
on top of `6652a42a`. The separate `task/rune-forge-draft` worktree hosts
the Rune code. `29049f2ae39333409965f3530a6e53b2c3ba289a` includes the
shared staging API, draft binding, guarded project transitions and receipt
retention through installation. Use the `experimental/rune` workspace with
the locked dependencies and a headless X display on Linux.

| Command | Result at `29049f2a` |
|---|---|
| `cargo test --locked --lib --bin studio --no-run` | Built both test executables |
| `cargo test --locked --bin studio -- --test-threads=1` | 130 passed, zero ignored |
| `cargo test --locked --lib -- --test-threads=1` | 168 passed, one failed, four ignored |
| `cargo clippy --locked --lib --bin studio --tests -- -D warnings` | Passed |

The Studio test drives the 900×360 Devices surface, including matrix changes,
browser replacement refusal, performance mapping, Grit unlink, missing backing,
retry and cancellation after undo removes the instrument. Eight controller
Forge tests passed, including separate undo ownership, cancellation, replaced
input or output inodes and rack reprint cleanup. Studio log SHA-256
`4a9219bf669e11fd2ac3a9a81ff6d9b7e10ec5dc66b2fbddef432f5c414890b2`.

The lone library failure was the Unix save fixture
`controller::save::tests::reject_missing_alias_and_replacement`, also seen
at `0d88c7bd`. At `save.rs:370` it expected dirty history after opening a
clean project and changing only the filesystem. Library log SHA-256
`7944dfc08abdff83abe562b859934b3f454ebcb7e4364837ec6de38909bea66e`.
`3a1a9560` adds a real pan edit and checks its preservation after every
refused save. Native device playback, scaling and accessibility need Windows
verification on the combined branch.

## Scope

This covers the four editor pages and their Linux host. U2's sample and
MIDI work is separate. Use trusted project folders without concurrent file
replacement: the existing print receipt checks file identity, but checking
and unlinking are separate operations. An error opening a receipt after
publication can leave an unreferenced WAV. An in-flight filesystem read can
delay cancellation. Windows focus, device playback, cross-window gestures,
scaling and musician assessment remain open.
