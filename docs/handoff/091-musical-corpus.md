# Musical regression sessions · Linux and Windows replay

Run from a fresh checkout, using the pinned toolchain, empty build target,
temporary profile and one test thread. Keep the input project and media
read-only. Record commit/tree, OS, compiler, build profile, CPU, output,
elapsed time and peak process memory. A debug callback exercises the engine;
it cannot measure a physical device deadline. Use the existing V13 benchmark
for performance acceptance, with the original thresholds.

## Relay and Night Market

`task/091x-musical-corpus` commit `12787b1f2efc61af3114c4bd72589212c3cccecc`,
tree `df99fe010a3ce46065aaf3e801a6bd173a20f4b1`, adds two test files to RC3.

```text
cargo test --locked -p rizz-engine --test musical_session -- --nocapture --test-threads=1
cargo test --locked -p rizz-engine --test musical_session -- --ignored --nocapture --test-threads=1
cargo test --locked -p rizz-engine --test recipe_catalog -- --test-threads=1
cargo build --locked -p rizzdaw-cli --bin rizzdaw-cli
python -B tools/check-musical-review.py --cli <absolute-path-to-rizzdaw-cli>
```

Linux x86-64, Rust 1.100.1, debug, 2026-12-17. Linux executed the first
two commands via the test binary from `cargo test --no-run` for process-only
measurements. Three session tests, catalog, CLI journey, engine formatting
and targeted Clippy passed. Result index SHA-256
`cb24cff3e9251463613af4807bc7b97bda75668e932535bbe2e87d073544dde3`.

| Session | Invariant | Observation |
|---|---|---|
| Relay 44.1 kHz | 88,200 stereo frames, 127-frame live vs fresh 512-frame offline | Exact match. Peak 0.2395739, RMS 0.0023099; 3497 / 3673 ms |
| Relay 48 kHz | 96,000 frames, same comparison | Exact match. Peak 0.2395739, RMS 0.0022903; 4251 / 3566 ms |
| Pulse grid | Four bars routed to a return; three atomic save/reopen passes, 480 vs 64/257/1024 | 16 hits, zero sample error; exact stereo, RMS 0.0010229 |
| Extended pulse grid | 64 bars, 6,144,000 frames at 48 kHz, 511-frame chunks | 256 hits, zero sample error; 2532 ms render |
| Night Market | Dry and master range, edit, reopen, repeat refusal and protected inputs | Master −5.804706 dBFS peak, −18.666235 dBFS RMS; edited render 0 clipped; project and 38 WAVs unchanged |

Core Relay process: 16.771 s elapsed, 15.826 s CPU, 22,748 KiB max RSS.
Extended process: 2.536 s elapsed, 2.428 s CPU, 17,848 KiB max RSS. These
are first observations. Compare repeated same-machine runs before attributing
performance drift to code. Compare levels descriptively across machines.
Only require bitwise null for the specified two paths on the **same build**.

Relay uses two editable native scores (16 notes each, overlapping chords),
two 160-point gain lanes, Shaper inserts and a routed pulse. It checks device
availability, finite unclipped output, sustained sound between pulses,
playhead and callback allocation guards. Its synthetic factory has no
compatibility PCM. The separate pulse persistence test does not prove a
live Forge session can be moved with external assets. Retain `forge_host`
and `forge_export` tests for print verification and relocation.

`recipe_catalog` pins the 48 exact recipe names and families and checks 256
expanded oscillator references including absent table defaults. Revision 1
is proposed fixture data. It does not detect new math under an old name.
No bank hash, serialized state or parameter identifier was changed.

## Delayed automation during tempo edits

`task/091x-pdc-tempo` commit `3c8e51e46745b415512f55fdff2deb978a568437`,
tree `1ee9e60748a6676e3b65f4479e10a09796fab5c9`, is a separate maintenance
branch. At 48 kHz, 120 BPM and 960 ticks/quarter, tick 964 lands at 24,100.
Add 4,353 frames of upstream latency: the downstream step belongs at 28,453.
Changing to 150 BPM at 24,337 fired it at that edit, **4,116 frames early**.
The new plan now retains tick anchors and uses the historical tempo of
delayed frames, including when a second edit occurs before the first drains.

```text
cargo test --locked -p rizz-engine --test pdc_tempo -- --test-threads=1 --nocapture
cargo test --locked -p rizz-engine --test effect_lanes --test clocked_effects -- --test-threads=1
cargo test --locked -p rizz-engine --lib -- --test-threads=1
cargo clippy --locked -p rizz-engine --lib --test pdc_tempo -- -D warnings
cargo fmt --check -p rizz-engine
```

`9af1f2fe` reproduced on the built-in target. `441d1a1c` passed that control
and failed the equivalent plugin-event probe. Final Linux run: 2 focused,
13 related and 152 library passed, 2 ignored; Clippy and fmt passed. The two
probes compare complete delayed traces against zero latency for step/linear,
one/two edits, 337/4353 frames of delay and 64/127/512/4096 blocks (64 cases).
Callback allocation guard active. No adapter ABI or plugin transport clock
change. Result index SHA-256
`93dc9901e571c50363ee980f3ba7d88a20ce99350d94539904eeaf64d32b815b`.

### Maintenance integration review

[Windows independently passed](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7823661963)
the exact PDC branch (two focused, 408 engine / four ignored). Recommend
review for the first maintenance integration after 0.9.1. No project schema
or DSP formula change. `automation::bind` retains original tick anchors only
for delayed lanes; source-map resolution reuses the existing historical clock.
When a previously untimed plan first needs this history, its position history
charge increases from N to 2N units, shared across inserts, not per lane.
`plan.rs` still charges this against `1 << 23` stereo frames before allocation.
The 4,353-frame fixture needs 34,824 additional bytes of raw tempo samples,
excluding page headers and the worker's tick copies. Near-budget plans may
now be refused: measure that boundary before inclusion, without increasing the
limit. Recheck playback after two rapid edits on the integrated revision.

### Routed seek/loop extension

`bfa0411fb01778e4599f104614a1bdf88b0a7ba1` tree
`555bcde3a96ef5696954a7ae102a89f3869c9823` adds a sample-grid oracle for
44.1, 48 and 96 kHz × 64/127/511/4096 frames × two bar origins. A queued
seek enters a nine-tick loop straddling a beat. Independent expected offsets
are 161/175/350 frames and periods 207/225/450 frames. Across 24 cases
and 1,560 wraps both channels hit every expected pulse, with zero samples
elsewhere, correct stop return and subsequent silence under allocation guards.
Linux `cargo test --locked -p rizz-engine --test musical_session -- --test-threads=1 --nocapture`:
3 passed, 1 extended diagnostic ignored. Targeted Clippy and engine fmt passed.
Index `0160fbc49391f54c1599ec429ab60408fbc68cdd99a7367747150db599f4f0d6`.
The earlier [Windows corpus run](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7823718246)
and [64-bar run](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7823786022)
cover `12787b1f` only.

### Polyphonic loop and post-release seek

`61b9dcbd7ff7568531c6ee61219293e3bf22fec8`, tree
`2008e34bf939634ea8596408137ced86d73894dd`. Two Forge layers enter a held
chord at tick 1660, wrap across the second attack and jump beyond both
releases to tick 3550. The dry signal clears exactly. With the Shaper, the
44.1 kHz residual decays from −0.00001339092 at frame 3072 to −0.00000311755
at 4095. All 1024 tail samples match the documented 10 Hz DC blocker to
0.1% relative plus 1e-9 absolute tolerance. Both paths match bitwise across
64, 511 and 4096 frames independently at 44.1 and 48 kHz. Callback allocation
guards passed. The initial silence-only oracle `12843015` incorrectly counted
this filter decay as a stuck note; `498badc5` passed audio but failed lint.
No DSP modification was indicated.

Final Linux run: same session command as above, 4 passed, 1 ignored;
`cargo clippy --locked -p rizz-engine --test musical_session -- -D warnings`
and `cargo fmt --check -p rizz-engine` passed. Index
`0dcbb3e0468574f5667b1396773cb6cbc648edf4a2e61e4e8ae428e9d2c9bac9`.
After desktop gates, use this single cumulative pin for both new tests.

## Pressure Lock and MIDI

Preserve the original seed-7 F minor project, authored 64 bars and both J2
drops. Existing `examples/styles/dubstep/check_j2.py` checks repeatable
compatibility prints, onset/ducking, sub correlation, loudness and clipping.
Keep its previous acceptance evidence separate from Relay and this replay.
An intentionally different live synth print is not a null-test failure.

Desktop follow-up: `cargo test --locked -p rizzdaw midi::input::tests -- --test-threads=1`
exercises channel pedal, retrigger, stop/panic, overflow and timestamp
handling. Verify actual devices on Windows. Use `rizz-engine`'s
`live_instrument`, `transport`, `rt_safety` and `stream_source` for seek,
loop, note lifetime, refusal under cache pressure and plan swaps.
