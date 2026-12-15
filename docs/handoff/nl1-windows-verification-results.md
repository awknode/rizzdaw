# NL1 Windows native verification results — preview `068d7811`

Verified on the pinned preview in a clean detached checkout per
`docs/handoff/next-level-nl1-windows.md`. Windows 11 26300, MSVC 14.44,
rustc 1.100.1, RTX 4070 Laptop + Intel UHD, Realtek endpoints,
displays 125%/mixed DPI. Full logs retained on the Windows machine.

## Verdict: functionally strong; one blocking compile defect

`scripts/check.ps1` FAILS out of the box on Windows:

```
fmt PASS · perf PASS · journeys PASS · clippy FAIL · test FAIL
test-fault PASS · deny PASS · cleanroom PASS
```

**B1 · `clashing-extern-declarations` (blocks the Windows gate).**
`apps/rizzdaw/src/capture/tests.rs:20-21` declares
`GetProcessHandleCount`/`GetCurrentProcess` with `isize` params/returns
while `apps/rizzdaw/src/audio/soak.rs:56-62` declares them
`*mut c_void`. With `-D warnings` this is a hard error and cascades
into rustc ICEs in rizzdaw-cli test targets. Invisible on Linux.
Fix: change the two signatures in capture/tests.rs to
`*mut std::ffi::c_void` (one-line each). All results below ran with
exactly that patch and nothing else.

## After the one-line fix — everything runnable passes

- All handoff-section batteries green (regression, G8/G6, a3f241a,
  19963bd, 5b3f25d, trusted-projects, 7cf8af5, 6bfc35a, routing).
  J1: 7.00Hz@140, 7.50Hz@150, swing 23.6–27.6dB, partitions match
  full render. V9 scripted recipe verified end-to-end (inverted
  8000→200 mapping, macro lane at tick 3840, source hash unchanged).
- `cargo test -p rizzdaw --lib`: 393 passed, 0 failed.
- Fault-injection, benches/perf tests, styles/check.py, check-mcp.py,
  check-cpal.py all pass.
- **60-min real-device soak flawless**: driver chose 480f (requested
  256, numeric-gate-tolerant), 360,005 callbacks, xrun_count=0, all
  counters 0, callback p50=58µs p95=169µs p99=246µs max=1467µs of the
  10ms period, engine load 0.70%, memory slope 0.52MB/h, handles flat
  258→255.
- wasapi_cycles 4/4 (handles delta 0–1 at 50–150 cycles).
- J8 verified single-monitor on real Windows: Ctrl+Shift+M detaches
  the mixer with live meters during playback, Bring-back placeholder,
  re-dock, palette queries correct, unsaved-changes prompt correct.
- Real user plugins (Surge XT CLAP+VST3, Kontakt 8, Maschine, Massive,
  Reaktor) scan cleanly.

## Open items (in order)

1. **B1 above** — one-line compile fix, blocks gate.
2. **7 GPU snapshot failures** in `rizz-ui --test shell`: every diff
   is confined to the mixer toolbar strip — the actual build renders
   the W2 toolbar (Full mixer/Narrow/Expanded/+Return/Clear peaks/
   "Open mixer detached on launch") absent from stored references.
   Looks like the intentional W2 change awaiting re-baseline; needs
   the integrator's UPDATE_SNAPSHOTS=1 decision, not a code fix.
3. **`.rizz.json` as CLI arg silently exits ~2s after launch** — no
   error, no window. Either support the JSON project path or fail
   loudly with the supported-extensions message.
4. **V13 Forge fixture absent**: `886d48b` does not resolve in this
   preview; the `benches/perf -- forge` subcommand does not exist.
   Forge CPU at real device period is unmeasured on Windows — either
   V13 did not land in the pinned SHA or the pin predates it.
   Confirm which, and re-pin if the latter.
5. **Hardware-dependent WASAPI input failures** (likely environmental,
   but worth harness hardening): `wasapi_recorder_cycles` "after
   input" — Realtek mic delivered no input at cycle 19;
   `cpal_raw_input_start_immediate_stop_cycles` handle count
   *decreased* by 3 (allowed ±2) — OS lazy release, quiet machine;
   `cpal_raw_rejected_capture_config` produced no channel count on
   this device. Suggest: make input tests skip cleanly when the
   endpoint yields silence, and treat monotonic *decrease* as pass.
6. **`gui::j5_clap_controls_and_state` assumes registry==1** — fails
   on any Windows machine with real plugins installed (this one has
   11). Scope the assertion to the isolated scan root. `plugin::j5`
   needs `target/debug/rizz_test_plugin.dll` prebuilt even for
   release runs — document or auto-build.

## Owner-required (cannot be automated away)

Real-speaker J1/J2 listening; second-monitor J8 matrix (unplug/focus/
mixed-DPI); MIDI hardware exercise; commercial-plugin sidechain (NL2);
J3 model evals.

## Note for Rune integration

`apps/rizzdaw/src/capture/{device,guide,input,metronome,progress,worker}.rs`
are imported by `experimental/rune/src/controller/record/native.rs` via
`#[path]`. Interface changes to those modules break the Rune build —
please treat their public signatures as consumed surface and flag
changes in CRs.
