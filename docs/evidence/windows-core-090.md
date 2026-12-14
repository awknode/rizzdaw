# Windows core-architecture integration evidence — v0.9.0

Integration branch: `integration/windows-core-090`
Base: v0.8.3 release main (`eb6a407`), merged `preview/core-architecture`
at exactly `de48e149162f165d366db4d80a88c6b44888ab43` (Linux-verified:
1,356 passed / 0 failed / 28 ignored, 76 fault-injection, at that revision).
Version bump to 0.9.0 is integrator-owned: workspace `Cargo.toml` plus
exactly the 13 rizz package entries in `Cargo.lock` (petgraph 0.8.3
upstream correctly preserved). Excluded per instructions: T-164 typed-core
experiment, standalone Link proof branch.

## Environment

- Windows 11 x64, Visual Studio 2022 Build Tools, MSVC x64
- Rust pinned by `rust-toolchain.toml`; fresh target directory and profile
- Display: 100% scaling (96 DPI), multi-monitor
- Built-in WASAPI endpoints only; no USB audio interface
- Plugins: Surge XT 1.3.4 (CLAP+VST3), TDR Nova 2.2.3, Kontakt 8,
  Maschine 2, Massive, Reaktor 6 (+FX)

## Defaults preserved (verified)

- Serial DSP: no worker operates on the active graph; scheduling experiments
  stay model-only.
- Resident media: `RIZZ_PAGED_PLAYBACK`/`RIZZ_PAGED_EXPORT` unset in all
  default testing.
- CR-006 VST3 production policy: physical bus descriptors, main-stereo
  playback, auxiliary buses deactivated.

## Verification gate

`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1` on
the merged tree — **ALL PASSED**: fmt, strict clippy, **test 1,368 passed /
0 failed / 38 ignored across 127 suites** (Linux: 1,356/0/28; the delta is
Windows-specific WASAPI and platform tests), fault-injection 76/76,
cargo-deny, cleanroom (1,892 files). Separate ignored/opt-in runs:
`plugin_state` 7/7, `export` 3/3, desktop journeys 5/5 including
`kill_during_save_and_recover`; WASAPI hardware cycles 4/4 on real
endpoints (handle-leak, drop-without-close, rejected-open cleanliness);
endpoint period probe 1/1.

One flaky failure observed and diagnosed, honestly recorded: an early gate
run under simultaneous compile+test load failed
`browser_keyboard_midi_track_and_dirty_project_guard` once (undo_len 0
after MIDI-print commit). The product commit ordering is correct by
construction — `insert_pattern` pushes the undo entry *before* the
completion reply is sent (media.rs), so the observed state is only
reachable when the import itself transiently fails under resource
pressure; this machine has documented memory/paging pressure incidents.
The test passed 3/3 isolated and in the final full gate. No product change
made; no test weakened.

## Render parity oracle vs released 0.8.3

Baseline captured with the published 0.8.3 release binary
(`rizzdaw-dlverify-083`, release profile) using the same
`rizz_test_plugin` fixture DLL as the candidate; deterministic generation
reproduced the previous session's baseline hashes exactly. Candidate:
0.9.0 release CLI, same fixture DLL. **All eight fixture hashes identical
— gain, impulse, compressor, plugin, overlap, automation, drums, gravity —
80 renders, 160 comparisons, pass.** Serial rendering is bit-exact with
the released 0.8.3 on matched inputs, including repeat reproducibility and
block-size invariance pairs.

## RIZZ_MAIN_ONLY policy reconciliation (native, per handoff)

All three policies scanned fresh (probe-generation invalidation forced
re-probe of all 9 modules each time — automatic, no manual cache deletion):

| Policy | Result per class |
|---|---|
| unset (production) | All 8 VST3 classes physical descriptors, supported; CLAP strict (see behavior note) |
| `0` strict | Only Massive [2]/[2] passes; all aux/multi-bus classes rejected with precise structured reasons (`Extra(Input, 1)`, `MultipleMains(Output)`, `Extra(Output, 1)`, `InstrumentMainInput`) |
| `1` experimental | Aux-typed buses hidden with `rizz:main-only` tag: Surge XT Effects (CLAP+VST3), TDR Nova, Reaktor 6 FX project to stereo. Multiple-main topologies still refused even here: Kontakt (32 main outs), Maschine (main ins), Surge XT VST3 (3 main outs), Reaktor 6 instrument |
| unset again | Full rollback: physical CR-006 descriptors restored for all 8 classes |

Key finding: the experimental adapter can only hide aux-typed buses, not
multiple mains — so CR-006 production is strictly more capable for
Kontakt/Maschine/Reaktor. Policy agreement between scanner and runtime
verified by construction (the same probe generation gates both).

## Behavior note — multi-port CLAP in production

The merged tree scans multi-port CLAP plugins strict in production
(`Extra(Input, …)` unsupported) unless the experimental adapter is opted
in. The released 0.8.3 scanner accepted multi-port CLAP layouts, but
multi-port CLAP runtime processing was never verified with a commercial
plugin in 0.8.3 — the 0.9.0 strictness makes scanner and runtime agree
conservatively rather than advertising unverified behavior. VST3 duplicates
of the same plugins (Surge XT) remain fully supported. Documented in the
release notes as a deliberate correction, with the opt-in escape hatch.

## Opted-in and desktop journey results

NightDrive musician's acceptance (ignored, real commercial plugins):
**ALL STAGES PASS** — composition, reopen, import, stretch print with
undo/redo, rack audibility (mean-abs-diff 0.06755), live multi-output Surge
XT through the trust flow (outputs [2,2,2], correctly selecting the
supported VST3 variant over the strict-scanned CLAP one), TDR Nova
insertion, freeze/reopen/re-authorize/thaw with state, bounce in place,
stereo export. Host-only repeat-render mean-abs-diff **0.000000**
(instrument muted); Surge XT live variance 0.0356 isolated to the plugin's
free-running analog-modeled voices.

`scripts/check-mcp.py`: both suites pass — Agent Link guards, loopback
status/transport, redaction, deadline; discovery, beats, analysis,
alignment, new-song and plan/apply/reopen. `tools/test_link_proposals.py`:
OK. `tools/test_workshop_review.py`: 16/19 — the 3 errors are test-setup
symlink creation failures (`SeCreateSymbolicLinkPrivilege` not held;
Windows requires Developer Mode or elevation), the product code paths
never execute; Linux covers all 19.

## Eight-class commercial VST3 matrix — 8/8 full lifecycle

Run on the candidate against the production cache. Every class passed
instantiate → activate → 512-frame processing → state capture → parameter
edit → editor open/close → removal:

| Plugin | State bytes | Notes |
|---|---|---|
| Surge XT Effects | 1,138 | editor ok |
| Surge XT | 50,255 | editor ok |
| TDR Nova | 3,599 | editor ok |
| Kontakt 8 | 3,879 | editor ok (NI resource-resolution log noise only) |
| Maschine 2 | 68,783 | editor ok |
| Massive | 2,732 | editor ok |
| Reaktor 6 | 27 | editor ok |
| Reaktor 6 FX | 27 | editor ok |

## Paged export parity (RIZZ_PAGED_EXPORT=1)

Night Market bars 1–5 (480,000 frames), resident vs paged, five block sizes
(64/256/480/512/4096): **sample-data SHA-256 identical for all ten renders**,
each mode block-size invariant (single hash across sizes). The automated
`tools/check-night-market-pages.py` checker passed in full: repeat renders
bit-exact (max_abs 0.0), paged stderr signature `verified WAV (32 shared
pages)` matching Linux, mutated-source rejection correct and distinct per
mode (`source changed or hash mismatch` / `content hash differs`), stale
revision detection on `review`, no published output file on failure.
Container hash matches the Linux evidence — cross-platform byte-identical
exports.

## Media replacement and recovery

Mutating one byte deep in `amber-tide.wav` after project save: paged render
fails explicitly (`Paged export source verification failed: source changed
or hash mismatch`, worker exit 4) and leaves no output file.

## Musical range review (native CLI journey)

`tools/check-musical-review.py` PASS. Glass tide −2 → −3 dB absolute:
dry track exactly −1 dB; bars 2–4 mix RMS fell 0.105048 dB with null RMS
**−47.069664 dBFS — bit-exact agreement with the Linux evidence**.
Concurrent-edit protection: `review`/`plan`/`apply` refuse `stale_revision`;
repeat render refuses `output_exists`; discard leaves inventory unchanged.


## Link v1 boundary

Production pairing offers status plus optional transport only; proposal
verbs are denied regardless of transport consent (suite tests:
`legacy_pairings_reject_every_proposal_verb_without_negotiation`,
`proposals_require_separate_consent_even_with_transport`). Pairing files:
fresh `create_new` semantics, per-user local folder, colon-free `.json`
names, Unix mode enforcement and **Windows reparse-point refusal**
(file attributes `0x400`) verified by platform-specific code in
`link/pairing.rs`. Runtime junction scenario not separately automated —
the metadata attribute check is direct and unit-covered paths pass.

## Hardware and performance

Machine: Windows 11 x64 desktop, built-in Realtek HDA + NVIDIA HDMI
endpoints only — **no USB audio interface**; Nahimic virtual devices
present but unused. Power mode: desktop, plugged in.

**R-PERF-01 offline throughput — PASS.** Fixture generated by
`rizz-perf generate` (32 tracks × 8 clips, 97 devices, 48 kHz stereo,
768,000 frames). Three paired release-profile runs of the candidate CLI:
1.852 s / 1.768 s / 1.963 s — **median 8.637× realtime against the ≥8×
gate**, all three renders bit-identical (blake3
`4a13ada6737c42458799207b8cd613ff1289fbf89283e42fe191eb2038d7dca5`).

**Endpoint period capabilities — measured.** `periods` probe on the
default render endpoint (ASUS VP28U, NVIDIA HDMI): the driver reports a
single shared-mode period — default = fundamental = min = max = **480
frames at 48 kHz**. 256/128/64-frame requests are NOT negotiable on this
machine (`engine permits N frames: false` for all three). Therefore the
fixed-period R-PERF-04 gate (600 s at actual 48 kHz/**256**) **cannot
qualify on this hardware** — per the handoff, unavailable capabilities are
labeled untested rather than substituted. 64/128 are likewise unsupported
here. Physical loopback latency requires a measured loopback cable/setup,
which this machine does not have: untested.

**Null-driver engine diagnostic** (10 minutes, 256-frame callbacks):
600.011 audio-seconds, mean callback load 8.517%, final EMA 6.535%,
over-budget 43, xruns 424 of 112,502 calls. The null backend uses a
software timer; Linux baseline evidence (T-31) records thousands of
equivalent status increments for the same artifact class, so null xruns
are diagnostic-only and not a device-gate signal.

**Physical soak — 600 s on real hardware, zero xruns.**
`rizzdaw.exe --soak target/perf-v1/perf.rizz --minutes 10 --rate 48000
--buffer 256` against the reference fixture (32×8, 97 devices). Actual
negotiated format on the physical **Speakers (Realtek(R) Audio)** endpoint:
48 kHz stereo F32, fixed 480-frame period (256 requested, not negotiable —
see period capabilities above). Results: 600.010 elapsed seconds,
28,800,480 frames, 60,001 callbacks **all exactly 480 frames** (histogram
single bin, zero overflow/skipped), **zero xruns in every counter**
(backend, engine, bridge deadline, missed plans, aggregate), mean engine
callback load **5.94%** (budget 40%), callback service times centered
~500 µs of the 10 ms period, RSS flat at ~51 MB across the full run.
`python tools/check-soak.py target/probe-090.json` exits 1 with the single
reason `incomplete or variable 256-frame period` — the expected,
hardware-imposed disqualifier; every other numeric gate condition
(physical device, 48 kHz stereo, duration, zero xruns) passes. This is
valid evidence for the 480-frame format only and does not claim R-PERF-04.

**Device lifecycle on real endpoints.** WASAPI cycle tests 4/4:
output open/close cycles leak zero handles, drop-without-close is clean,
rejected opens stay clean, controller create/drop cycles clean. Rate and
device switching with verification is covered in the merged session suite
(`paged_device_rate_switch_verifies_resident_and_keeps_ticks` and the
audio-io state-machine tests passed in the gate). Physical unplug/reopen
recovery cannot be exercised on built-in endpoints that cannot be
removed — untested here; the fake-backend state-machine coverage passed
in the gate.

## Not advertised in 0.9.0 (deliberate)

- Live parallel/worker DSP — serial remains the reference and default.
- Auxiliary bus routing (sidechain/multi-out) — deactivated, not routable.
- MCP proposal/selection/receipt tools — require authenticated v2 pairing,
  which is a draft; v1 production is status + optional transport only.
- Paged playback/export — opt-in experimental, off by default.
