# T-246 · X4 Auto Filter · independent Linux review

**Request changes** on `95add37..42d817a` (registration `28bd05d`, DSP `42d817a`). The fixed-rate eighth-note path looks correct. Two modulation issues remain in `crates/rizz-dsp/src/auto_filter.rs`.

1. **Free-rate automation produces audio-rate sweeps** (250–264, 426–430, 494–516). V4 evaluates elapsed time times the instantaneous Hz. Ramping log Hz does not smooth that phase. In a Python probe at 48 kHz, changing 1 to 2 Hz at 60 s over 30 ms gives `(60+i/48000)*2**(i/1440)` = 60, 60.028909, 120.06 cycles at i=0,1,1440: about 2 kHz on average instead of 1–2 Hz. Both entry points are affected. Preserve phase across free-rate edits using rate history or a compensated phase origin; re-anchor deterministically at transport discontinuities. Test late automation across partitions without changing absolute sync rounding.
2. **Follower modulation exceeds full scale** (324–337, 437–439). M0 (`docs/modulation-design.md`, source mapping) clips the envelope to [0,1]. Here a settled stereo peak of 2 at +100%, neutral LFO and 1 kHz base yields +6 octaves capped at 20 kHz rather than +3 at 8 kHz. At −100% it gives 20 instead of 125 Hz. Extreme finite input can pin cutoff long after the signal returns to normal. Clamp the modulation source before scaling; test both signs, overload recovery and step timing.

## Transport and RT boundary

- Keep the concrete `AutoFilter::with_meter()` instance in the render plan. `create()` and `create_with_meter()` erase `process_at`; `Processor::process` intentionally disables synced modulation. Dispatch `process_at(left,right,n,params,start_frame,clock)` for each contiguous span, splitting at wraps, seeks and automation boundaries. Supply actual signed project frames, matching rate, fractional absolute tick, project BPM, stable seed and, when active, M7 phase already including phase offset and grid rounding. V4 ignores ordinary phase/rate with a pattern. Preserve device histories on unchanged plan swaps. No engine wiring in this range.
- Fixed arrays, zipped bounded iteration, atomic publication, finite sanitization, denormal flushing and V2 state/output bounds (±16) look sound. Prepare/reconfigure off RT (V2 allocates delay storage). No obvious internal RT allocation, lock, I/O or panic. The by-value clock closure must also be RT-safe to call **and drop**. V2 clamps sample rate to 44.1–192 kHz; outside that range its tuning differs from X4's clock.

## Evidence and limits

- `git diff --check 95add37..42d817a` exited 0. Static inspection plus `python3 -B -` numerical probes only, not execution of Rust. At 140 BPM, 480 ticks equal 9450 frames at 44.1 kHz; triangle peaks 4725/14175/23625 agree. At 48 kHz absolute rounded edges are 0/10286/20571/30857/41143/51429/61714/72000. The dotted test checks +16538 at 120 BPM but only callback addresses on the negative side; V4 gates before transport zero. Assert neutral cutoff there and add nonintegral-period and pattern cases.
- Independent small-signal SVF calculation, 48 kHz, 1 kHz cutoff, zero resonance/drive/modulation: with `x=tan(pi*f/48000)/tan(pi/48)`, divide `[1,x,x²,abs(1-x²)]` by `hypot(1-x²,sqrt(2)*x)` for LP/BP/HP/notch. At cutoff: −3.01 dB for the first three, notch null; LP at 10 kHz −42.74 dB, HP at 100 Hz −40.03 dB. Mode mapping and transposed three-band vowel path match V2. No X4 response regression test. Float32 one-pole probe at 480 samples gave rise/decay 0.7079455/0.7079455 against 0.7079458.
- Supplied `/tmp/opencode/nl1-8894eaf/T-246.log` records six passes, 90 filtered out and completed dev check with workspace warnings. Guard covers all modes, both fallbacks and reset. Stereo samples and final meter compare exactly across 64/256/480/512/4096 and reset; fixed controls only, 8192 frames. Pink-noise test measures processed audio against ±3% using a local A3-style fit, not integrated A3. ParamBlock round trip is not save/reopen. No red run evidenced in that log.
- Review complete; no contract or dependency requests. Cargo, engine guard/transport, persistence, release performance and platform gates not run per review scope. Retest after fixes and verify real dispatch under the engine guard.

I did not access forbidden sources (§0.2).

## Independent re-review · `b32cf2b..c64f48b`

**Request changes for one new free-rate timing regression.** Both original findings are resolved. `render_frame` now advances by smoothed Hz / sample rate on contiguous frames in both entry points, re-anchors on jumps and clears history on reset. Supplied M7 phases retain precedence and sync still uses the absolute V4 clock. Clipping the follower **state** to unity also bounds release after overload. No new RT allocation, locking, I/O or panic path apparent.

**Discrete free shapes lose V4 rounding** (`auto_filter.rs:474–484`, `motion/lfo.rs:101–115,148–151,243–280`). Even without an M7 pattern, X4 supplies `Some(pattern_phase(...))`, telling V4 the phase is already grid-rounded. It is only split into cycle and fraction. At 48 kHz, 13 Hz, square, zero offset, the first falling edge is at 24000/13 = 1846.154 frames. V4 promotes it to frame 1846; X4 still sees 23998/48000 < 0.5 there and flips at 1847. At 100% depth and 1 kHz base that is 8 kHz instead of 125 Hz for one sample. Preserve nearest-frame discrete edges on the integrated timeline without snapping continuous shapes or overriding external patterns. Add a fixed free-rate square regression across frames 1845/1846, including a seek.

**Regression quality.** The four additions preserve the prior six tests. Late sine automation bounds adjacent cutoff jumps and compares stereo and final meter exactly across all five partitions. The seek uses constant controls and silent pre-roll. Neither test proves the rate actually changes: a constant 1 Hz sine already spans the asserted range in 0.225 s. Add a post-ramp period check (24,000 frames at 2 Hz) and exercise fallback automation. The new nonintegral edge assertions cover sync only. Strong follower checks cover both signs, 480/4800-frame −3 dB timing and recovery from `1e30`.

**Checks:** `git diff --check b32cf2b..c64f48b` → 0. Static inspection and arithmetic only. Builder `/tmp/opencode/nl1-8894eaf/T-246-fix.log` records 10 passed, 90 filtered, dev check finished, four workspace dependency warnings and `EXIT:0`; no red run shown. No builds, tests or platform gates run independently per scope. No contract or dependency requests.

I did not access forbidden sources (§0.2).

## Independent static re-review · e60a975

**Accept X4 DSP.** The prior discrete timing blocker is resolved. At 13 Hz,
48 kHz, frame 1845's midpoint is 23991.5, frame 1846's is 24004.5; only
1846 advances to the 24000 boundary. `free_readout` applies this rule to
discrete shapes, handles signed ties, leaves saw continuous and defers to
external patterns. V4 consumes the supplied phase without a second offset.
Seek and fallback coverage now includes the settled 2 Hz period (24,000
frames) after the 1,440-frame ramp. No new callback allocation path found.

Read `nl1-audio-a0e19bafc6.log`: 14 X4 unit tests passed; its M2 Clippy
failure is followed by a clean `nl1-modulation-7d65a22337.log` with the same
Audio pins. No independent execution. Local pink-noise fitting alone does
not establish real A3 registry dispatch; see separate M7 integration review.
