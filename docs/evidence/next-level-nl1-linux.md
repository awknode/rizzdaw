# NL1 Linux integration checks

## `a30324b` · Q1, Q3, X0, V1 and V2

`bash scripts/check-linux.sh` completed formatting, both locked standalone
checks (including GUI test targets) and `cargo clippy --locked --workspace
--all-targets -- -D warnings` before a restart interrupted compilation. The
remaining steps ran individually against the same commit with Xvfb and
without snapshot updates.

| Check | Result |
|---|---|
| `cargo test --locked --workspace --no-fail-fast` | Exit 101: 1,408 passed, 7 failed, 33 ignored. Only `rizz-engine --test routing_v2` failed: the seven outstanding graph contracts recorded at B0. |
| `cargo test --locked -p rizz-persist --features fault-injection` | 76 passed. |
| `cargo deny --offline check licenses bans advisories` | Initially unavailable. Retried with the 0.22.3 Linux musl release verified against upstream archive SHA-256 `f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c`. Licenses, bans and cached advisories passed. |
| `pwsh -NoProfile -File scripts/cleanroom-check.ps1` | Passed, 1,964 files. |
| `cargo build --locked -p rizzdaw-cli -p rizz-test-plugin` | Passed. |
| `cargo test --locked --manifest-path benches/perf/Cargo.toml` | 6 passed. No throughput claim. |
| `cargo test --locked --manifest-path tests/journeys/Cargo.toml --features gui` | 16 passed. These are existing standalone journeys; the NL1 acceptance journeys remain open. |
| `python3 scripts/check-afterglow.py --cli <cli>` | 384,000 stereo PCM24 frames at 48 kHz; same bytes at blocks 64/512/4096, SHA-256 `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`. |
| `python3 tools/check-cpal.py` and `python3 tools/check-assets.py --base origin/main` | 74 pristine and 9 locally pinned; asset check passed. |
| `python3 tools/check-renders.py <cli>` | Passed all three showcase oracles. Matching hashes at 512/4096: Gravity `93e029c36347…`, Neon Cathedral `0740e2755f8a…`, Paper Lanterns `1704522f2a1b…`. |
| `python3 tools/render-parity.py <cli> <out> --revision <sha> --profile 'dev debug=0' --plugin <test-plugin>` | Passed 80 renders and 120 comparisons on Linux. |
| `python3 -B examples/factory/generate.py <cli> --check --render` | Passed all 13 reported levels and the byte comparison. |

## `9905318` · V3, V4 and B1 candidate

Separate checkout based on `a30324b` so the earlier CLI renders stay on their
original revision. Merges `0ac60da`, `69f48a8` and `8992b07`, followed by
production registration of `forge::env` and `motion::lfo`.

| Check | Result |
|---|---|
| `cargo fmt --all -- --check`, `git diff --check a30324b`, `python3 tools/check-assets.py --base origin/main` | Passed. |
| `cargo test --locked -p rizz-dsp --no-fail-fast` | 134 passed. |
| `cargo test --locked -p rizz-dsp --features forge-contracts --test forge_contracts -- --skip forge::voice:: --skip forge::matrix::` | 42 passed; 8 V5 contracts explicitly filtered. This harness exercises some of the same code as the DSP suite. |
| `cargo clippy --locked -p rizz-dsp -p rizz-engine --all-targets -- -D warnings` | Passed. |
| `cargo test --locked -p rizz-engine --no-fail-fast` | Exit 101: 211 passed, 1 failed, 4 ignored. Routing v2: 9/10, remaining failure `ghost_key_ducks_while_muted` (B2). |

Compared `crates/rizz-engine/{tests/routing.rs,tests/routing_time.rs,src/mix/dsp/tests.rs}`
with `745e4ab` using `git diff --exit-code`; all three matched. No Windows
verification, real-device run or playable milestone sign-off in these results.

## `282d656` · G0, A3 and Q2 candidate

`cargo fmt --all -- --check`, `git diff --check 9905318` and the asset
check against `origin/main` passed. In one private build slot:

* `cargo build --locked -p rizzdaw-cli` and `python3 -B examples/styles/check.py <cli>`
  passed all six checks, including a rendered synthesized rack and repeatable
  project generation. The six-section, 64-bar fixture uses 99/128 actions.
* `cargo test --locked -p rizz-engine --lib analysis::wobble::` passed six.
* `cargo test --locked -p rizzdaw-cli -p rizz-audio-io --no-fail-fast`
  passed 165, ignored two. Windows-only tests are excluded on this host.
* `cargo clippy --locked -p rizz-engine -p rizz-audio-io -p rizzdaw-cli
  --all-targets -- -D warnings` passed.

Still needed: wire the detector into `listen`, confirm the new start/stop
cycles on Windows, and run the full candidate gate before handoff.

## `19f3a7f` · V5 matrix and voices

* `cargo fmt --check`, `git diff --check 95add37` passed.
* `cargo test --locked -p rizz-dsp --no-fail-fast` passed 148.
* `cargo test --locked -p rizz-dsp --features forge-contracts --test forge_contracts`
  passed all 56, none filtered. This overlaps the DSP suite. It covers
  32 voices × 16 unison, repeated steals across block edges, and a populated
  log-cutoff route with a wheel multiplier and order-sensitive cancellation.
* `cargo clippy --locked -p rizz-dsp --all-targets --features forge-contracts -- -D warnings` passed.
* `cargo test --locked -p rizz-engine --test rt_safety --test routing_time --test transport`
  passed 33. V8 still owns the full renderer demonstration.

## `9549c7b` · A2, A3 and K8 together

`cargo fmt --check`, `git diff --check 7a58725..HEAD` and
`cargo clippy --locked --workspace --all-targets -- -D warnings` passed.
`cargo test --locked -p rizz-engine --lib analysis::` passed 29;
`cargo test --locked -p rizzdaw-cli --bin rizzdaw-cli rack::` passed 10;
`cargo test --locked -p rizzdaw-cli --test rack` passed 7. The same three
engine targets as above passed 33 again. These are targeted results.

## `58182d6` · B2 and native source groundwork

* `270d95c`: `cargo test --locked -p rizz-core` passed 87 unit tests and one
  doctest. `cargo clippy --locked -p rizz-core --all-targets -- -D warnings`
  passed. Native slot ownership, bounded opaque patch, duplicate identities,
  edit/undo/redo and core serialization covered. `a9cc7ee` adds the opt-in
  file adapter. Production readers still use the ordinary audio backing
  until the host verifies the actual score, registry and print.
* B2 branch `227dab1` + review `07eec8f`: `cargo test --locked -p rizz-engine
  --test routing --test routing_time --test routing_v2 --test routing_sends
  --test routing_compat` passed 35 tests including all 10 routing v2 tests;
  one external CLI comparison ignored in that batch. `--lib mix::dsp` passed
  7. Scoped Clippy passed. The protected three v1 blobs match `745e4ab` in
  the merged tree. Full-candidate checks and the external CLI comparison
  are separate from these results.

### Integrated checks, `58182d6`

* `cargo test --locked -p rizz-persist --features fault-injection --no-fail-fast`:
  78 passed, including native extension round trips and opaque fallback.
* `cargo test --locked -p rizz-engine -p rizzdaw-cli --no-fail-fast`: engine
  235 passed (including one doctest), five ignored; CLI 108 passed, one
  ignored. No failures. Protected routing blobs match `745e4ab`.
* `cargo clippy --locked --workspace --all-targets -- -D warnings` reported
  `cmp_owned` in `native_slot.rs`. `fa8e817` compares the test fixture as
  JSON values instead. Repeat workspace gate queued.

## `276b729` · B3 external keys

Branch verification before staging, with the three protected blobs unchanged:

* `cargo test --locked -p rizz-engine --test routing_keys --test routing --test routing_time --test routing_sends --test rt_safety --test transport --no-fail-fast`:
  52 passed on `b33dc68`, including five guarded detector tests. Settled DC
  followed by a silent key no longer opens the Gate. A bypass/resume with
  64 frames of compensation retains the pending pulse at offset 32.
* `cargo test --locked -p rizz-engine --lib --no-fail-fast`: 73 passed, two
  ignored. `cargo clippy --locked -p rizz-engine --all-targets -- -D warnings` passed.
* The application batch queued at `de52e66` was not revision-pinned.
  `cargo test --locked -p rizzdaw --lib session::mix::` passed four, including
  move/delete/failed edit and undo/redo. `cargo test --locked -p rizz-ui --lib views::devices::`
  passed 11. `cargo clippy --locked -p rizzdaw -p rizz-ui --all-targets -- -D warnings` passed.
* Review `bfea3b1` cleared the detector-history finding. Native window tests
  and the plugin input path remain Windows handoff items.

## `93da368` · simultaneous track and master capture

`cargo test --locked -p rizz-engine --test listen_tap --test routing_keys
--test rt_safety --test transport --test routing_time --no-fail-fast` passed
40 tests. A hard-panned key drove a 12 dB duck on a separately panned
target with a −6 dB fader. The allocation-guarded tap followed the target
and the master matched the no-tap render at caller sizes 64, 256, 480, 512
and 4096, including internal 64-frame splits and a short final block.
`cargo test --locked -p rizz-engine --lib` passed 84 with two ignored.
`cargo clippy --locked -p rizz-engine --all-targets -- -D warnings` passed.

## `338c208` · standalone Forge audition

The test driver ran as a temporary Cargo example on an isolated archive of
the V8 branch (`cargo run --locked -p rizz-engine --example forge_demo --
<new-wav>`). It rendered 18 notes through `Patch::wobble()` at 140 BPM
and 48 kHz. The stereo float samples were bit-identical across 64, 512 and
4096 frame partitions; raw peak 0.12499665. For audition the driver applied
one constant gain and wrote 658,286 stereo PCM16 frames, −3.0 dBFS, zero
rail samples. SHA-256 of `forge-338c208-140bpm.wav`:
`c7932986766bc93b2ca63c18b672cbb2d80e325372519f5c0135ee95bd9e33ba`.

The two opening notes (MIDI 34, 29) each sustain for 3,600 ticks starting
at ticks 0 and 3,840. The 200–2,000 Hz measurement excluded the first 2,304
and last 1,024 samples of each hold. A3 classified both as `1/8T`:

| Hold | Rate (Hz) | P90−P10 (dB) | Peak-to-trough (dB) |
|---|---:|---:|---:|
| 1 | 7.000 | 13.113 | 20.887 |
| 2 | 7.035 | 14.475 | 23.485 |

J1 remains open for the integrated project, both tempos and its complete
test protocol. Repeat after the V8 chase and handover corrections.

## A2 / A3 · executable listening fixtures

The CLI integration tree `d196ad40af076702d40a17974b6bbad35f44e349`
plus the two A4 modules (`lowend.rs` SHA-256 prefix `49abd499fb`, `key.rs`
prefix `3346222597`) was built in an isolated private target.
`cargo build --locked -p rizzdaw-cli` and `cargo test --locked -p rizzdaw-cli
--test listen --test review --no-fail-fast` passed, two new executable tests
and four existing native review regressions. The [A1 Python suite](../listen-design.md)
run with `RIZZ_LISTEN_CLI` pointing at that debug binary passed 12/12:
centroid/grid, tilt, snare placement, unbiased tempo; band/depth separation,
flat envelopes, per-beat rate changes, triplets; duck, keys, real kick
shoulders and polarity/crest. It checks repeated JSON bytes for each fixture.
`cargo clippy --locked -p rizz-engine -p rizzdaw-cli --all-targets -- -D warnings`
also passed on this snapshot.
Recheck after the low-rate polarity fix, key review and timeline validation.

## `07eec8f` · frozen routing compatibility

Built with `cargo build --locked -p rizzdaw-cli`. Set `RIZZDAW_V1_CLI` to
the preserved v1 binary and `RIZZDAW_CANDIDATE_CLI` to the new debug binary.
`cargo test --locked -p rizz-engine --test routing_compat -- --ignored --nocapture`
passed in 2,569.44 s. All 20 `examples/**/*.rizz.json` files rendered four
bars at block 512 with **byte-identical WAVs** in each pair. SHA-256:

* v1 CLI: `2b12eec28999505c1d5673c45c512ff3d5a3670b0640c423311466ec626aaf0c`
* candidate: `9eb7ea9b31e74ebc495629e66ab903bfffabb91d9a60a93fe1cf476419300bda`

## `fa8e817` · integrated workspace and journeys

* `cargo fmt --all -- --check` and `cargo clippy --locked --workspace --all-targets -- -D warnings` passed.
* `cargo test --locked --workspace --no-fail-fast`: exit 101, 1,518 passed,
  1 failed, 34 ignored. All seven `studio::drums::generate::tests` passed,
  including four/eight-bar builds, short cycles, Euclidean rotation, half-time
  conversion and exact one/two-beat fills. All prior graph failures cleared.
  The sole failure was `rizz-ui --test shell snapshot_devices_dock_1280x720`.
  The new image raised the dock top from y=326 to y=250; `Key high-pass`
  overlapped `Key cutoff`. Retain the mismatch for comparison. Candidate
  `6510dd5` lays out 4 + 4 + 3 knobs and gives the two titles wider cells.
* `cargo test --locked -p rizz-persist --features fault-injection` passed 78/78.
  `cargo deny --offline check licenses bans advisories`, `pwsh -NoProfile -File
  scripts/cleanroom-check.ps1`, `python3 tools/check-cpal.py` and `python3
  tools/check-assets.py --base origin/main` passed.
* `cargo test --locked --manifest-path benches/perf/Cargo.toml` passed 6/6.
  `cargo test --locked --manifest-path tests/journeys/Cargo.toml --features gui`
  passed 18/18, including the clean and lossy punch range with all three
  count-in settings and overdub at frame 384,000. Real WASAPI is Windows-only.
* `cargo build --locked -p rizzdaw-cli -p rizz-test-plugin` and its `--release`
  counterpart passed. With `cli` set to that release binary and `plugin` to
  the matching test plugin, `python3 scripts/check-afterglow.py --cli "$cli"`
  reproduced `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`
  at 64/512/4096. `python3 tools/check-renders.py "$cli"` passed the showcase.
  `python3 tools/render-parity.py "$cli" "$CARGO_TARGET_DIR/parity" --revision
  "$(git rev-parse fa8e817)" --profile 'release debug=0' --plugin "$plugin"`
  passed 80 renders and 120 comparisons. `python3 -B examples/factory/generate.py
  "$cli" --check --render` passed byte comparison; `python3 -B examples/styles/check.py
  "$cli"` passed. Gate exit 1 from the UI snapshot above; all other stages
  exited zero. These results predate the integrated Forge host and Pump.

## `9ad1d12` · score compiler

`cargo test --locked -p rizz-engine --lib --test forge_score --test synth
--test live_instrument --test listen_tap --test rt_safety --test transport
--test routing_time --no-fail-fast` passed 140 tests, 2 ignored. The three
new score tests cover trimmed and overlapping notes, original ticks, malformed
input rollback, wrapper changes and lane exhaustion. `cargo clippy --locked
-p rizz-engine --all-targets -- -D warnings` passed. Subsequent live host
and duplication changes require their own verification.

At `1224cae`, the expanded engine test and Clippy commands both stopped at
E0599 in `tests/forge_score.rs`: `submit_plan` needed `EngineCommandSink` in
scope. Correction `c550b5d` is queued for a new run. The planned `6510dd5`
catalog run was superseded before admission to include the same correction.

## `c550b5d` · first integrated native playback run

`cargo test --locked -p rizz-engine --lib --test clocked_effects --test
forge_score --test forge_wobble --test synth --test live_instrument --test
listen_tap --test rt_safety --test transport --test routing_time --test
routing_keys --no-fail-fast` → 162 passed, 0 failed, 2 ignored. Includes the
live-or-print selection and guarded voice transfer test. `cargo clippy
--locked -p rizz-engine --all-targets -- -D warnings` passed. The independent
[Forge](T-250-host-review-linux.md) and [Pump](T-247-host-review-linux.md)
reviews identified additional cases outside this run. At `060d30a` a new
batch includes rack admission, competing patterns, duplicate IDs, detached
scores and encoded size limits. Production Forge remains opt-in only.

On `9ebe877`, `cargo test --locked -p rizzdaw --lib -- session::arrange::
studio::drums::generate:: session::mix::` passed 19 tests. `cargo clippy
--locked -p rizzdaw --all-targets -- -D warnings` stopped because the isolated
archive omitted `examples/afterglow/glass.mid`. The new batch includes the
whole Afterglow fixture.

`xvfb-run -a cargo test --locked -p rizzdaw --test mixer_window` at
`d6ecf0d` had 9 passes, 3 failures and one ignored: two Devices tabs matched,
the View label included its shortcut, and headless texture deltas were
dropped. Corrected harness `6518091` queued. Native J8 remains outstanding.

The [Q5 report](T-214-linux.md) was reviewed at `88bf824`. At `060d30a`,
`python3 -B tools/test_check_soak.py` passed all seven cases. `python3 -B
tools/check-soak.py docs/evidence/soak/linux-null-20c6107.json` again exited
1 with the expected device, duration and deadline/xrun reasons. The numeric
gate needs a separate physical Windows run.

## `365bc45` · Devices dock visual approval

On `c550b5d` the previous reference differed by 5,802 pixels at threshold
0.6. All changed RGB pixels are inside (996,432)–(1219,649) exclusive, on
the Compressor controls. The dock starts at y=326 again. Key, Key high-pass
and Key cutoff are separately legible. Replaced only that Linux reference
after visual inspection (SHA-256 `c7c2ef4cabcae83cd1a25d657754c19c25cf9fb8353ad3dec14ae57ee3707f48`).
`xvfb-run -a cargo test --locked -p rizz-ui --test t21_views --test shell
--no-fail-fast -- compressor_key_controls_fit snapshot_devices_dock
--test-threads=1` passed both checks at `365bc45`, without snapshot updates.

## A4 · listening and integration

On `da5abc7` plus `08fddc8` key and low-end analysis sources, `cargo build
--locked -p rizzdaw-cli`, `cargo test --locked -p rizzdaw-cli --test listen
--test review --no-fail-fast` (2+4), `cargo test --locked -p rizz-engine
--test listen_tap` (3), the Python oracle from `docs/listen-design.md`
with `RIZZ_LISTEN_CLI` set to the debug executable (12/12) and `cargo clippy
--locked -p rizz-engine -p rizzdaw-cli --all-targets -- -D warnings` passed.

The `060d30a` batch (`/tmp/opencode/nl1-8894eaf/host-060d30a.log`) passed
190 tests, two ignored, including nine A4 cases, the nested bus tap, V7's
11 FX tests, 19 arrangement/Studio/mix cases and seven score tests.
`cargo clippy --locked -p rizzdaw -p rizz-dsp -p rizz-persist -p rizz-engine
-p rizzdaw-cli --all-targets -- -D warnings` stopped at `obfuscated_if_else`
in the plan guard, corrected at `23a456b`. Recheck the revised score reader
and [print worker](T-250-print-review-linux.md) after `a8c04e6`.

## `a8c04e6` · print worker and wire limits

The frozen Linux batch `print-a8c04e6.log` passed 124 tests, zero failures
or ignores. Commands: `cargo test --locked -p rizz-score-wire` (2),
`cargo test --locked -p rizz-persist --features fault-injection --no-fail-fast`
(80), `cargo test --locked -p rizz-engine --test forge_score --test forge_print
--test forge_wobble --test rt_safety --no-fail-fast` (7+5+11+19) and
`cargo clippy --locked -p rizz-score-wire -p rizzdaw -p rizz-dsp -p rizz-persist
-p rizz-engine -p rizzdaw-cli --all-targets -- -D warnings` (passed). These
checks predate the three new [save regressions](T-250-host-review-linux.md).

## Two-worker cutover · Pump and the four-rate detector

The frozen `cfa3b9b` run (`host-cfa3b9b.log`) finished with 237 passes,
seven failures and one ignored. The duplicate-identity, Studio side-map and
exact-budget pretty export cases all passed, as did scoped strict Clippy.
Six shell snapshots and the positive post-modal fader gesture failed.
We confirmed the two new controls at both widths and updated only the six
Linux toolbar images at `ae3ff14`. The shortcut list extended outside its
panel. After `dd77902`, `cargo test --locked -p rizz-ui --test shell --
snapshot_ --test-threads=1` under Xvfb passed eight cases; the one mismatch
was the shortcut dialog itself. Its final row and key caps now fit. Reviewed
and updated the Linux shortcut reference only at `34fd157`.

The Audio batch (`two-astra/nl1-audio-a0e19bafc6.log`, base `70f8608`)
ran the following commands against the committed T-254/T-246/T-252/T-248
overlay. All 66 tests passed:

* `cargo test --locked -p rizz-dsp --lib -- squash:: auto_filter:: rate_pattern:: osc_extras::` (37).
* `cargo test --locked -p rizz-engine --test rate_pattern_listen --test clocked_effects --test rt_safety --no-fail-fast` (1+9+19).

The detector fixture modulates a real 750 Hz carrier at 48 kHz and measures
the middle four beats using spectral frames, with audio on both sides.
At 140 and 150 BPM the four rates were identified as 1/4, 1/8, 1/8T and
1/16, each within 3%. Five block sizes and a non-grid seek matched. This
checks V4 → M7 → A3. It does not certify J1 or the production patch loader.

The Pump host suite covers transport, keyed PDC padding, tempo and history
changes, exact v1 budget admission and swaps. See the [independent timing
review](T-247-timing-review-linux.md) and [rack admission check](T-247-host-review-linux.md).
The initial Clippy run failed because an M2 test called the pre-CR-016
factory API. `1e2ae52` fixed that test. On the same four heads, `cargo test
--locked -p rizz-engine --lib modulators::` passed 15 tests and `cargo clippy
--locked -p rizz-dsp -p rizz-engine --all-targets -- -D warnings` passed
(`two-astra/nl1-modulation-7d65a22337.log`).

## W1 and M7 scoped reruns

At `74d6e9f` (`two-astra/lead-74d6e9f.log`) 86 passed, zero failures,
zero ignored. Run in a frozen source archive under Xvfb, 2 Cargo jobs,
`UPDATE_SNAPSHOTS` unset, all commands exited 0:

* `cargo fmt --check`
* `cargo test --locked -p rizz-engine --lib -- forge_node:: modulators::` (19).
* `cargo test --locked -p rizz-engine --test rate_pattern_listen --test forge_wobble --test forge_print --test rt_safety --no-fail-fast` (1+11+5+19).
* `cargo test --locked -p rizz-ui --test shell --test t21_views --no-fail-fast -- --test-threads=1` (19+12, including all nine shell image cases).
* `cargo clippy --locked -p rizz-engine -p rizz-dsp -p rizz-ui --all-targets -- -D warnings`.

In the Studio overlay with `7b4c632` (`two-astra/nl1-studio-fa9a28d02c.log`),
`cargo test --locked -p rizzdaw --lib -- mixer host_modal` passed 3 cases
and `cargo test --locked -p rizzdaw --test mixer_window` passed 12 with one
ignored. This includes the post-dismissal positive control and undo. Two
separate A5 CLI tests in that batch failed. The [independent review](nl1-queue-review.md)
accepted W1 and the scoped rate-pattern changes. J8 native Windows checks
and a complete integration gate remain outstanding.

## Studio corrections and Forge compatibility

Studio (`two-astra/nl1-studio-43caed984e.log`) passed 71 tests, one ignored,
and scoped strict Clippy. The combined command exited 1 on formatting; the
Studio worker formatted the affected source at `f5610d1` and reported a clean
changed-file rustfmt check and `git diff --check`. The tests preceded that
format-only correction. In particular the five critique fixtures now pass.

* `cargo test --locked -p rizz-engine --lib compose::` (4).
* `cargo test --locked -p rizzdaw-cli --bin rizzdaw-cli -- studio:: critique::` (17).
* `cargo test --locked -p rizzdaw-cli --test critique --test listen --test agent --no-fail-fast` (5+2+10).
* `cargo test --locked -p rizz-ui --lib -- vm::mixer views::mixer app_shell::docks` (18).
* `cargo test --locked -p rizzdaw --lib -- mixer host_modal` (3).
* `cargo test --locked -p rizzdaw --test mixer_window` (12, one ignored).
* `cargo clippy --locked -p rizz-engine -p rizzdaw-cli -p rizz-ui -p rizzdaw --all-targets -- -D warnings`.

Print batch (`two-astra/nl1-print-78a5ea1eff.log`, `a807c81` + `0c0b2aa`
and `7116c8d`): 71 passed, zero failed, zero ignored. `cargo fmt --check`
and `cargo clippy --locked -p rizz-dsp -p rizz-engine --all-targets -- -D warnings`
passed. Commands:

* `cargo test --locked -p rizz-engine --lib -- forge_ modulators::` (19).
* `cargo test --locked -p rizz-engine --test forge_print --test forge_score --test forge_wobble --test rate_pattern_listen --test rt_safety --no-fail-fast` (6+7+11+2+19).
* `cargo test --locked -p rizz-persist --test native_slot` (7).

Track patterns survive save/reopen and the tick-2000 seek. Forge print
verification reconstructs key and span against supplied render inputs and
checks the actual WAV. Tests cover opaque resave, stereo tail, a cutoff edit,
stale metadata and damaged media. Production input resolution and save wiring
remain open. The opaque reader fixture runs locally, without native Windows.

## B5 · NightDrive recipe at `08087d9`

`two-astra/acceptance-08087d9.log`: reused the original ten-action `version:1`
JSON directly from `apps/rizzdaw/src/acceptance_tests.rs`. The following CLI
sequence exited 0 in a private temporary directory:

```sh
rizzdaw-cli new-song seed --bars 8 --bpm 96 --root 45 --scale minor
rizzdaw-cli beat breaks seed/Breaks.wav --bpm 96
rizzdaw-cli apply seed/Song.rizz recipe.json seed/NightDrive.rizz
rizzdaw-cli overview seed/NightDrive.rizz
```

`cargo test --locked -p rizzdaw-cli --test agent --test route_v2 --no-fail-fast`
passed 11+5, including the exact graph errors, sibling send preservation and
17/64-bar recipe edit/reopen. The rest of the run passed five generator tests,
43 MIDI/mixer unit cases, and 12 mixer window cases (one ignored). The engine
test compilation and Clippy failed at `tests/synth.rs` because the new test
did not unwrap `with_source_offset`. Corrected in `a3e1eec`; rerun required.
This recipe check does not run the native plugin portion of NightDrive.

## `c8b90d5` · full Linux candidate · 18 of 19 stages passed

Ran the revision-pinned `candidate_gate.py c8b90d5` under Xvfb, two Cargo
jobs and two test threads in `build_slot.py`. Local stage logs are under
`/tmp/opencode/nl1-8894eaf/gate-c8b90d5daa/`. Exit 1 after 21 min 31 s.

* `cargo test --locked --workspace --no-fail-fast`: 1,747 passed, two failed,
  30 ignored. The long-pattern front-trim test, the Shaper host/bypass test,
  Crush owner and reopen tests and the shell screenshot suite passed.
* `palette::tests::keywords_match_with_penalty` selected the mixer window
  for `rewind`. `2064b51` orders explicit words above scattered matches.
* `refuses_overwrites_traversal_and_bad_options_without_output` still expected
  17 bars to fail. `cffe964` rejects 65, tests 64 through new-song/reopen and
  checks a desktop preview note at tick 245759. Both fixes await a rerun.
* Formatting, performance and journey checks, strict workspace Clippy, 83
  fault-injection suite tests, dependency/clean-room/CPAL/asset checks, six
  performance tests, debug and release builds, and all 18 GUI journeys passed.
* Afterglow, showcase, 80 renders / 120 parity comparisons, factory byte
  comparison and six style checks passed. No native Windows or hardware results.

### X2 and X3 · host acceptance from `c8b90d5`

`cargo test --locked --workspace --no-fail-fast` above included 14 Shaper
and ten Crush DSP passes (transfer points, bias, aliasing, bit and rate
reduction, deterministic jitter), plus all three `bass_effects` host tests.
The Shaper impulse at 2,000 arrived at 2,120 with exact bypass across all
three modes and five partitions. Crush carried state only for the same
owner and reproduced its seeded stereo jitter on reopen. [Host review](nl1-bass-host-review.md)
`c01a0cb` approved the frozen host diff. Verified origin task tips T-255
`33bfeb7`, T-256 `a5414ef`.

### A5 · critique follow-up `20bada3`

`two-astra/nl1-critique-12ff2731f1.log`: `cargo fmt --check`,
`cargo test --locked -p rizzdaw-cli --bin rizzdaw-cli -- critique:: studio::`
(19 passed), `cargo test --locked -p rizzdaw-cli --test agent --test critique --test route_v2 --test listen --no-fail-fast`
(23 passed), `cargo clippy --locked -p rizzdaw-cli --all-targets -- -D warnings`
all passed. Bass evidence now disagrees with the master in both directions
in a regression. The route check uses the measured duck and rejects feedback.

### X1, X4 and prepared playback · `608fb6d`

`two-astra/nl1-seek-1b4bf3a6a6.log` passed `cargo fmt --check` and:

```sh
cargo test --locked -p rizz-engine --lib -- modulators:: engine::
cargo test --locked -p rizz-engine --test modulation_inserts --test effect_lanes --test transport --test rt_safety --test wobble_inserts --test clocked_effects --test bass_effects --test synth --no-fail-fast
cargo clippy --locked -p rizz-dsp -p rizz-engine --all-targets -- -D warnings
```

16 library and 70 integration tests passed. Squash at 600 Hz matched the
−40→−32 and −6→−19.5 dBFS curves within 0.5 dB. Auto Filter's real A3
detector found 1/8 at 140 BPM (±3%); wraps and delay compensation passed.
These supplement the nine Squash and 14 Auto Filter DSP passes at `c8b90d5`.
[Independent host review](nl1-insert-host-review.md). M7 assignment belongs
to the structural pattern work. The prepared seek cases cover the resident
engine only, with a 600 s prefix cap. The desktop still needs cancellation
before any fast-path parameter or media revision change.

## `3c0ff06201ff59de2964f36276870a854c2d477b` · published Linux preview

19/19 stages passed with two Cargo jobs, two test threads and Xvfb. Command
and result log directory: `gate-3c0ff06201/`, service `nl1-gate-3c0ff06`.
Each log's first line pins the SHA. The release CLI and plugin below used
`CARGO_PROFILE_RELEASE_DEBUG=0`. No reference images were regenerated.

```sh
cargo fmt --all -- --check
cargo check --locked --manifest-path benches/perf/Cargo.toml
cargo check --locked --manifest-path tests/journeys/Cargo.toml --tests --features gui
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --no-fail-fast
cargo test --locked -p rizz-persist --features fault-injection
cargo deny --offline check licenses bans advisories
pwsh -NoProfile -File scripts/cleanroom-check.ps1
python3 tools/check-cpal.py
python3 tools/check-assets.py --base origin/main
cargo test --locked --manifest-path benches/perf/Cargo.toml
cargo build --locked -p rizzdaw-cli -p rizz-test-plugin
cargo test --locked --manifest-path tests/journeys/Cargo.toml --features gui
cargo build --release --locked -p rizzdaw-cli -p rizz-test-plugin
python3 scripts/check-afterglow.py --cli "$cli"
python3 tools/check-renders.py "$cli"
python3 tools/render-parity.py "$cli" "$out" --revision 3c0ff06201ff59de2964f36276870a854c2d477b --profile 'release debug=0' --plugin "$plugin"
python3 -B examples/factory/generate.py "$cli" --check --render
python3 -B examples/styles/check.py "$cli"
```

Workspace: 1,755 passed, zero failed, 30 ignored. Both earlier failures
passed, including the 64-bar reopen and 65-bar rejection checks. Separate
runs: 83 persistence, six perf, 18 GUI journeys and six style checks passed.
All 80 renders / 120 parity comparisons, showcase and factory byte checks
passed. Afterglow matched the original PCM24 SHA-256 `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`
at 64/512/4096. Verified the three protected routing blobs, preview ancestry,
`git diff --check 8761ae8..3c0ff06`, and the live preview tip after push.
Native Windows, device soak, milestone journeys and Forge performance remain open.

### V11 · `10752b9` and V8 worker inputs `3d54b7e`

`two-astra/nl1-waves-03f5aebea2.log` pinned to `3c0ff06` with both task
overlays. `cargo fmt --check` and `cargo clippy --locked -p rizz-dsp -p
rizz-persist -p rizz-engine --all-targets -- -D warnings` passed.

* `cargo test --locked -p rizz-dsp --release --lib -- forge::recipes:: --test-threads=1 --nocapture`:
  two passed. Building each recipe from spectrum through mip levels took
  1.149662–5.595216 ms across 48 tables. Basic harmonic ratios, unique
  shapes, DC, peak and finite checks passed. This times worker builds only.
* `cargo test --locked -p rizz-persist --features fault-injection --no-fail-fast`:
  84 passed, including preservation of rejected raw instrument slots.
* `cargo test --locked -p rizz-engine --test forge_print --test forge_wobble --test forge_score --no-fail-fast`:
  26 passed, one failed before DSP in the previously identified malformed
  bypass test fixture (`forge_wobble.rs:124`). The corrected input was not in this pin.

### Combined worker handoffs before `57c5658`

* `nl1-source-9404b02025.log` (`840a346` + `9f2977b`): `cargo fmt --check`,
  `cargo test --locked -p rizz-engine --test forge_print --test forge_wobble --test modulation_inserts --no-fail-fast`
  (28 passed), `cargo test --locked -p rizz-persist --test native_slot` (8 passed),
  `cargo clippy --locked -p rizz-persist -p rizz-engine --all-targets -- -D warnings`
  passed. This closes the malformed fixture and exercises both changed and
  unchanged table contents for enabled and disabled slots.
* `nl1-followers-8c83b309c1.log` (`d971ce0` + `f315732`, `64a3242`): 88 Rust
  passes across `cargo test --locked -p rizz-engine --lib -- modulators:: engine::`
  and `cargo test --locked -p rizz-engine --test modulation_inserts --test effect_lanes --test transport --test rt_safety --test wobble_inserts --test clocked_effects --test routing --test routing_time --no-fail-fast`.
  Formatting, strict engine Clippy and `python3 -B tools/check-assets.py --base d971ce0`
  passed. `python3 -B examples/styles/test_sound.py` failed the snare body test.
  `900742f` measures the 185 Hz component with both quadratures at the same threshold.
* `nl1-journey-764d584497.log` (`bbc60eb` + `dc09dac`, `688b5fb`): 62 passes
  including the mixer Key selector and style tests. J7 wet gain compared a
  center-panned signal with a unity-pan reference; `listen` expected native
  input rather than JSON. `0bdb035` changes the fixtures. Formatting and strict
  CLI/engine Clippy passed. The four-call CLI journey is separate from model trials.

### Integrated routing, controls, styles and Forge recipes · `57c5658`

`nl1-gesture-7f6614e6eb.log`: base `51f175a` plus the T-231 key tap delta.
155 Rust tests passed, zero failed, zero ignored. All commands exited zero:

```sh
cargo fmt --check
cargo test --locked -p rizz-engine --lib -- key_peak:: modulators::
cargo test --locked -p rizz-engine --test forge_print --test forge_wobble --test j7_routing --test key_meter --test routing_keys --test modulation_inserts --test rt_safety --test routing --test routing_time --test transport --no-fail-fast
cargo test --locked -p rizzdaw-cli --test j7_routing --test style --test route_v2 --test critique --test new_song --no-fail-fast
cargo test --locked -p rizz-ui --lib -- views::mixer views::devices vm::mixer
cargo test --locked -p rizzdaw --lib -- session::mix mixer --test-threads=1
cargo clippy --locked -p rizz-engine -p rizz-ui -p rizzdaw -p rizzdaw-cli --all-targets -- -D warnings
python3 -B scripts/check-mcp.py --cli "$CARGO_TARGET_DIR/debug/rizzdaw-cli"
python3 -B examples/styles/test_sound.py
```

The right-only key pulse at sample 17 first reached the meter at 81 after
64 frames of delay, with muted pre/post levels 0.5 and zero. No key audio
reached the master. The GUI counted two send knobs when collapsed at both
three and eight sends, and one native undo step after a multi-frame duck
slider drag. J7's gain and native file corrections both passed. MCP style
discovery matched the CLI and rejected path arguments. Seven procedural
sounds regenerated byte-identically. A fresh catalog reproduced the saved
Forge timbre, and a changed table invalidated the matching-name print.

### Relocating verified prints · `9d7d89e`

`nl1-relocate-e4398275e8.log`, base `57c5658` + T-250. The first run at
`574ed64` passed 14 tests but Clippy rejected an owned comparison. After
switching to a canonical byte comparison all four stages passed:

```sh
cargo fmt --check
cargo test --locked -p rizzdaw-cli --test forge_host --test new_song --test style --no-fail-fast
cargo test --locked -p rizz-persist --test native_slot
cargo clippy --locked -p rizzdaw-cli --all-targets -- -D warnings
```

Six CLI and eight persistence tests passed, zero failed or ignored. An
opted-in worker converted editable bass clips, opened the moved project,
played without decoded media and refused an atomic save after the WAV
changed. Default readers still see a compatibility print.

### Editor queue and G8 output safety

`nl1-editors-ea95620b58.log`: 58 passes and one failed double-click fixture
at `94c9bca`; strict Clippy passed, CLI chains filter matched zero tests.
`8ff3a4a` corrects simulated frame timing and needs a runtime rerun.
At `372729a`, `python3 -B examples/styles/test_sound.py -v` passed 3/3,
including byte regeneration and refusal of both a directory symlink and
an existing pack. `python3 -B tools/check-assets.py --base 900742f` and
`git diff --check` passed.

## `8cd0760449f5fbcd72f2acb82d0486b3f4139692` · Linux candidate held

The same 19 commands as `3c0ff06` above, with `--revision` set to this
candidate, passed under `nl1-gate-8cd0760` (`gate-8cd0760449/`). The
read-only publication audit checked log pins, live ancestry, protected
routing files, clean diff, full parity and required regressions. Workspace:
1,818 passed, zero failed, 30 ignored. Separate passes: 85 persistence
fault tests, six performance tests, 18 GUI journeys, six style checks,
Afterglow, showcase, 80 renders / 120 comparisons and factory byte checks.

This pin predates the G8 output-directory fix. The follow-up `1d97a8c`
adds only `cdc627a` review evidence and `372729a` generator safety and tests.
`python3 -B examples/styles/test_sound.py -v` passed 3/3 on that pin. A
new full run was submitted before publication.

## `1d97a8cd902cd37b1197cc002ae1f68b4a897a5a` · published Linux preview

The 19-stage gate above ran again with `--revision` pinned to this commit.
`nl1-gate-1d97a8c` completed successfully (`gate-1d97a8cd90/results`).
Workspace: 1,818 passed, 0 failed, 30 ignored. Separate passes: 85 persistence
fault tests, six performance tests, 18 GUI journeys and six style tests.
All 80 renders and 120 comparisons passed, as did the factory byte check.
Afterglow: 384,000 stereo PCM24 frames at 48 kHz, identical at 64/512/4096,
SHA-256 `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`.

`python3 -B /tmp/opencode/nl1-8894eaf/audit_preview.py` verified the stage
logs, live ancestry and protected routing paths. After the fast-forward from
`3c0ff06`, `git ls-remote origin refs/heads/preview/next-level-nl1 refs/heads/main`
confirmed the exact candidate and unchanged `745e4ab` main. The later J1
release probe, B7 and W2 are outside this pin. Native Windows checks are open.

### J1 verified playback probe and rack binding · `b005fe8` + `3ac092a`

`nl1-journey1-b4ac23688c.log`, base `d24a7d1`: 87 tests passed. Formatting
and `cargo clippy --locked -p rizzdaw-cli -p rizz-engine --all-targets -- -D warnings`
passed. The release probe ran with:

```sh
cargo test --release --locked -p rizzdaw-cli --test forge_j1 -- --include-ignored --nocapture --test-threads=1
```

| BPM | Detected | 200–2000 Hz peak-to-trough | Peak |
|---|---|---|---|
| 140 | 7.00 Hz | 27.55 dB | −27.23 dBFS |
| 150 | 7.50 Hz | 27.55 dB | −27.35 dBFS |

An explicit patch played C1 for eight bars after conversion and reopening.
PCM agreed exactly at 64/256/480/512/4096 and for bars 3–6 replayed from
origin. The 16-unison allocation check passed. Factory preset selection,
agent exposure and hands-on macro checks are still open.

`nl1-panels-d5002ecdd9.log`: 45 DSP, 35 engine and seven CLI tests passed.
The isolated archive lacked the Markdown referenced by U3; UI, desktop and
strict Clippy were blocked. `71a4fa9` packages the guide in the UI crate;
these stages require a rerun.

### Routing recipes · `a8a2e4e`, first run

`nl1-recipes-5427f316f6.log`, base `85a5589`: 99 Rust passes, one failed,
zero ignored. Formatting and strict engine, CLI, UI and desktop Clippy
passed. The new parallel chain committed one undoable edit. Duplicate
IDs, expansion limits and send exhaustion failed without publication.
The CLI journey stopped at the EQ mode assertion: `NoCodec` preserves the
discrete `high_pass` token without exposing a numeric choice. `a349ae2`
uses `inspect` with the production codec and verifies the Return and EQ
IDs first. Rerun both duck measurements before accepting the card.

### Integrated follow-ups · `a349ae2` through `603f075`

The numbers below are separate filtered runs, not additive coverage.

| Log | Result |
| --- | --- |
| `nl1-reopen-b870084f30` | Both routing recipe tests passed. Five renders, two dips ≥3 dB, exact high-pass choice and atomic failures. Formatting and strict CLI test Clippy passed. |
| `nl1-playback-b836569643` | 118 passed, 3 ignored. Clippy found one stereo-chunk lint, corrected by `b2fd724`. |
| `nl1-welcome-2286af40a0` | 83 passed, 8 browser failures on a missing glyph. Registry, delayed hover, F1, controls and four desktop telemetry cases passed. Glyph and lint corrections `459b942` and `53ea61e` need a new host run. |
| `nl1-screen-594599a09e` | Blocked on a private scroll offset. `54b7981` moved to the accessor. |
| `nl1-continuity-228967d886` | 137 passed, 3 ignored. Reversed equal-kind clocked inserts, carried taps, prepared cancellation, scrub intent, rebuilt observers and trusted regeneration passed. Strict Clippy blocked by the deprecated W2 accessor. |
| `nl1-panorama-87896ce447` | 52 UI, 21 desktop and 12 embedded viewport tests passed, 1 ignored. Numbered duck targets, stale edit rejection, rename undo and independent bank scroll passed. Same Clippy issue. |

`b95739e` uses `clamped_offset()`. The first GPU capture at `b39ab88`
showed the bottom of both minimaps clipped even though the navigation
assertions passed. `a3f241a` reserves the footer and tests the lower bounds.
Review the replacement image before accepting W2. J8 still requires Windows.

### Startup and unified browser · `nl1-library-44fa9ab144`

34 passed and 15 failed. Four startup tests passed, including the ten-second
preview, launch flags and demo handling. Arrangement and device-slot drops,
chain undo and dirty style guards passed. The fifteen failures encountered
an unnamed selector. `77edc4d` labels both selectors. `8664e6c` connects the
desktop action handler. Strict Clippy stopped at the W2 accessor on the
original base. Recheck the corrected integration before U1/U2 acceptance.

### W2 · `a3f241a` overview and insert visibility

`nl1-panorama-e7efddbb63`, base `656919f`, T-236 `a3f241a`: formatting,
52 UI tests, 21 desktop tests, 12 mixer window tests (one ignored) and
`cargo clippy --locked -p rizz-ui -p rizzdaw -p rizz-engine --all-targets -- -D warnings`
passed. The [1920×1080 fixture](https://github.com/mojomast/rizzdaw/blob/4a70774/docs/evidence/nl1-visuals/mixer-large-a3f241a.png)
shows the lower edge of both overview bars and all eight send rows,
the duck controls and three inserts on Bass. The test checks both bounds,
then scrolls the main bank while keeping the first Return and Master fixed.
This is a kittest GPU render using simulated meter values. J8 remains native.

### Guarded modulation and first-run checks · after `1d97a8c`

`nl1-profile-f3fb0f3e4c` ran on `603f075` with `7ae832a` and `2810c0e`.
161 passed and four were ignored. A borrowed fixture blocked `forge_host`
and Clippy; `647f40c` corrected the fixture. `nl1-thaw-fe680b7da7` then
passed both `forge_host` tests, three `new_song` tests and 59 engine tests
(one ignored). Its desktop test for stale prepared controls failed, and an
unsupported `RawInput` field stopped UI tests and Clippy. `d093666` uses
the egui modifier event; the combined recheck is pending.

The release-only `modulation_inserts` probe exercised two seconds of 48 kHz
audio per case with live bindings, allocation checks and a nonzero difference
from the same unrouted inserts. Mean callback cost as a share of the block
period on this Linux host:

| Block | Filter | 8 tracks × 8 sources × 8 targets |
|---:|---:|---:|
| 64 | 1.48% | 63.10% |
| 256 | 1.36% | 64.41% |
| 480 | 1.47% | 62.90% |

These are means, not worst-case callback or device measurements.

`nl1-audition-161e583c98` ran on `1ecb9a8` with `5c78e31` and `d61c1f8`.
19 UI, 22 desktop, six startup and five CLI tests passed. A second,
overlapping UI selection passed 15. Formatting and strict Clippy passed.
The unsaved-dialog assertion after importing MIDI and clicking a project
failed. The [Q2 and W2 review](nl1-audition-review.md) clears the specific
test and layout changes, leaving the actual Windows journeys open.

### Native worker export · `nl1-nativeexport-332781d63c`

On `d9bc148`, `cargo test --locked -p rizzdaw-cli --test forge_export -- --nocapture --test-threads=1`
passed. `cargo test --locked -p rizzdaw-cli --bin rizzdaw-cli -- render:: project::`
passed nine tests. Formatting and strict CLI all-target Clippy passed.
The supervisor launched its worker with `RIZZ_FORGE_EXPORT=1`. At 44.1 kHz
its output differed from resampling a 48 kHz print and matched an independent
256-frame synthesis run on every sample. After a legacy tempo edit, the
worker used the same samples as compatibility playback. Default exports
still read the backing; this result covers trusted local projects only.

`nl1-thaw-fe680b7da7` also passed the `d2785a2` frozen-source regression.
The prepared-playback failure occurred on an unchanged-rate device reopen.
`5b58e02` moves cancellation to the exclusive bridge transition and adds
an automatic restart case. It requires a fresh run.

### M7 · wide C1 sweep limitation

`nl1-retime-9bdb90ebbc` measured the first quarter at 3.4125 Hz instead of
2.333 Hz. `nl1-retime-9f1eece137` kept the original saw phase and changed
only its rate pattern. At both tempos only the eighth beat division cleared
the detector's confidence floor. The full J1 holds measured 7 and 7.5 Hz,
27.55 dB swing, and all range comparisons passed. A successful full hold
does not establish one-beat detection. Keep these failures with the later
measurements when choosing rate-pattern presets.

### M7 · `69c0714`, `nl1-retime-7265e82e21`

`cargo test --release --locked -p rizzdaw-cli --test forge_j1 -- --include-ignored --nocapture --test-threads=1`
and `cargo clippy --locked -p rizzdaw-cli --test forge_j1 -- -D warnings`
passed with formatting. The original wide saw still measured 7/7.5 Hz at
27.55 dB swing. A second source, Basic at the square end, uses normalized
cutoff 0.2, resonance 0.35, phase 0.25 and bipolar depth 0.07. Its odd
harmonics are 65 Hz apart. Sweeping approximately 49–129 Hz keeps the fifth
harmonic on the sloping part of the low-pass response. Both patches passed
the J1 partition and range checks. Only the square was used for the following
per-beat measurements; the edit changes only `lfo1.pattern`.

| BPM | J1 hold: Hz / swing / peak | 1/4 Hz | 1/8 Hz | 1/8T Hz | 1/16 Hz |
|---:|---|---:|---:|---:|---:|
| 140 | 7 / 23.58 dB / −27.13 dBFS | 2.36833 | 4.67833 | 7 | 9.33333 |
| 150 | 7.5 / 26.16 dB / −27.13 dBFS | 2.55625 | 5 | 7.5 | 10 |

After regeneration, save and reopen, A3 identified all eight divisions on
beats 5–8 in the 150–2000 Hz stream. Largest rate error 2.25%; minimum
confidence 0.9925. A nonzero seek 137 samples into beat 7 matched the full
stereo slice bit for bit. The 200–2000 Hz J1 limits remain ±2%, ≥12 dB
peak-to-trough and ≤−0.3 dBFS. This test does not exercise preset discovery.

### Snapshot and browser follow-up

`nl1-guarded-dfc84c6c58` ran 24 desktop cases, a separate unsaved-project
rerun, six startup and five CLI cases successfully. The `660ad92` archive
predated `d093666`, blocking UI and Clippy on the obsolete modifier field.

`nl1-snapshot-22b0270386` on `19963bd` with `97411a2` and `f5b8b4a`:
237 passed, five ignored. The EQ range, Shift transition, both prepared
playback cases, desktop save and freeze cases passed. Formatting and strict
Clippy passed. `reviewed_vendor_and_git_objects` failed because the archive
omitted `tools/check-cpal.py`. On the actual checkout `python3 -B tools/check-cpal.py`
passed (74 pristine and nine pinned), as did `python3 -B tools/check-assets.py --base origin/main`.
The workspace gate must run the Rust hygiene test with the full checkout.
See [host review](nl1-snapshot-host-review.md) and [bridge and EQ review](nl1-snapshot-review.md).

### Real first-run and preset shelf · `nl1-shelf-3eceeb364f`

At `4fa5dc6` plus `6409db5` and `e3ac4ff`, the runner built the companion
with `cargo build --locked -p rizzdaw-cli` and exported its absolute path in
`RIZZ_TEST_CLI` before `cargo test --locked -p rizzdaw --bin rizzdaw -- welcome tour start_dialog --test-threads=1`.
Eight passed, including the Signal Hill full mix, actual 480,000-frame
stereo preview, cache invalidation, 114 BPM song creation, and refusal to
overwrite an existing project. The desktop selection passed 26 cases, the
CLI five and the additional rack and dirty-project selection five. Formatting
and strict Clippy passed. The two overlapping UI selections passed 19 and
15 respectively, each failing the same 200-point browser test at x=203.
`d07f902` bounds rows by the original viewport. Recheck that assertion and
the stale-key guard together. [Independent review](nl1-shelf-review.md).

### Rack controls and narrow results · `nl1-travel-b3e5237f0b`

`ebcc276` plus `2a57f7e` and `e315ed4`: the browser regression passed in
both overlapping UI selections (20 and 16 passed). The row now uses the
visible width minus the expanded floating scrollbar before it allocates
the button. The stale Enter guard still binds activation to the original
path. All 27 desktop library and 35 device/help checks passed. The rack
drop check covers duplicates, selection and shelf state across projects.

Compiled rack ranges are derived once per macro from bound M2 routes,
independent of downstream inversion or fan-out. The base remains the
applied value while the pointer follows an uncommitted draft. The new
metadata is computed at bind time and inspected by the UI. Engine checks:
49 passed, one ignored. The desktop rack selection passed ten; the exact
entry/reset harness failed before interaction because its theme lacked
`inter-medium`. `7b0040c` installs the production theme for that fixture.
Formatting and strict Clippy passed in the original batch. The full gate
must exercise the corrected fixture. [Rack behavior](nl1-rack-travel.md).

### Desktop playback · `nl1-nativeplay-04a2c8a03d`

`b303d6c` plus `51f5a69` and `aecb222`: 105 passed, seven ignored. All
commands below passed. The [review](nl1-nativeplay-host-review.md) covers
the verified native handoff and bounds on exact resident playback.

```sh
cargo fmt --check
cargo test --locked -p rizzdaw --lib -- audio:: project:: snapshot freeze thaw bounce forge --test-threads=1
cargo test --locked -p rizz-engine --test forge_print --test forge_wobble --test modulation_inserts --test rt_safety --test transport --test routing_time --no-fail-fast
cargo test --locked -p rizzdaw-cli --test forge_host --no-fail-fast
cargo clippy --locked -p rizz-engine -p rizz-audio-io -p rizzdaw-cli -p rizzdaw -p rizz-ui --all-targets -- -D warnings
```

### Device actions and trusted reader · `nl1-controls-b84765e04f`

`e3ba5ee` plus `258531f` and `a29693a`: 80 passed, two ignored. All commands
below exited successfully. The CLI integration tests covered device motion,
six generator shapes, plan/apply/reopen, legacy lanes and atomic rejection.
The CLI binary filter selected zero tests. Desktop coverage included the
verified project reader and refusal after a project change, unsaved edit
or damaged backing. The final picker and catalog hooks require a separate
run with `ea93fb2` and `1cdc388`.

```sh
cargo fmt --check
cargo test --locked -p rizzdaw-cli --test modulation --test agent --test route_v2 --test forge_host --no-fail-fast
cargo test --locked -p rizzdaw-cli --bin rizzdaw-cli -- agent::
cargo test --locked -p rizzdaw --lib -- project:: snapshot forge prepared_playback --test-threads=1
cargo test --locked -p rizz-engine --test modulation_inserts --test forge_print --test rt_safety --no-fail-fast
cargo clippy --locked -p rizz-engine -p rizz-audio-io -p rizzdaw-cli -p rizzdaw -p rizz-ui --all-targets -- -D warnings
```

## `5b3f25d14c3f2648851f9ad3ea2613e8bca490f4` · published Linux preview

`nl1-gate-5b3f25d14c` completed all 21 stages in 27 min 36 s, with a
5.6 GiB memory peak. The companion CLI was built before the workspace
tests and its absolute path passed in `RIZZ_TEST_CLI`. Workspace: 1,888
passed, zero failed, 32 ignored. The vendor hygiene, real CLI startup,
verified export, rack entry/reset and narrow browser regressions passed.
Separate passes: 85 persistence fault tests, six perf tests, 18 GUI
journeys and six style tests. All 80 renders and 120 comparisons passed,
as did the factory byte check. The 384,000-frame Afterglow stereo PCM24
render at 48 kHz matched at 64, 512 and 4096 frames; SHA-256
`90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`.

The expanded gate includes these two release probes:

```sh
cargo test --release --locked -p rizzdaw-cli --test forge_j1 -- --include-ignored --nocapture --test-threads=1
cargo test --release --locked -p rizz-engine --test modulation_inserts profile_live_modulation_against_identical_unrouted_inserts -- --ignored --nocapture --test-threads=1
```

The wide C1 saw measured 7.00/7.50 Hz at 140/150 BPM, both with 27.55 dB
swing. The additional square passed all eight per-beat rate checks. At
64/256/480 frames and 48 kHz the Filter averaged 1.38/1.30/1.33% of the
block period. The 512-route case averaged 66.68/65.77/64.46%. These means
do not bound physical callback peaks.

`python3 -B /tmp/opencode/nl1-8894eaf/audit_preview.py 5b3f25d14c3f2648851f9ad3ea2613e8bca490f4`
passed the complete pinned audit. After fast-forwarding the preview from
`1d97a8c`, `git ls-remote origin refs/heads/preview/next-level-nl1 refs/heads/main`
confirmed the full SHA above and `745e4ab7b9a8dacdb54354b0b149d28aeaf4f8f8`
respectively. Native checks remain in the [Windows worksheet](../handoff/next-level-nl1-windows.md).

## After `5b3f25d` · trusted loading, rack recording and retained projects

The [rack recording review](nl1-rack-lanes-host-review.md) covers 139 passes
and one ignored test from `nl1-writepass-8e4dc6dd9c` at `91f8f92`, plus the
subsequent last-lane deletion fix. Two other frozen batches had compiler
errors. They are separate from the published Linux gate.

### `nl1-admission-526b87b3d7` · `5b3f25d` + `2218803` + `c959719`

Formatting passed. The UI, engine and isolated CLI export commands below
passed 10, 67 and one test respectively, with one engine profile ignored.
These include the guarded eight-bar wrap to the origin grid and a mid-note
swap. See the [coverage assessment](nl1-admission-review.md).

```sh
cargo fmt --check
cargo test --locked -p rizz-ui --lib -- app_shell::transport app_shell::dialogs --test-threads=1
cargo test --locked -p rizz-engine --test forge_score --test forge_print --test forge_wobble --test modulation_inserts --test rt_safety --no-fail-fast
cargo test --locked -p rizzdaw-cli --test forge_export --no-fail-fast
```

The following commands exited 101. The first used a removed variable in a
test diagnostic (E0425); the others used an unsupported string conversion
for a modal ID (E0277). `46ece8d` includes the diagnostic fix and the
project-wide 64-lane Flow check; `406e2ba` uses `egui::Id::unique`.

```sh
cargo test --locked -p rizzdaw-cli --test modulation --test agent --test route_v2 --test forge_host --no-fail-fast
cargo test --locked -p rizzdaw --lib -- app::trusted app::mix_tests::project_menu app::library project:: snapshot forge prepared_playback --test-threads=1
cargo clippy --locked -p rizz-engine -p rizz-audio-io -p rizzdaw-cli -p rizzdaw -p rizz-ui --all-targets -- -D warnings
```

### `nl1-stylecapture-3519fc5adf` · `147fac3` + `9d52486` + `f70f277`

The commands below passed. The runner exported `RIZZ_TEST_CLI` pointing to
its debug CLI and `RIZZ_J1_CAPTURE` pointing to a new absolute folder inside
its private target. The UI ran 11 tests, including the narrow results case.
Both release tests passed, including rejection of existing capture paths.
The runner checked all eight nonempty `.rizz` files before its temporary
target was removed. To keep a copy, use the Windows worksheet's capture
command with a fresh folder. The sustained wide saw measured 7.00/7.50 Hz
and 27.55 dB; the square measured 7.00/7.50 Hz and 23.58/26.16 dB.

```sh
cargo fmt --check
cargo build --locked -p rizzdaw-cli
cargo test --locked -p rizz-ui --lib -- app_shell::docks::library --test-threads=1
cargo test --release --locked -p rizzdaw-cli --test forge_j1 -- --include-ignored --nocapture --test-threads=1
```

The earlier modal ID in this snapshot also blocked these commands (101):

```sh
cargo test --locked -p rizzdaw --lib -- app::library --test-threads=1
cargo test --locked -p rizzdaw --bin rizzdaw -- welcome::tests --test-threads=1
cargo clippy --locked -p rizzdaw-cli -p rizzdaw -p rizz-ui --all-targets -- -D warnings
```

`7cf8af5` includes both corrections. Its source trees match the combined
host test base `8bc943d` (only the ledger and rack review differ). New runs
are required for the blocked checks. At `3ce308a` the PowerShell parser
accepted all 12 worksheet blocks. No Windows run is claimed.

### `nl1-boundaries-981efc4a07` · `8bc943d` + `c6edca0` + `edaabb0`

The runner built the companion and set `RIZZ_TEST_CLI` to its absolute debug
path. Formatting and strict Clippy passed. CLI 25, engine 60, desktop 38,
welcome 8 and UI 11 passed. One release-only profile was ignored. The
desktop library command exited 101 with two failures; the others exited zero.

```sh
cargo fmt --check
cargo build --locked -p rizzdaw-cli
cargo test --locked -p rizzdaw-cli --test modulation --test agent --test route_v2 --no-fail-fast
cargo test --locked -p rizz-engine --test macro_lanes --test forge_score --test modulation_inserts --test rt_safety --test routing_time --test transport --no-fail-fast
cargo test --locked -p rizzdaw --lib -- session::rack automation app::library app::trusted app::mix_tests::project_menu project::forge prepared_playback --test-threads=1
cargo test --locked -p rizzdaw --bin rizzdaw -- welcome::tests --test-threads=1
cargo test --locked -p rizz-ui --lib -- app_shell::docks::library --test-threads=1
cargo clippy --locked -p rizz-engine -p rizz-audio-io -p rizzdaw-cli -p rizzdaw -p rizz-ui --all-targets -- -D warnings
```

The CLI exercised the limit with 63 existing lanes on later tracks, rejecting
lane 65 and allowing replacement or clear then add. Reopened LFO, follower
and generated curves changed the rendered audio. Monitor expiry at frame
12,064 and dormant/restore behavior passed. Browser checks covered Space,
repeat cancellation, a late successful result after changing projects and
one new-song request on clean Enter. See the [independent source review](nl1-boundaries-review.md).

The two failing cases, `macro_write_modes_discard_revision_undo_and_reopen`
and `modal_cancels_pending_and_late_result_cannot_replace_session`, both
reported `Dropped TexturesDelta with 2 unapplied deltas`. The follow-up
explicitly discards the headless frames' texture updates and retains the
behavior assertions.

### `nl1-rackcurve-44519add3a` · `7cf8af5` + `8442223` + `7304e93`

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py rackcurve` ran
the commands below. CLI 30, engine 38, desktop 11 and the historical
comparison passed. The desktop suite exited 101 for the known modal
texture-delta failure at the old pin; all other commands exited zero.

```sh
cargo fmt --check
cargo build --locked --release -p rizzdaw-cli
cargo test --locked -p rizzdaw-cli --test modulation --test agent --test route_v2 --test forge_host --no-fail-fast
cargo test --locked -p rizz-engine --test macro_lanes --test forge_score --test forge_print --test rt_safety --no-fail-fast
cargo test --locked -p rizzdaw --lib -- app::trusted app::mix_tests::project_menu project::trusted session::rack prepared_playback --test-threads=1
cargo clippy --locked -p rizz-engine -p rizz-audio-io -p rizzdaw-cli -p rizzdaw -p rizz-ui --all-targets -- -D warnings
```

The [rack automation tests](nl1-rackcurve-review.md) exercised macro 1 and
8, explicit and generated data, inverted gain on either side of tick 480,
replacement and final-lane deletion after a real save/reopen. On the
[Forge test](nl1-admission-review.md) the production limiter delayed a
parallel marker from sample 3,000 to 3,128. Both stereo channels matched
the reference delayed by 128 frames at 64/256/480/4096. The integrated
test at `ba9c276` adds block 512 for the workspace gate.

The runner built a second release CLI in a separate target from a Git
archive of `745e4ab7b9a8dacdb54354b0b149d28aeaf4f8f8`, using the same
build command and `CARGO_PROFILE_RELEASE_DEBUG=0`. The set of 20 historical
`.rizz.json` paths and all their example directories matched the old tree.
With `RIZZDAW_V1_CLI` and `RIZZDAW_CANDIDATE_CLI` set to the separate
absolute release paths, the following test passed in 36.88 s:

```sh
cargo test --locked -p rizz-engine --test routing_compat example_projects_render_identically_to_frozen_v1_cli -- --ignored --exact --nocapture
```

All 20 projects produced byte-identical full WAV files for `--range 4
--block 512`. Release binary SHA-256 values:

- v0.9.0: `844eb7f5257d4c65fc4b67e4e1269afadbfa62d87dd356139813a912caaf3e94`
- candidate: `7cc66fe5bf1ccce52c2734958f2fb46e27b915c57816eaf320b0376a58dcf71f`

### `nl1-harness-aea9a144aa` · `329ce73` + `0439715` + `edaabb0`

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py harness` ran:

```sh
cargo fmt --check
cargo test --locked -p rizzdaw --lib -- macro_write_modes_discard_revision_undo_and_reopen modal_cancels_pending_and_late_result_cannot_replace_session snapshot_native_round_trips_and_rejects_stale_print_before_replace --test-threads=1
cargo clippy --locked -p rizzdaw --all-targets -- -D warnings
```

Formatting and Clippy passed. The test command exited 101: both trusted
Forge cases passed; the rack test failed after both texture cleanup fixes.
The tests for modal cancellation and refusal to overwrite a replacement
after delayed verification are byte-identical to the files in `ba9c276`.

The failed assertion assumed reopening the same bytes reused the old edit
generation. `DocumentController::new` instead takes a new process-wide stamp
(observed 17 → 18). `546f3aa` expects distinct stamps, tries to submit the
stale pass and inspects the reopened editor for clean Read state. It also
retains the final clear, undo, redo, save and reopen assertions. The pinned
candidate `14c9aa3` predates this correction.

### Held candidate `14c9aa33a4e1e555d0fa93b468eec0af402b1dc5`

`python3 -B /tmp/opencode/nl1-8894eaf/submit_gate.py 14c9aa33a4e1e555d0fa93b468eec0af402b1dc5 --start`
ran all 21 stages in `nl1-gate-14c9aa33a4`. The service exited 1 after
33 min 12 s including shared slot wait. Twenty stages passed. The sole
failed stage, `cargo test --locked --workspace --no-fail-fast`, exited 101:
1,911 passed, one failed, 32 ignored. The rack regression at `lanes.rs:460`
expected 707 after the new controller issued 708. This is the same assumption
as in the focused run. The correction in `546f3aa` requires a new gate.

Both trusted-open cases and the 512-frame limiter check passed. Formatting,
performance and journey checks, strict Clippy, CLI and release builds,
85 fault tests, deny, clean-room, cpal, assets, six performance tests,
18 GUI journeys, both release Forge tests and the motion profile passed.
Showcase, factory and style checks passed. Audio parity passed 80 renders
and 120 comparisons. Afterglow produced 384,000 stereo PCM24 frames at
48 kHz, identical at 64/512/4096, SHA-256
`90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`.
The live preview remains `5b3f25d`.

### M3 · `nl1-reentry-3278f0e8e8` · `14c9aa3` + `546f3aa`

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py reentry` exited
zero with `FAILED_COMMANDS []`. All three commands passed:

```sh
cargo fmt --check
cargo test --locked -p rizzdaw --lib -- session::rack::lanes::tests::macro_write_modes_discard_revision_undo_and_reopen --exact --test-threads=1
cargo clippy --locked -p rizzdaw --all-targets -- -D warnings
```

One test passed, none failed or ignored, 397 filtered. Reopening the same
bytes issued a distinct edit generation and session epoch. The pending
write was rejected, the new editor was in Read mode with no pending pass,
and clearing the last lane survived undo, redo, save and another reopen.

## Published `b75e376` · 2026-12-15 · 50/64 NL1

`nl1-gate-b75e376ed6` ran on `b75e376ed65804752c323f2fcde22b476d9104f5`.
All 21 stages exited zero (25 min 9.5 s of stages; 42 min 14 s including
the shared build queue). The release audit checked every stage's revision,
named regressions, the three protected routing blobs, audio parity and live
ancestry. The preview advanced from `5b3f25d` to the exact tested SHA,
confirmed with `git ls-remote`. Live main was `745e4ab`.

| Check | Result |
|---|---|
| Formatting, perf and journey builds, strict Clippy, CLI build | Passed |
| Locked workspace | 1,912 passed, 0 failed, 32 ignored; includes M3 same-file reopen, stale-pass rejection and final lane removal |
| Persistence fault injection | 85 passed |
| Deny, clean-room, cpal and assets | Passed |
| Standalone performance and GUI journeys | 6 and 18 passed respectively |
| Release build, Forge C1 and motion profile | Build passed; 2 and 1 tests passed respectively |
| Afterglow | 384,000 stereo PCM24 frames at 48 kHz. Identical at 64/512/4096; SHA-256 `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af` |
| Showcase, parity, factory and styles | Showcase passed, 80 renders and 120 comparisons passed, factory byte comparison passed, 6 style tests passed |

At 48 kHz and 64/256/480 frames the M2 Filter used 1.35/1.29/1.26% of
the period. The 8×8×8 stress graph used 71.31/68.15/67.26%. These are
Linux motion measurements. The separate V13 four-note Forge baseline and
the native Windows qualification remain open.

## Published `cd34ad1` · 2026-12-15 · 52/64 NL1

`nl1-gate-cd34ad179f` ran at `cd34ad179fb941fb81cc467509294eb9ccedc113`.
All 23 stages exited zero in 25 min 36.9 s of stage time (37 min 13.693 s
including the queue). `audit_preview.py` checked all recorded revisions,
the V9 and M5 regressions, protected routing files, render parity, the
two MCP transcripts and live ancestry. `git ls-remote origin` confirmed
the exact tested commit on `preview/next-level-nl1` and `745e4ab` on main.

| Check | Result |
|---|---|
| Formatting, perf and journey build checks, strict Clippy, CLI build | Passed |
| Locked workspace | 1,932 passed, 0 failed, 32 ignored |
| Persistence fault injection | 85 passed |
| Deny, clean-room, cpal and assets | Passed |
| Standalone perf and GUI journeys | 6 and 18 passed |
| Release CLI and MCP | Both stdio probes passed, including read-only plan, revision guards, Forge rack motion, no-clobber apply and reopen |
| Release Forge | 2 passed. C1 triplets measured 7.00/7.50 Hz at 140/150 BPM. Wide saw swing 27.55 dB at both tempi, square 23.58/26.16 dB. All eight M7 beats detected within 3%. |
| Motion profile | 1 passed. At 48 kHz, blocks 64/256/480, Filter used 1.35/1.29/1.30% of the period, 512 routes used 70.42/66.33/64.39%. |
| Afterglow | 384,000 stereo PCM24 frames at 48 kHz. Identical at 64/512/4096, SHA-256 `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af` |
| Showcase, parity, factory and styles | Showcase passed, 80 renders and 120 comparisons passed, factory bytes matched, 6 style tests passed |

This publication adds [V9 and M5](T-276-review-linux.md). Desktop Forge
editing, V13 optimizations and A7 sound design have separate task builds.
Native tests use the [Windows worksheet](../handoff/next-level-nl1-windows.md).

## Published `800e9fbf` · 2026-12-15 · 58/64 NL1

`nl1-gate-800e9fbf20` ran on `800e9fbf20a73d8aadee2c6e47810e0ecf88c982`
after `068d781190f8289186d45c14f54674f9955ba09b`. All 33 stages passed:
2,039 workspace tests passed, zero failed, 36 ignored. Separate invocations
passed 85 persistence fault tests, 6 perf tests, 18 GUI journeys, 5 release
Forge tests, 1 motion profile, 12 saved-copy tests, 11 Welcome checks and
6 style guards. Counts overlap. Both MCP probes, 24 workshop tests, the site
tour and packed sessions, 384 preset bars, showcase, factory and render
parity (80 renders, 120 comparisons) passed. J2 passed both drops. J3/J7
ran scripted controls only (`model_gate: null`).

### Release performance and Linux null soak

The separate `nl1-milestone-800e9fbf20` job captured the [60-minute
report](soak/linux-null-800e9fbf.json). **The timing gate failed.** The
report command itself exited 0. The batch exited 1 because its Take example
put `--out` last (exit 64). The [documented command](../next-level/ledger.md#follow-up-checks--2026-12-15)
succeeded with the same release CLI. Neither the successful retry nor the
average callback load establishes real-time stability.

Reproduce in a fresh directory on the pinned checkout (the original runner
used absolute paths and retained copies of the three binaries):

```sh
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$PWD/target" CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_BUILD_JOBS=2
cargo build --release --locked -p rizzdaw -p rizzdaw-cli
cargo build --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf
target/release/rizz-perf generate perf01
target/release/rizz-perf render perf01 "$CARGO_TARGET_DIR/release/rizzdaw-cli"
target/release/rizzdaw --soak perf01/perf.rizz --minutes 60 --rate 48000 --buffer 256 --null-audio --report-to null60.json
```

R-PERF-01: 9.280×, 9.303× and 8.947× (median 9.280×, target ≥8×).
All three renders had BLAKE3 `4baa4602e3357264c1a3e102813f6dbe608ee04a4877cc0739376fd37a8297b8`.
The soak used this 32-track project, not the V13 Forge fixture.

| Measurement | Observed |
|---|---|
| Wall / rendered duration | 3,600.002726 / 3,364.581333 s (235.421392 s short) |
| Format | 630,859 calls × 256 frames = 161,499,904 frames, stereo 48 kHz; no skipped callbacks or histogram overflow |
| Bridge service | Mean 0.924561 ms (17.3355% of the period); p50 0.628, p95 2.135, p99 5.001, p99.9 17.240, max 121.856701 ms |
| Strictly over 256/48,000 s | 5,515 calls (0.8742%); 1,711 reached 10 ms |
| Counters | Backend 21,625; engine 5,490; missed plans 0; master clips 0 |
| RSS bytes (first / min / max / last) | 42,831,872 / 37,769,216 / 43,638,784 / 38,055,936; least-squares slope −2.8492 MiB/h |
| Open FDs | 3 at every sample; 361 samples, gaps 9,982–10,023 ms |

The 22,643 nonempty counter rows sum to 27,115 increments (backend +
engine). They can overlap. Bridge misses are measured separately. In
successive ten-minute wall intervals the combined deltas were 13,372,
4,173, 802, 1,655, 4,666 and 2,447.

Independent review reconciled the histogram with the totals. Percentiles
use nearest rank on whole microseconds rounded down. For each bin, bound
the excess service over one period using its lower edge and the next edge
minus 1 ns. Bound the 11 calls in the capped 100 ms bin by the recorded
maximum, which occurred at least once. Summed excess was 31.033–31.258 s.
This alone cannot account for the wall/audio gap. The [null driver](../../crates/rizz-audio-io/src/null.rs)
resets the next deadline to the actual start when more than a period late.
One such reset can discard several periods. There is no per-reset lateness
or thread CPU trace here to attribute the difference to a specific cause.

`python3 -B tools/check-soak.py docs/evidence/soak/linux-null-800e9fbf.json`
exited 1: physical device required, backend and engine xruns, bridge misses
and nonzero aggregate. Q5 collection worked. R-PERF-04 requires zero xruns
and physical verification. The committed JSON shortens the absolute project
path to `perf01/perf.rizz` and folds numeric pairs onto single lines. All
other fields compare equal to the retained original, SHA-256
`c985a421defe0143ef7493b2627331c532900046ee5143422feed88edb4b74f4`.

## Published `a505d58a` · 2026-12-16 · 58/64 NL1

The [published revision](https://github.com/mojomast/rizzdaw/tree/a505d58a5874388354e960f6a8b01bfc0d49461a)
has tree `72dcf020611cc72486aeb9ccb2b67e6bdf3a0b56`. The preview advanced
from the PR #4 merge `09e71a720fa12858677ab83a4be4e24de1e01beb` by
fast-forward. Previous verified checkpoint: `800e9fbf`. The
[native handoff](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7755731599)
includes exact commands, fixture setup, snapshot scope and all 18 Forge rows.

`nl1-gate-a505d58a58` stopped during Windows metadata compilation at the
4 GiB disk reserve. The continuation validated all 34 finished stage logs,
the partial result, parity report and runner by SHA-256. It rebuilt the
release helper and ran the remaining eight stages on the same checkout.
The final audit matched the pinned source, all three protected blobs, both
live parent histories and all 42 ordered successful results. Results SHA-256:
`9231255ea83d5c7bf8d4395d4ca463987d6926c651ba4d6e167da1e540dd0b47`.

- Workspace: 2,080 passes, 36 ignored. Separate runs: 85 persistence fault,
  14 performance (two ignored), 18 GUI journeys, five release Forge, one
  modulation profile, 12 saved-copy, 11 Welcome and six style guard tests.
- Both MCP probes, 24 workshop tests, 384 preset renders, Afterglow,
  showcase, 80 renders / 120 parity comparisons, factory, styles, packed
  sessions and site checks passed. The 33 offline agent tests and scripted
  J3 and J7 controls passed. Both `model_gate` values were null.
- J2: both drops passed all nine checks. The owner confirmed the genre of
  both drops of seed 7. Two stereo PCM24 masters matched SHA-256
  `2912c7679eb3d5efaad7c4b30a65bd4d2930f0299a90b432d4a37568b2749f4e`.
- `bash scripts/check-windows-targets.sh` passed all four cross-target
  checks. Windows owns MSVC execution, audio hardware and mixed-DPI checks.
- Release automation and stereo oracles, scalar Low, both AA warp modes
  and Prism Relay passed. The 24 stationary FFT cases showed 16.82–55.67 dB
  alias reduction, at most 0.20 dB change in the measured harmonic level.

The [live Forge measurements](T-277-review-linux.md#combined-aa-checkpoint--a505d58a)
missed V13 targets. The failed null-soak evidence above is for `800e9fbf`.

## Shared frontend integration · `51553838`

`nl2-runeaa-51553838f8` ran a Git export of
`51553838f8e5c87e166ea896d464bf65d9ea061f`, tree
`925daddd907a63eaa771f37c5d7c8137bd38bb81`. All 15 focused stages passed
(187 test executions, one ignored). Results SHA-256:
`05c68007d1e376145d8de11781ea413f29407835bdbba4b455692fd81f1206c9`.
Earlier [failures and companion runs](../next-level/ledger.md#shared-frontend-verification--private-integration)
remain separate. Reproduction from the export:

```sh
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$PWD/target"
cargo fmt --all -- --check
for flags in '--features rizz-dsp/nl2-effects' ''; do
  cargo clippy --locked -p rizz-vm -p rizz-audio-io -p rizz-engine -p rizz-dsp -p rizzdaw-cli -p rizz-ui -p rizzdaw $flags --all-targets -- -D warnings
  cargo test --locked -p rizz-ui $flags --lib -- vm:: views::mixer app_shell::docks::library:: app_shell::control_help:: --test-threads=1
done
flags='--features rizz-dsp/nl2-effects'
cargo test --locked -p rizzdaw-cli $flags --test agent --no-fail-fast
cargo test --locked -p rizz-dsp $flags --lib -- rune_ external_key_selectors_are_routable all_descriptor_tables_are_valid freq_shift:: transient:: formant::
cargo test --locked -p rizz-engine $flags --test modulation_inserts --test routing_keys --test key_meter --test rt_safety --no-fail-fast -- --test-threads=1
cargo test --locked -p rizz-audio-io --lib -- timing:: null:: --test-threads=1
cargo test --locked -p rizzdaw $flags --lib -- audio::soak:: --test-threads=1
cargo build --locked -p rizzdaw $flags --bin rizzdaw
cargo test --locked -p rizzdaw-cli --test agent -- rune_effects
cargo test --locked -p rizzdaw-cli --test forge -- aa_warps_survive_publication_and_bind_to_the_right_oscillators
cargo test --locked -p rizz-vm --features engine,rizz-dsp/nl2-effects --no-fail-fast
"$CARGO_TARGET_DIR/debug/rizzdaw" --soak examples/afterglow/Afterglow-Mix.rizz.json --null-audio --minutes 0.05 --rate 48000 --buffer 256 --report-to null-timer.json
```

The UI ran 33 tests in each configuration. Enabled CLI 28, DSP 15,
engine 45 (release-only live modulation profile ignored), timer 5, soak
units 2, reserved registry 1, Prism 1, VM 24. Formant's 16 windows differ
from the static reference; this does not independently establish phase.

**Instrumentation smoke only.** Afterglow delivered 563 callbacks × 256
frames, zero skipped, in 3.003258479 s. Both reset buckets recorded zero
events / zero discarded time. Peak service 5.633772 ms, one bridge miss,
one engine xrun, zero backend xruns, missed plans or clips. Counts may
overlap. This sample did not exercise a real clock reset or meet the
physical soak requirement. Report SHA-256:
`b3db9e87d73af6d36f60667c9b672c00feb23c60cf827ed97b7a07685e46b7ab`.

## Published `7607e14c` · 2026-12-16 · 58/64 NL1

`7607e14c528c69b017ae8433ca3b172952c82e58` (tree
`d258fffd8b3b7fe68e4e863880db166d6e091357`) advanced the preview from
`a505d58a5874388354e960f6a8b01bfc0d49461a`. The [Windows handoff and all
18 timing rows](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7758547168)
cover the shared model migration and native follow-up. The feature matrix
above was run at `51553838`. The integrated gate used desktop defaults.

Linux batch `nl1-gate-7607e14c52` completed 42/42 stages in 1:02:33.
Ordered result SHA-256 `f14f8198b82c11575907b9f27fe497c8333f7ffe2d6373fc29d7d469206dca8c`;
47-file audit manifest SHA-256 `2f7ba51446102a336a304111c1a69dfc00c0ac3ca74dd568eb88fcd27eefcb75`.
All pins, protected routing blobs and live ancestry verified. Key checks:

```sh
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo build --locked -p rizzdaw-cli -p rizz-test-plugin
RIZZ_TEST_CLI="$CARGO_TARGET_DIR/debug/rizzdaw-cli" cargo test --locked --workspace --no-fail-fast
cargo test --locked -p rizz-persist --features fault-injection
cargo test --locked --manifest-path tests/journeys/Cargo.toml --features gui
cargo clippy --locked --manifest-path tests/journeys/Cargo.toml --features gui --all-targets -- -D warnings
bash scripts/check-windows-targets.sh
```

- Workspace 2,118 passed / 36 ignored. Persistence 86 passed including
  the JSON marker regression. Perf 14 passed / two ignored. All 18 GUI
  journeys passed, including strict J3 and J5 document recall. The Windows
  path-spelling regression requires native execution. Cross compilation
  covered the MSVC subset, GNU workspace, perf and GUI journeys.
- Both MCP probes, 24 workshop tests, 12 saved-copy tests, 11 Welcome tests,
  six style guards, Afterglow, showcase, factory, styles, guides, packed
  sessions, 80 parity renders and 120 comparisons passed. Five release Forge
  tests included 384 preset renders. Motion profiling passed. The release
  spectral suite reported 16.82–55.67 dB alias reduction with ≤0.20 dB
  harmonic change across 24 comparisons. Prism Relay reopened successfully.
- J1 measured 7.00 and 7.50 Hz at 140 and 150 BPM, minimum 23.58 dB swing.
  Nine J2 judge tests passed. Both drops met all nine checks, source intact.
  Both PCM24 masters matched `2912c7679eb3d5efaad7c4b30a65bd4d2930f0299a90b432d4a37568b2749f4e`.
  All 35 offline evaluator tests passed. Scripted J3 and J7 passed technical
  and musical checks with `model_gate: null` for both.
- [V13](T-277-review-linux.md#shared-frontend-checkpoint--7607e14c) remains
  open. The one-hour null run, hardware measurements and live evaluations
  have separate receipts and are outside the 42 stages.

### Audio comparison · `7607e14c` → `5cb2f0dc` · 2026-12-16

Both jobs used the same release CLI binary (SHA-256
`61b93f667c55f30c15da265c128e9374f7c9a2c1f89674d5efebc6ef40166af7`).
Compared all WAVs within each journey by SHA-256, retaining duplicate
counts. Compared the 82 stable names by relative path as well. Generated
project and track IDs vary. The two sets of **97 WAVs matched**:

| Journey | WAVs per build | Unique hashes | Stable names |
|---|---:|---:|---:|
| J2 Pressure Lock | 38 | 19 | 32 |
| J3 offline operator | 11 | 8 | 2 |
| J7 offline operator | 48 | 37 | 48 |

- Compared both 48 kHz stereo PCM24 masters with `2912c767…` and the
  excerpts with their exact slices of the 5,266,286-frame master. At
  140 BPM the rounded half-open frame ranges were `[1974857,3291429)`
  and `[4608000,5266286)`. Both drop reports matched in full. Each
  measured 139.54 BPM. Snare bars were 16/16 and 8/8, rate bars 14/16
  and 7/8. Matched 36/36 and 18/18 distinct kicks with ≥3 dB dips;
  neither drop clipped.
- J3 (7/40 calls) and J7 (4/15 calls) matched the previous scripted
  grades apart from `wall_seconds`. Checked the recorded project hashes
  for all 31 J7 variants and the five steady-key calibration controls
  in each build. Both model gates are null.

Local check: `python3 -B /tmp/opencode/nl1-8894eaf/audit_edits_audio.py --record`.
The first two attempts stopped at an incorrect assumption about the five
calibration controls. They are in `j7/steady/receipts.json`; the top-level
`j7/bootstrap.json` contains the 31 variants and a calibration summary.
The corrected read-only comparison passed on the original captures.
Inventory `audio-7607e14c-5cb2f0dc.json` SHA-256
`c495cd507a2f322b9adbe22ffaf0fc374d46f12ca977e8066ba2d56a20f11eb7`.

### Published preview · `5cb2f0dc` · 2026-12-16

The [handoff and full table](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7773042100)
cover `5cb2f0dc7fa280cbd8cff3dc77cfc32a75288f28`. All 43 stages passed.
The same workspace, fault, perf, journey, lint, content and target checks
as `7607e14c` ran with an additional release desktop test. Workspace
2,118 passed / 37 ignored, fault injection 86 passed, perf 14 passed /
two ignored, GUI journeys 18 passed. The 4 GiB storage reserve stopped
the first job at `site`. Verified and retained all 25 completed logs and
the parity report, rebuilt the release companion from the exact pin in
a fresh target, then ran the remaining 18 stages. All 54 files in the
final audit manifest matched.

```sh
export RIZZ_TEST_CLI="$CARGO_TARGET_DIR/release/rizzdaw-cli"
cargo test --release --locked -p rizzdaw --lib -- studio::tests::pressure_lock::pressure_lock_native_edits_survive_save_as --exact --ignored --test-threads=1
python3 -B -m unittest discover -s tools/agent-eval -v
```

The named release regression passed, 1/1 in 16.59 s. Offline evaluator
38/38. J1 measured 7.00/7.50 Hz at 140/150 BPM with ≥23.58 dB swing.
The 24 spectral comparisons measured 16.82–55.67 dB alias reduction
with ≤0.20 dB harmonic change. All four Windows metadata checks passed
on Linux. Native execution, the hour soak and live evaluation have
separate requirements. [V13](T-277-review-linux.md#pressure-lock-preview--5cb2f0dc)
remains open.
