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
Recheck those failures with isolated temporary storage before sign-off.

## Scope

This covers the four editor pages and their Linux host. U2's sample and
MIDI work is separate. Use trusted project folders without concurrent file
replacement: the existing print receipt checks file identity, but checking
and unlinking are separate operations. An error opening a receipt after
publication can leave an unreferenced WAV. An in-flight filesystem read can
delay cancellation. Windows focus, device playback, cross-window gestures,
scaling and musician assessment remain open.
