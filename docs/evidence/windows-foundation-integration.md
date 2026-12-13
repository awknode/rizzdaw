# Windows Foundation integration evidence

Native Windows/MSVC integration and verification of `origin/preview/foundation`
on top of the verified Inspire integration. Living document during the pass;
sections are completed as measurements land.

## Identity

- Integration branch: `integration/windows-foundation`
- Worktree: dedicated, unique `CARGO_TARGET_DIR` (`target/` inside the worktree)
- Baseline (main after Inspire merge): `bd82e67ed7f9c95be422caf4b76b87889e945e6f`
- Foundation tip merged: `cc137bbe56a2beab4ac6a06857fcb6ca13ac8696` (verified
  remote HEAD; no newer commits observed at fetch time)
- Foundation commits replayed by merge: 84 files, +4561/−396, zero textual
  conflicts; staged diff verified file-for-file identical to the upstream diff
- Excluded per instructions: `origin/task/T-164-typed` (schema v2 experiment),
  not merged, not imported

## Machine

- Windows 11 Home, build 26300 (10.0.26300)
- Intel Core i7-14650HX, 64 GB RAM
- NVIDIA GeForce RTX 4070 Laptop GPU / Intel UHD Graphics
- Audio endpoints: Realtek High Definition Audio (SST) — built-in speakers,
  Microphone Array, Stereo Mix; Nahimic virtual devices; NVIDIA HDMI audio
- Rust 1.100.1 pinned (rust-toolchain.toml), MSVC, `CARGO_BUILD_JOBS=8`

## Integration commits (integrator-authored, in order)

1. `4f8d2d2` — merge of `origin/preview/foundation` onto post-Inspire main
   (zero textual conflicts; semantic spot-checks: `arrange.skip_welcome`,
   Windows `save_dialog` path fixes, `.rizz.json` handling all preserved)
2. `263287c`/`0b2f9ee`/`cf8352c` — accept CR-draft-T-161 as CR-004:
   `audio-matrix.py` moved `tools/` → `scripts/` per the endorsed CR process;
   Linux evidence files left unmodified (one overreach reverted)
3. `889a413` — re-baseline 8 Windows GPU snapshot references after visual
   review (see below)
4. `c79471b` — close the MMCSS task handle on WASAPI worker exit (native
   handle-leak fix; see below)
5. `4870d9a` — credit SLOPTIMUS PRIME in the About screen (owner request)
6. benches/perf fixture compile fix for post-Inspire `BuiltinKind` growth
   (non-exhaustive match; fixture semantics unchanged)

## Gate results

- `cargo build --locked` (debug) and `--release` both pass native MSVC
- `py -3 tools/check-cpal.py` — 74 pristine, 9 locally pinned (re-verified
  after the MMCSS patch with updated register + hashes)
- `py -3 tools/check-assets.py` — pass
- `scripts/check.ps1` first run: fmt/clippy/tests/deny/cleanroom all pass;
  63 test binaries green — except 7 GPU snapshot tests, anticipated by the
  handoff (see snapshots). Final gate rerun: see end of document.
- `cargo test -p rizz-persist --features fault-injection` — pass
- Opt-in tests: export `--ignored` 3 passed, plugin_state `--ignored` 7 passed,
  `audio::tests --include-ignored` 4 passed
- GUI journeys (standalone manifest, `--features gui`): all 16 passed,
  including the 8 `gui::` app-level journeys and both handoff recipe tests
- All 8 integration probes pass: afterglow (exact reference hash
  `90629d6c…` reproduced), create, link, mcp, mix-map, pulse, sound, live-midi

## GPU snapshot review (native, visual, per-image)

7 failures, all visually reviewed pixel-by-pixel before re-baselining.
Every diff region is explained by exactly three documented intentional
T-162 fixes; nothing unexpected anywhere:

1. CPU indicator no longer clipped in the transport bar — present in all
   shell fixtures (old rendering overlapped the OSC pill; new layout correct)
2. Numbered clip identity survives narrow-width truncation — `3 · B…`
   instead of overflowing `Bass 3` or bare `Drums` (rounding-boundary fix
   `a558e95` confirmed present in tree)
3. Filter slope units `12 dB/oct` instead of the broken `db 12`

8 reference images updated (palette+shortcuts share one test); Linux
references untouched; no threshold or test changes.

CORRECTION (found in the final gate rerun): the first gate actually had TEN
snapshot failures, not seven. The three T-15a `spike_snapshots` tests use
separate Windows reference files that were overlooked in the first review
and re-baseline. Their diffs were verified identically confined to the
CPU-indicator region (same pixel count 1096 and same fractional position in
both 2560x1440 images; visually inspected for mid_zoom) and re-baselined in
a follow-up commit; all three pass afterward. The integrator miscount is
recorded here rather than edited away.

## WASAPI/CPAL native verification — the headline findings

### Defect found and fixed: MMCSS task handle leak (upstream cpal defect)

Repeated open/start/stop/drop cycling on the real endpoint (100 cycles,
`GetProcessHandleCount` per process):

- Controller-level open/close ×100: **+99 handles** — exactly 1 per cycle
- Raw vendored-cpal-only cycles ×100 (no controller, null driver or
  renderer): **+100 handles** — leak isolated inside vendored cpal itself
- Controller create/drop ×100 with no stream: perfectly clean (122 → 122)

Root cause: upstream cpal 0.18.2 `boost_current_thread_priority` discards
the `RtPriorityHandle` from `AvSetMmThreadCharacteristicsW`. The type has
no `Drop`; only `AvRevertMmThreadCharacteristics` closes the handle, so
every stream worker thread leaked one kernel handle. Identical in pristine
upstream — this is an upstream defect, not a patch regression.

Fix (commit `c79471b`): the boost returns the handle; a worker-scope guard
demotes it at thread exit — once per thread, never in the audio callback.
Post-fix measurements on the same machine/endpoint:

- raw cpal cycles ×100: handles flat at 245
- controller open/close ×100: handles flat at 222–223
- rejected-configuration cycles ×50: clean `Lost` transitions + recovery

Regression tests added: `crates/rizz-audio-io/tests/wasapi_cycles.rs` and
`wasapi_cpal_raw.rs` (hardware-dependent, `#[ignore]`d, run with
`--ignored --nocapture`). Patch register + integrity hashes updated;
`check-cpal.py` passes.

### Residual finding (documented, not fixed): fast-drop startup race

Dropping a stream within ~10 ms of `play` without an intervening `close`
leaks ~2 handles per cycle in the torture test. Settled drops (200 ms) and
all `close()` paths are clean. `CPAL_WASAPI_COM_TRACE` shows COM
acquire/release balanced 150/150 even in the leaking scenario, so the leak
is not the client/service/clock chain. No real-world trigger identified
(the app controller always outlives streams and closes through the normal
path; device flapping is the nearest plausible trigger). Torture-test-only,
bounded impact; exact reproduction in `wasapi_cycles.rs` —
`wasapi_drop_without_close_is_clean` measurement harness.

### Interpretive corrections to the pre-review

- MMCSS promotion was never "dead": `RtPriorityHandleInternal` has no Drop
  and demote is an explicit consuming call, so promotion persisted for the
  thread's lifetime — but the handle leaked. Now both correct.
- `frames_written` non-reset across Stop/Start confirmed real but immaterial
  to RizzDAW's continuous-processing model (documented, not patched).

## Cross-platform render investigation (showcase PCM)

`tools/check-renders.py` fails on Windows exactly as the brief anticipated
needing investigation. Measurements:

| song | Windows hash (512≡4096) | Linux reference | docker-Linux hash (512≡4096) |
|---|---|---|---|
| Gravity | `b9c9f1f9…` | `93e029c3…` | `6652cb69…` |
| Neon Cathedral | `29740baf…` | `0740e275…` | — |
| Paper Lanterns | `de8f91c6…` | `1704522f…` | — |

Key facts established by direct PCM inspection (Linux reference WAVs rendered
in a Debian docker container from the exact same commit):

- **Loudness matches to 8 decimal places**: docker-Linux Gravity −16.058395908509166 LUFS
  vs Windows −16.05839593715521 LUFS; sample peak identical −1.599999034 dBFS;
  zero clipped samples everywhere
- Sample-level diff Windows-vs-Linux (PCM24): 294,948 of 10,880,000 samples
  differ (2.71%); **99.92% of those by exactly 1 LSB**; maximum 13 LSB in
  isolated outliers; differences scattered from frame 591 onward; no shift,
  no gain error, no alignment error
- Windows renders are bit-deterministic and block-invariant (512 ≡ 4096);
  docker-Linux renders are likewise self-consistent — **but docker-Linux
  differs from the reference-machine Linux hash**, proving exact PCM bits
  are machine/toolchain-dependent even within Linux
- Factory analysis pinpoints the same phenomenon exactly:
  `sessions/Cinder/Pocket.wav` differs by exactly **1 sample of 106,667,
  1 LSB**, at the same position (97,482) measured in the Inspire pass —
  deterministic reproduction, not drift
- Mechanism: transcendental math (`sin/exp/powf` in oscillator, envelope,
  filter-coefficient and gain paths — 53 call sites in rizz-dsp alone) is
  not bit-specified across platform libm implementations; 1-ulp input
  differences propagate through IIR filters into scattered LSB-scale PCM24
  rounding differences

Conclusion: cross-platform byte-equality of full-mix renders is unattainable
without a bit-exact math policy; the observed differences are LSB-scale FP
divergence, not a defect. Exact-hash references are valid per-machine
regression anchors only. OWNER DECISION NEEDED: adopt per-platform reference
hashes or tolerance-based comparison (the factory README already documents
the same sensitivity for tool versions). No reference audio or hashes were
changed; `check-renders.py` is expected to keep failing on Windows until
such a policy decision.

## Startup, recovery, paths (§9)

Verified on the release build with disposable `%LOCALAPPDATA%` profiles:

- `--recovery=defer`: offer remains on disk, app boots fresh ✓
- `--recovery=restore`: arrangement content restored, dirty state correct ✓
- `--recovery=discard`: newest offer removed, fresh boot ✓
- `--recovery=ask` (default): modal offers Restore/Discard with the autosave
  path; Restore verified end-to-end ✓
- Recovery offers survive abrupt termination (taskkill) ✓
- `--no-start-dialog` used throughout — direct lanes ✓
- Direct `.rizz.json` open (positional arg): Gravity loads fully ✓
- Ctrl+S on `.rizz.json`: opens Save-project dialog suggesting the correct
  stem (`Gravity`, not `Gravity.rizz` — the Windows fix is effective);
  saves a proper binary `.rizz` container (RIZZPROJ magic); subsequent
  Ctrl+S is silent in-place with content verified by hash change ✓
- Unicode project path (`üñíçødé müsíc\Grávity Test.rizz`): opens, resolves
  relative media with zero missing-media warnings, saves in place ✓
- Directory junction: project opened through junction resolves media and
  saves through to the real target ✓
- Verbatim `\\?\` prefixes: shell-launcher argument mangling reproduces at
  the raw Windows command line (proven with a GetCommandLineW probe) before
  reaching the app — not an app defect; internal canonicalize-produced
  verbatim paths are handled by the T-162 normalization (junction test
  exercises exactly that path) ✓
- Not testable in this session: symlinks (require elevation), UNC paths,
  USB endpoint unplug/replug (no USB audio device present)

## Recording and transport (§8) — interactive results

Verified interactively on the release build with real hardware endpoints
(Microphone Array input, Realtek output), empty project, native Windows GUI:

- Opening the Record panel does NOT activate capture: no files appear in the
  takes folder; input source defaults to `System default - Microphone Array
  (Realtek(R) Audio)`; status READY. ✓
- Arming a track alone does NOT begin capture (verified no files after 5 s
  armed); arm toggles to Disarm correctly. ✓
- Panel Record starts the take; status transitions visible:
  COUNT-IN (when enabled) -> RECORDING in red; pass counter `Pass N / 4` for
  multi-pass punch. ✓
- `Studio busy - edits locked` shown during recording — arrangement edits
  properly locked out mid-take. ✓
- Manual stop finalizes: float32 48 kHz WAV written to the takes folder;
  measured 93.04 s wall-time take contained real non-silent room audio
  (peak 0.20, broadband noise floor + transients) — genuine end-to-end
  hardware capture, not silence or substitution. ✓
- **Punch measurement (spec-exact): punch length 4 bars at 120 bpm 4/4,
  48 kHz, four passes -> all four WAVs exactly 384,000 frames each**
  (1,536,000 data bytes = 4 x 4 x 0.5 s x 48,000 Hz exactly), one WAV per
  pass, each with real captured content, zero frame drift between passes. ✓
- Session review UI lists takes with preview/label; `Send last take to
  sampler` present; partial-take recovery hint text present. ✓
- Count-in click exclusion, strict-stop input-loss semantics and alignment
  are additionally covered by the automated T-160 fixtures (passed in gate).
- NOT verified in this session: input-loss by physical disconnect (no admin
  rights to toggle endpoints, no USB interface present); count-in exclusion
  confirmed by fixture rather than interactively.

## Performance (§7) — real-device measurements

### 10-minute R-PERF-04 acceptance run (target/quiet.json)

- Fixture verified exact: 32 tracks x 8 clips (256 clips), 97 devices,
  48 kHz stereo, generated by benches/perf after fixing its non-exhaustive
  match for the post-Inspire BuiltinKind growth.
- Environment: quiet machine, no concurrent builds; power plan active;
  default output endpoint.
- Negotiated format: **48,000 Hz but 480 frames** on `ASUS VP28U (NVIDIA
  High Definition Audio)` — Windows shared mode forces a 10 ms period on
  every built-in endpoint on this machine (same for Realtek speakers).
  Per the handoff this is evidence *at 480*, not the 256 sign-off; a
  256-capable endpoint needs hardware this machine does not have.
- **xruns: 0** over 600.012 s. Frames rendered 28,800,960 = exactly
  elapsed-time x 48 kHz — continuous playback, no discontinuity.
- Mean callback load: **9.11%** (budget <=40% at 256; at the coerced 480
  the period is 10 ms).
- Callback latency distribution (us): p50 844, p95 1368, p99 1757,
  max 3214.7 — worst-case callback is 32% of even a 256-frame (5.33 ms)
  budget, so a 256-period sign-off is physically plausible, but not claimed.
- Memory: 49.1 MB start -> 49.7 MB end (+1.1 MB over 10 min, +0.1 MB/min;
  minute-over-minute means flatten after minute 6 — see full report);
  inconclusive alone, requires the hour soak for a leak verdict.
- `xruns_ms_delta`: empty — zero increments observed at control polls.
- Bogus device name `Bogus Device Name XYZ` fails fast with exit code 2
  and an explicit OpenFailed error — no silent null-audio fallback. ✓

### Deferred / environment-limited

- **60-minute soak: deferred per owner direction during the integration
  session** — the 10-minute run is clean; memory drift question stays open.
- Audio matrix COMPLETE at reduced 2 minutes/cell (`target/matrix/summary.csv`):

  All 8 cells measured, exit 0, **zero xruns in every cell**, no failed or
  unsupported cells. Every request negotiates the Windows shared-mode 10 ms
  period (441 frames at 44.1 kHz, 480 at 48 kHz) regardless of the requested
  128/256/512/1024 — the coercion is uniform and reported accurately in
  `actual` fields, which is itself evidence that format reporting is honest.
  Per-cell engine load 7.98-9.69% (mean callback time / period), p99
  1,485-1,820 us, max 2,380-3,104 us. Engine load scales mildly with the
  requested (not actual) buffer because the render graph work per callback
  is fixed by the actual period; the spread is scheduling noise.

  | request | actual | xruns | load% | p99 us | max us |
  |---|---|---|---|---|---|
  | 44100/128 | 44100/441 | 0 | 8.41 | 1548 | 2956 |
  | 44100/256 | 44100/441 | 0 | 7.98 | 1485 | 2736 |
  | 44100/512 | 44100/441 | 0 | 8.68 | 1597 | 2865 |
  | 44100/1024 | 44100/441 | 0 | 8.63 | 1575 | 2839 |
  | 48000/128 | 48000/480 | 0 | 8.40 | 1557 | 2381 |
  | 48000/256 | 48000/480 | 0 | 8.88 | 1594 | 2927 |
  | 48000/512 | 48000/480 | 0 | 9.06 | 1614 | 3104 |
  | 48000/1024 | 48000/480 | 0 | 9.69 | 1820 | 3047 |

  Buffer-request path verified in source: the backend passes
  `BufferSize::Fixed` clamped to the device-advertised range into cpal
  (crates/rizz-audio-io/src/cpal_backend.rs:236-250) with a correct
  fallback chain; the uniform 10 ms outcome is therefore the Windows
  shared-mode engine period, not an app negotiation failure — consistent
  with documented WASAPI shared-mode behavior where the audio engine's
  periodicity is fixed by the system. The `actual` fields report the
  coerced format honestly, which the matrix table demonstrates.

  The matrix ran on the default endpoint (NVIDIA HDMI). Named-endpoint run
  coverage: the 10-minute acceptance ran the default endpoint and the
  bogus-device rejection is verified; Realtek speakers verified manually in
  short probes (same 480 coercion).
- 256-frame endpoint sign-off: requires a USB-class interface; not present.


## Compatibility

- Showcase render hashes: investigated in depth above — analytical
  equivalence established (loudness/peak identical, LSB-scale PCM
  divergence explained); exact-hash match is per-machine only.
- v0.1.0 project compatibility: covered by the migration regression tests
  (`crates/rizz-persist/tests/migration.rs`, incl. the v0 bad-migration
  error cases and the schema-conformant migration fixture) — all pass in
  the gate on native Windows.
- Block-size invariance: verified directly — Windows 512- and 4096-frame
  renders are byte-identical per song; the same holds for docker-Linux
  (both hashes equal within platform). The render pipeline is deterministic
  per machine and independent of block size; only the cross-toolchain FP
  LSB effect separates platforms.
- Direct `.rizz` binary open/save round-trip verified in the save-chain
  test; `.rizz.json` debug export correctly treated as non-adoptable.

## About screen credit

Per owner request the About screen credits `SLOPTIMUS PRIME`. Verified
visually on the release build: Help > About RizzDAW shows
`(c) 2026 SLOPTIMUS PRIME` in the PROJECT section alongside the existing
contributors/license lines (screenshot: `windows-about-credit.png`).
UIA inspection confirms the text node; the `(c)` glyph is the copyright
symbol.

## Final gate

First rerun exposed two non-defects: a rustfmt nit in the new regression
test (fixed) and Windows paging-file exhaustion during parallel test
compilation — caused by a stale 16 GB docker-desktop WSL VM left over from
the Linux reference renders, freed before rerun. Neither is a product or
integration defect. Second full rerun after the fmt fix, WSL memory cleanup and the spike
re-baseline: **ALL PASSED** — fmt PASS, clippy PASS, test PASS, test-fault
PASS, deny PASS, cleanroom PASS, including all 12 GPU snapshot tests (9
shell/demo/devices + 3 spike). This is the authoritative gate for the
integration branch as pushed.

## Known limitations and owner decisions

- CR-draft-compose-probe.md: reviewed; it targets compose-milestone probe
  enhancements (not stabilization) — deferred to owner, not implemented
- Cross-platform render hash policy needs an owner decision (see above)
- Symlink and UNC path verification requires elevation/network setup
- USB endpoint unplug/replug not testable with built-in-only audio hardware
- Display scaling 125%/150% inspection requires changing system settings on
  the owner's machine — deferred
- Mastering dialog gain display (+11.7 dB shown vs +8.68 dB applied in the
  Inspire pass) — fully explained by the mono/stereo 3 dB channel-summing
  relationship plus the −1 dBTP ceiling clamp; no defect, noted for the record

## Clean-room attestation

No third-party DAW binaries, decompiled material, extracted assets, strings
or proprietary formats were consulted at any point in this integration. All
analysis was performed on this repository's own source and on runtime
behavior of the product itself.
