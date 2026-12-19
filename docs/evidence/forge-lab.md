# Forge Lab · private musical references

Run from this lab checkout with the pinned consumers already present in Git.
Python 3.12+, NumPy, SciPy, the repository Rust toolchain and locked offline
Cargo sources. FFmpeg supplies integrated loudness and true peak; `--fast` skips both.
Use fresh, private output directories. The build extracts an exact consumer into
the temporary target, overlays only the example, and keeps one small worker.
The examples in the lab checkout itself are **not** a stock sound baseline.

```sh
lab=crates/rizz-engine/examples/forge_lab.py
slot=../nl1/docs/next-level/build_slot.py
python3 -B "$slot" --quick python3 -B "$lab" build "$D/live"
python3 -B "$lab" render "$D/live" "$D/bank" --programs all --cache "$D/cache"
python3 -B "$lab" render "$D/live" "$D/fresh" --programs all --block 511 --fast --fresh
python3 -B "$lab" compare "$D/bank" "$D/fresh"
```

`D` is an existing private parent outside the tree. The stock live pin is
`6196e56e`; `--source` selects a compatible local commit. Default is 48 kHz,
127 frames and one program (index 0). `--fixture` accepts one or several names.
`survey` is a common 120 BPM D-minor phrase, soft repeated note, overlapping
chord and 1 s rest. `survey-tail` extends only that rest to 10 s. `hold`, `arp`,
`legato`, `pedal`, `bend`, `automation`, `sync`, `arrangement`, `dense` and
`silence` isolate different event paths. A dense score requests 32 notes;
actual voice count depends on patch mode. A common register can fall outside
the recommended key range. A quiet result alone does not imply a defect.

Reports contain the actual input schedules, patch identities, 1024-frame PCM
digests, residual-tail flags and measurements. `--keep` retains up to 12 raw
float examples per run, enabling exact first-divergent-frame comparisons.
Cache keys include binary, full consumer revision/tree, lock, build command,
Rust toolchain, fixture and analysis code, platform, meter and parameters.
`--fresh` and `--keep` bypass reuse. Cached timing is historical. Use fresh
comparisons for adoption; output identity excludes elapsed time.

## Results

- [Factory survey](forge-lab-survey-6196.csv) taken at `11b5bf52`: 128 unique
  recipe and stereo hashes, 128/128 identical across 127/511. Both runs fresh.
  All enabled filters were single low-pass, resonance 0–0.47. Tilt Table peaked
  at 0.287 (−10.84 dBTP); no overs. The +12.52 dBFS derivative used a cascade
  at resonance 1. Preserve existing gain. Check edited-patch overload separately.
- 14 pending tails were measured again on the longer rest. All decayed to silence
  and drained. Last frame above −60 dBFS: 1.006–5.376 s after key-up. The first
  140 complete PCM blocks matched the shorter run for each. No truncation proposed.
- `--programs 0,32 --fixture hold arp legato pedal bend automation sync arrangement dense silence --fast`
  matched 20/20 at 127 vs 512. Both sides use the same live adapter and canonical
  control hook. Automation is continuous across partitions; the desktop/VST3 host
  may supply different ramp breakpoints.
- In the initial survey 145,152 guarded callbacks recorded zero allocator calls,
  34 elapsed overruns on the VPS. Worker process CPU includes setup and WAV output;
  callback percentiles are wall time. This dev build uses opt-level 2 on engine
  and DSP. Keep the prior musical performance decision on voice tails.
- Initial full run took 43.15 s; identical local request reused all 128 entries in
  0.194 s without compiling or rendering. Fresh 511-frame run without the loudness
  meter took 18.62 s. Use the controlled pulse-width references for alias analysis;
  spectral bands in this survey include intentional upper harmonics.

## Shared host input

[Portable reference](forge-lab-portable.json) contains eight notes at four rates,
explicit frames, MIDI velocities, expected recipes and raw interleaved LE float32
stereo hashes. Studio compiled-score `7336051e` versus live `6196e56e`: 32/32
matched for programs 0,17,32,64,66,79,97,126. Live blocks 64/127/256/511 in
ascending rate order, score blocks 512. This covers the engine boundary.
Use the existing Plugin ABI fixture for the next host comparison. Compare program,
patch and schedule before PCM. State/route persistence belongs to RE-PORT and PL-STATE.

```sh
python3 -B "$slot" --quick python3 -B "$lab" build "$D/score" --backend score
python3 -B "$lab" render "$D/score" "$D/a" --fixture portable --programs 0,32 --block 512 --fast
python3 -B "$lab" render "$D/live" "$D/b" --fixture portable --programs 0,32 --fast
python3 -B "$lab" compare "$D/a" "$D/b"
```

Windows QA can consume the JSON directly in the existing host fixture. To build
the workers independently in PowerShell, set `$env:CARGO_TARGET_DIR` to a fresh
private target per backend, `$env:CARGO_BUILD_JOBS='4'`, use `python -B` on
`forge_lab.py build` directly and run the same render/compare arguments.

### VST3 host verification

`python3 -B "$slot" --quick python3 -B "$lab" host "$D/host"` temporarily adds
the test-side probe to Plugin `630d955f0d999c67b92d5f5dedbbf86232911b1c`.
Through the in-process COM factory, select via PROGRAM, serialize, terminate,
instantiate, restore, activate and process. Playback supplies tempo, absolute
project sample and PPQ per block. All 32 realtime and 32 offline outputs matched
the Studio reference exactly with zero guarded process allocations. Independent
readback verified 64 distinct rate/program/mode keys. `hashes.csv` SHA-256
`6b8a47f1bd9f6c147e5f8f9a1d5ef7a9961f400d5791181e2d328344d359ce2d`.
This is the Linux ABI test host and a Studio score reference; packaged plug-in
loading, native Studio project binding and external host scheduling are separate.

## Whole-instrument stress and pulse width

At `2412f54c`, run `python3 -B "$slot" --quick python3 -B "$lab" stress "$D/stress"`
and separately `python3 -B "$slot" --quick python3 -B "$lab" osc "$D/osc"`.
Both stage just the probes over `6196e56e`, with `rizz-engine` and `rizz-dsp`
optimized at level 3 in the dev profile. Measurements are Linux VPS observations.

* 128/128 original recipes rendered a 48 kHz broken Dm9 → Bbmaj7–C → D phrase
  with pedal, velocity, bends, cutoff automation and 120→96→120 BPM. Highest
  sample peak 0.31236 (Tilt Table). Sixteen tails continued beyond the score;
  all drained within 229376 extra frames. The additional eight dense factory
  chords peaked at 0.54895. No sample overs in those scored passages.
* Eight program roots × seven fixtures matched 127/511-frame scored PCM in
  56/56 pairs. Derivatives add four-way unison and velocity → table position;
  the dense four-voice limit forces steals. The pedal fixture uses separate IDs.
  478000 guarded calls including extra tail renders, no allocations or invalid
  samples. Tail extensions check drain and finiteness only. Hash of `stress.csv`:
  `e69594b52165bf3127ef97e098e5ecaa4169c51c82276e873f389889e485a849`.
* Edited cascades exceeded ±1 in 2/8 at 0.85 resonance and 8/8 at 1.0.
  Pogo Post derivative peaked at 4.39054 (+12.85 dBFS). Float overs are a risk
  downstream. Show actual output level while editing; retain factory gain.

For held chords with two real oscillators per voice, each test used 512 warmup
frames then 112 guarded callbacks. Twenty distributed cells cover four rates,
1/4/8/16/32 voices and all seven block sizes; width, stack and motion vary by
cell, so compare modes **within** each cell. 15 static hook controls reproduced
stock. All 20 adaptive results exactly matched their selected mode.

| Mode | Median paired p50 thread cost | Thread / wall budget misses per 2240 | Max post-warmup peak |
|---|---:|---:|---:|
| Stock | 1.000× | 224 / 224 | 0.7061 |
| Fixed 2× | 1.892× | 487 / 508 | 0.7405 |
| Fixed 4× | 3.408× | 673 / 677 | 0.7696 |
| Adaptive once at preparation | 1.850× | 564 / 577 | 0.7405 |

**Reject this adaptive rule for live use.** Choosing 4× for extreme width at
≤48 kHz ignores simultaneous notes and unison. Fixed 2× was cheaper there.
The FIR uses 65/129 taps, 16 host frames of lookahead and 64 KiB of stereo
ring samples for 32 slots, plus prepared motion and metadata. This offline
probe knows subsequent width and held pitch. Live seeks, note edges, changes
of quality, latency reporting and state migration would require separate work.
`osc.csv` SHA-256 `6520fe8dc3dd98fd228abe2f8a5e4a39168b6a05736c14cb3be25b8ca57e6e88`.

### Held-note spectra and an offline decision

`python3 -B "$slot" --quick python3 -B "$lab" tone "$D/tone"` renders 25
one-second held A4s with both recipe oscillators, one lane each, the filter and
amplitude envelope. Two 250 ms windows after 500 ms settlement have <1e-8 Hz
inter-window phase drift at 440 Hz. The 8 Hz moving case uses whole-wave
differences; its intended sidebands must not be counted as static residuals.

| PW amount | 1× vs 32× RMS | 2× | 4× | 16× |
|---|---:|---:|---:|---:|
| 0 | 7.15% | 1.08% | 0.001% | <0.001% |
| 0.5 | 24.25% | 9.69% | 3.05% | 0.10% |
| 0.875 | 38.28% | 37.93% | 26.31% | 4.50% |
| 1 | 75.61% | 72.60% | 56.89% | 29.55% |
| 0–1 moving | 36.30% | 27.72% | 19.59% | 7.98% |

These are relative differences including DC, mip choice and FIR response.
32× is a comparator; at the extreme even 16× disagrees sharply. For 0.5,
1×→4× reduced legal magnitude error 18.22→2.14%, phase RMS 35.83→2.85°
on reference harmonics within 40 dB of the strongest, and raised magnitude
centroid 4460→5518 Hz. Peak rose 0.06545→0.08229, RMS 0.01984→0.02040,
largest attack step 0.03352→0.06441 and mean shifted −0.00725→−0.00756.
At 0.875, 2× reduced off-harmonic RMS while **worsening** legal magnitude error
33.92→38.04%. A blanket offline switch would also change neutral playback.
Keep historical renders at stock; limit further listening to opt-in comparisons.
`spectra.json` SHA-256 `da1b7c0112d4b5f0f9a858a14e9d107fdd6cfa30cfc04d711b99b37b7a805d25`.

### Cross-check against actual audio and callback limits

`python3 -B "$lab" screen "$D" "$D/screen.json"` replays the retained first
`tone02`, `osc01`, `stress01` and `voice01` runs. It pins the input reports,
source and build identities, 25 raw oscillator streams and 16 unmodified legato
WAVs. A changed tone, build, voice manifest, WAV or stress row was rejected in
five independent substitution controls. Report digest:
`18e8bedc4120491dbc9c4811133e4609c5c7056bf21b87ad7db295dfea2ea7d5`.

- Only neutral and moderate width met the exploratory <1% 16×/32× agreement
  test. Moderate 4× raised AC RMS 0.23 dB but peak 1.99 dB. At extreme width
  the differences reached +5.32 dB AC RMS and +3.57 dB peak. All channels of
  the undetuned mono control matched; inter-window A4 drift was below 1e-8
  cents. This phase check is local to the coherent carrier.
- In the existing VPS timings p99 thread cost exceeded the callback budget
  in 2/20 stock cells, 5/20 fixed 2×, 6/20 fixed 4× and 6/20 adaptive. Every
  crossing involved 16 or 32 voices. These are historical timing cells.
- Compared with the same four-way velocity-modulated roots, the cascade edit
  raised median peak/RMS by 12.08/7.01 dB at 0.85 and 24.42/20.34 dB at 1.0.
  The maximum setting produced 8 to 122243 channel samples above full scale.
  The range argues for displaying actual output level and duration of overload.
- Filter each full legato take with a fourth-order 6 kHz high-pass, then
  measure energy over the union of 3 ms post-retarget windows. The ramp reduced
  this energy by 28.41–32.46 dB in five factory programs, 5.32 dB in Slalom,
  and 32.51 dB on the interrupted return. The unchanged control measured 0 dB
  difference. Whole-take loudness moved at most 0.01 LU. Compare Slalom with
  Mud Skipper before generalizing: the window includes intended harmonics.
  No experimental processing is enabled in either consumer.

### Kite String — touch versus chord placement (LX-FLOOR-86)

`python3 -B ../nl1/docs/next-level/build_slot.py --quick python3 -B crates/rizz-engine/examples/forge_lab_floor.py /dev/shm/forge-lab-6196/phrase04 /dev/shm/forge-lab-6196/floor02`
uses the `6196e56e` phrase worker. Supply a fresh output directory.
Use `lead.mid` with Prism or Lift and `bed.mid` or `open.mid` with Breath.
Align both tracks at bar one, 100 BPM; use unity gains and zero pressure.
The 33-note lead quotes a rising fifth in two registers over six rolled
chords. Bar seven is for release. A is Prism with the written chords in
each player comparison; B changes only touch, only voicing, or both.

For each note, compare stereo power in the first six harmonic bands of the
lead key in each stem 20–180 ms after onset. Earlier releases remain. This
measures competing energy, not perceived audibility. On the 22 quiet notes,
Lift raised the ratio every time (median +1.12 dB, minimum +0.83); the six
accents changed by less than 0.04 dB. Median broadband change was +1.05 dB:
most of the difference is dynamics rather than frequency separation.

Score-only octave search initially introduced a G4 unison in bar two,
costing 12.69 dB on the accent. Excluding new accent unisons restored its
exact original ratio. Seven other octave moves remained. They helped only
7/22 quiet notes by over 0.01 dB; adding Lift helped 19/22 but still lost
2.31 dB on the worst note. Keep the written chords with Lift as the first
listening choice. The closing bars were available to the search and are
not an independent generalization test.

Four stems matched exactly at 127/511 frames with balanced gates, silent
ends, 31,716 guarded callbacks, no allocations and four elapsed overruns in
the corrected run. Maximum raw mix −17.46 dBTP; mono loss below 0.003 dB.
`python3 -B crates/rizz-engine/examples/forge_floor_midi.py` and
`OPENBLAS_NUM_THREADS=1 python3 -B crates/rizz-engine/examples/forge_floor_bands.py`
passed the MIDI and frequency controls. Native host and listening checks
remain separate.

### Prism Lift — a softer pickup

`lab/prism-lift.patch.json` keeps Prism's three moving routes. Its Felt
Tooth layer adds `0.125 × (1 − velocity/127)²` at the oscillator level,
using velocity as both source and via. Play the quiet low D and the high G
in the four-bar answer at 120 BPM. The final bar is for the release.

`python3 -B ../nl1/docs/next-level/build_slot.py --quick python3 -B crates/rizz-engine/examples/forge_lab_shape.py /dev/shm/forge-lab-6196/phrase04 /dev/shm/forge-lab-6196/shape02`
used the phrase worker from `6196e56e`. Supply a fresh output directory.
Compare raw and fixed-gain versions with `Listen.html`; the original and
Lift measured −19.99 and −20.01 LUFS matched. The linear control adds
`0.125 × (1 − velocity/127)` instead. Across D2–D5, held RMS at velocity
24 rose 1.42–1.46 dB for Lift. At 115, the linear control raised RMS by
0.217–0.224 dB versus 0.021–0.022 dB for Lift. All four maximum accents
were sample-identical. Energy rose at every sampled velocity (12 levels).

168 renders, 190,368 guarded callbacks, zero allocations and 66 elapsed
overruns on this Linux run. All 12 phrase pairs matched at 127/511 frames
across 44.1/48/88.2/96 kHz. This is an optional stock-engine recipe.

### Prism — a second answer on accents

Run `phrase-build "$D/phrase01"` via the quick slot, then `prism "$D/phrase01" "$D/prism01"`
with the same Lab CLI. Start `Listen.html` on phrase B. A uses the same initial
patch with all three routes removed. Try the single soft note and accent from
0.25 s, where the second oscillator opens; compare with matched A before using raw.
All three pairs retain 48 kHz float originals and fixed-gain matched PCM24.

On `6196e56e`, at velocities 36/115 the opening centroid was 454/454 Hz,
then 591/1133 Hz at 310–450 ms; on the accent the no-route control stayed at
460 Hz. Relative RMS difference from the no-route render grew from 5.10% to
13.23%. Removing level, frame and cutoff routes individually changed the accent
by 7.44%, 13.55% and 11.61% relative to the complete version. This is mainly
timbral: the ten-second phrase retained a strong center (correlation 0.9981,
side RMS 0.00094, mono loss 0.0042 dB and low-pass mono loss 0.0024 dB).
Raw peak −19.26 dBTP. Both matched phrases measured −20 LUFS.

Nine fresh recipe bindings at different partitions matched exactly: six at
48 kHz (127/511) and the phrase at 44.1/88.2/96 kHz (64/256). All 24 runs
drained; 66,500 guarded callbacks. 149 elapsed overruns, 141 at 96 kHz/64.
This is a VPS diagnostic including the guard; no host-state or listening claim.
Local `results.json` SHA256 `1ae2640a47a98bb68a94788b722df8b052a51d96a174d77d16a8610770b9923a`.

`forge_lab_phase.py COLORS NEW.json` found 52 negative bass windows, all on
Estuary Glass, worst 7.89 dB loss at 89–446 ms. None of 1,815 full-band windows
were negative. `forge_lab_fold.py TONE02 NEW.json` recovered injected H55/81/109
folds at 23800/12360/40 Hz. The 54-legal-harmonic floor was −252.94 dBc.
Extreme-width off-grid energy fell from −21.88 to −51.07 dBc at 4× while
neutral went from −67.43 to −45.10. In-band lookalikes and legal-bin folding
prevent equating these changes with measured alias improvement.

### Estuary Center and Touch

Build a new `phrase-build` worker (tempo-aware version, still using the archived stock
engine). `python3 -B crates/rizz-engine/examples/forge_lab_bass.py WORKER COLORS OUT`
requires the original private `colors/raw` set. The 84 BPM replay must null against
the raw float performance before any trials. The initial 13 variants all missed at
least one requirement. Of 21 edits in the expanded sweep, the winner changed
only `osc1.blend` to 0.22 and `osc2.spread` to 0.96. The supplementary
`crates/rizz-engine/examples/lab/estuary-center.patch.json` is that exact v1 recipe.

| Performance | Worst 20–120 Hz mono loss, original → Center | Negative windows |
|---|---|---|
| Original | 7.89 → 0.56 dB | 52 → 0 of 138 |
| One octave down | 4.44 → 0.57 dB | 19 → 0 |
| Five semitones down | 5.59 → 0.95 dB | 33 → 0 |
| Five semitones up | 2.96 → 0.58 dB | 0 → 0 |

Only the original register informed selection. Minimum bass correlation rose from
−0.684 to +0.759. The side/stereo RMS ratio above 600 Hz retained 93.8% of
its original value. Narrowing OSC1 spread to 0.25 alone kept only 50.8%.
The selected patch repeated identically at 127/511 frames. Stereo and mono
comparisons separately matched to −20.00 LUFS. Judge the tradeoff in stereo first.

`touch WORKER OUT` on the main Lab CLI runs 43 guarded renders. A minor riff:
envelope curves, mono reset versus legato envelope, legato glide and driven ladder.
All eight matched tracks are within 0.1 LU of target; drive A needed one further
constant-gain calculation from the original. Companion probes:

- Attack controls 0.27 / 0.50 / 0.73 reached 65 / 44 / 25% of sustained RMS
  in the 75–100 ms bin. Coarse 10–90 durations tied at 150 ms. Changing envelope
  retrigger alone in legato voice mode was an exact null; use mono to hear it.
- At frame 36000, the glide example reduced the coincident step from 0.01006 to
  0.00544. At frame 18000 it barely changed. Neither warrants automatic correction.
- Filter drive, low-pass versus ladder and resonance interact. At resonance 0.80,
  adding 14.4 dB drive moved the low-pass peak 0.0524→0.1603 and ladder
  0.0133→0.0698. The 43 runs had zero sample overs and two elapsed misses in
  36,146 callbacks. In the simpler unfiltered 32-voice chord at 64 frames, tripling
  the unison count raised median wall cost from 123 to 288 µs. Ten 64/256
  partition pairs matched. These are short guarded VPS measurements only.
- The level LFO produced symmetric sidebands at the requested 4/32/80 Hz offsets
  from A4, at −16.55/−19.50/−25.11 dBc. The route's 5 ms smoother restarts
  on each target change. Its attenuation matters when designing rapid motion.

For live note ownership, stage `lab/voice_edges.rs` as `crates/rizz-engine/tests/voice_edges.rs`
in a temporary archive of `b2d7f21d4bb81731b7752a34169112737673a508` and run
`cargo test --offline --locked -p rizz-engine --test voice_edges -- --test-threads=1`.
This covers same-ID sustain across channels, panic during steal and interrupted
cutoff with independent late-voice state.

### Fixed-rate motion and clock compatibility

Run `forge_lab_focus.py WORKER OUT` with the tempo-aware phrase worker. For
a held note and a continuously moving sine target the matrix repeatedly
interpolates 1/n of the remaining distance (n = 240 at 48 kHz). The recipe
uses the magnitude and argument of `n − (n−1) exp(−jω)` as a depth multiplier
and phase lead. The saved 48 kHz setting is reused at the other three rates.
This is a patch design for one calibrated sine frequency, never a blanket
change for automation, stepped waveforms, clipped targets or existing patches.

At 48 kHz, 4/32/80 Hz amplitude errors were −0.068/−3.024/−8.627 dB relative
to the intended 0.15 sideband/carrier ratio and phase lag was 7.13/44.97/67.96°.
The compensated upper sideband measured within 0.016 dB and 0.18° across the
twelve cases. The 80 Hz phrase changed from −19.75 to −17.38 dBTP before
matching. The attack changes too: this comparison is not a transparent fix.

LX-GRID-13: `clock` now checks Plugin `44b09733` history as well as local
legacy vs corrected transitions. **Historical gate failed on this Linux build.**
The 64-frame PPQ gap and uninterrupted controls both produced `3694b8e65d2b4125`
instead of `c0bb2db72299d9c5`. An archived VST3 test with observation-only PCM
logging reproduced the same failed assertion; all 640 channel words for each
control matched the local Lab. Restart and seek also missed historical hashes.
Default/optimized and legacy/corrected samples agreed in all four cases, onset
17. Six alternating pairs × 32 replays gave corrected/legacy median paired p50
thread ratios 1.1353 (gap), 1.1372 (continuous), 1.1344 (restart), 1.1279 (seek).
7,680 measured short callbacks, zero CPU deadline misses, two elapsed misses. The
retained observations were replayed to check summary generation and historical
refusal. Retain legacy handling and original hashes pending first divergent
sample and generated table comparison on a passing system.

### Reedlight: pressure after the attack

`forge_lab_reed.py WORKER OUT` uses the phrase worker built with the pressure
hook. A held chord has its own dynamic arc, even at fixed note velocities.
Pressure opens the low pass and raises the second stack; velocity also scales
its wavetable motion. The formant layer uses a static vowel. The second A/B
pair compares vowel endpoints; vowel is not a v1 matrix destination.

The channel-pressure performance first diverged at frame 12002 (48 kHz),
after the first 250 ms were identical. The first sustained chord's 200 ms
power centroid rose from 229 to 358 Hz; integrated loudness changed by
0.56 LU. Independently omitting cutoff, level and frame motion changed
relative RMS by 34.73%, 12.73% and 11.97%. Zero-pressure, ordinary playback
and pressure with those routes removed matched. All nine inversion/register
pairs repeated exactly in fresh processes at 127 and 511 frames. The 28 takes
had at most 0.0124 dB whole-take mono loss, no pending tails and nine elapsed
misses across 43,056 guarded callbacks. This is a sample-accurate offline
pressure lane, not a physical controller test.

### Low Tide: playing two pressure instruments together

Build the `phrase-build` worker with gate counts. Run each of
`forge_lab_crosswind.py`, `forge_lab_breath.py` and `forge_lab_tide.py`
with `WORKER NEW_OUTPUT_DIRECTORY` under the quick slot. The three original
patches, scores, gain values, pressure knots and unprocessed stems are
recoverable from the trio study. The worker logs starts/retargets/releases
inside the allocation guard. No physical controller is needed for this study.

- **Crosswind** starts centered. Pressure opens the detuned stack after the
  strike. Compared with Reedlight, median side/stereo RMS above 600 Hz on
  the first plateau rose from 0.229 to 0.524. Worst gated 20–120 Hz mono
  loss remained below 0.007 dB. At 75/120/160 BPM the first nonzero pressure
  difference followed the offbeat by 1–3 samples. All 48 renders had exactly
  12 starts and 12 releases, no retargets; all 16 pressed 127/511 pairs matched.
- **Breath** uses a short ENV3 release to stop pressure from reshaping a
  previous chord's long ENV1 tail. Both arms use identical unscaled frame
  motion while held. The new accent changed the previous chord by 56.28%
  relative RMS at 1.3125–1.96875 s in the unmasked version. With ENV3 the
  old chord matched its unpressed control exactly, while the held second
  chord retained the original pressure response. This is an optional recipe.
  In the companion 24 attack cells, first nonzero equaled scheduled onset
  and 127/511 PCM matched at all four rates. Width between 10 and 90% of
  initial 100 ms energy varied by at most 0.03125 ms within each note/velocity.
- **Low Tide**: Prism bass, Breath chords, Crosswind lead. Six bars, 100 BPM,
  18 s including tails. A is unpressed, B adds gestures to the two upper parts.
  Five distinct stems repeated exactly in fresh workers. First change frame
  21603. B raw −30.78 LUFS / −19.35 dBTP; mono loss 0.0043 dB. Constant-gain
  copies measured −19.99 and −19.98 LUFS. All three studies together: 114
  renders, 247,165 guarded callbacks, zero allocations, 291 elapsed misses.
  These are offline VPS observations, not a DAW deadline guarantee.

`M` in the listening player crossfades stereo to `(L+R)/2` over 6 ms. ABX
reveal retains the monitor level and selected audio. Run `node --test
crates/rizz-engine/examples/forge_lab_listen.test.mjs` for the two mock checks.

### Low Tide: pressure delivery and compatibility

`forge_lab_stems.py` binds the reference report, patch, sequence, pressure
lane, WAV, binary, lockfile, tree, toolchain and observer. From the examples
directory under the serialized quick slot, use `forge_lab_stems.build_studio`
with a fresh output Path and `forge_lab_build.build(plugin_path,
source=forge_lab_stems.PINS['plugin'], phrase=True)`. Then run
`python3 -B forge_lab_stems.py TIDE STUDIO PLUGIN OUT` with the original
Tide output, or pass `--report-sha` for a newly measured reference.

At 48 kHz, 127/511 frames: Studio `ac6dc72d` matched all six unpressed
comparisons. Its recipe loader understands pressure but the stock score
engine has no performance hook. A temporary pressure-only overlay on that
archive matched 10/10 including both pressed parts. The Plugin `21e6bbcc`
score engine matched 10/10 without the overlay. Stereo words, gate counts
and pending-tail status matched; 110,435 guarded callbacks, zero allocations,
70 wall-clock overruns. Replacing each of the four input types was rejected.
Parity report SHA-256 `0b85bd1ef9060548e9cb877cd420767049866c0594ee15a384d490c4b90867be`.

Stage `lab/pressure_edges.rs` and `lab/breath.patch.json` under
`crates/rizz-engine/tests` in an archive of `21e6bbcc`. Run `cargo test
--offline --locked -p rizz-engine --test pressure_edges -- --nocapture
--test-threads=1` in the quick slot. Three tests passed:

* `ControlHook` interpolates within a block. Three turning points alone
  leave the pressure lane flat between blocks: first disagreement frame
  4097, stereo difference RMS 23.53–23.61% relative to the intended take.
  Sending each block's last value **and** the in-block turning points
  reproduced the triangular lane and identical PCM at all seven block sizes.
  A sequencer can do this with a known curve. Live input has no lookahead.
* Two 16-note chords 50 ms apart (release to next strike) stole 16 releasing
  voices at limit 16 and none at 32; with minimum release neither stole any.
  Last nonzero tail indices 59,975 and 46, respectively. Both drained.
* Chasing a held four-note chord twice matched after the 48-frame reset
  transition. Seeking to the exact off produced no additional starts.

These exercise engine hooks. Native Studio reopen, VST3 event delivery and
physical controllers require their own evidence.

Stage `pressure_carry.rs` the same way and substitute `--test pressure_carry`.
Four guarded live-engine tests passed. At frame 127 a lone endpoint ramps
from the carried value at −1; anchoring frame 126 first produces a step.
For coincident points, the first sets the approaching ramp, the last sets
arrival and carry. A retrigger and a processing reset both preserve the
pressure parameter. The reset retires notes and the other instance remains
independent. This distinction matters for release-sensitive instruments.

### Ripple and Rebound

Under the quick slot run `forge_lab_ripple.py WORKER TIDE NEW_OUT` and
`forge_lab_rebound.py WORKER NEW_OUT`. Ripple exactly reproduced the original
pressed chord stem and mix before varying timing and velocity separately.
19/19 partition pairs matched. The four-note rolls spread strikes by
16.25–31.875 ms and releases by 26.25–40 ms, retaining each chord's velocity
sum. Median time to half the first 120 ms of chord energy moved 71.66→79.43
ms. With steady pressure, velocity 16→24 gained 3.53 dB with a 1.23% residual
after RMS matching; 120→127 gained 0.50 dB with 0.73% residual. Matched trio
−19.98/−20.01 LUFS. Timing changes also change oscillator seeds.

On Rebound's moving bass, none of 12 single stages and four of 12 cascades
exceeded unity. Resonance .97 at drive .16 peaked at 2.281 on A2, frame
51,217; raising drive to .40 *reduced* this take's peak to 2.190. The .16
passage exceeded unity in 36,327 channel samples, yet every note's last 5 ms
before the following strike was silent. Simulated delivery clipping left a
25.56% difference after RMS normalization. All 24 partition pairs matched.
Audition copies use a fixed monitor trim with −20 LUFS matched alternatives;
the original float files under `float-measurements` are measurement inputs.
Together: 107,630 guarded callbacks, 138 elapsed overruns, zero allocations.

### Arcwire and Low Tide call and response

`forge_lab_arcwire.py WORKER STUDIO/studio NEW_OUT` compares the complete
`lab/arcwire.patch.json` with its two fast strike routes alone. ENV3 shapes
the initial frame and cutoff. ENV2 opens the stereo glass layer over 360 ms;
velocity steers both events without requiring pressure. On A2 at velocity
113 the relative waveform difference from the strike control grew from
5.21% (first 40 ms) to 71.76% (320–400 ms). Isolated tails ended after
16,551 frames and mono loss was below 0.04 dB in both registers. The two
arms in each register matched across Lab 127/511 and stock Studio 127.
20,400 guarded callbacks, no allocations or elapsed overruns. Three consumer
schemas accepted the recipe.

`forge_lab_duet.py WORKER TIDE NEW_OUT` retains all surviving note timings
and releases while changing the chord voicing. With one, two, three and four
notes respectively, mix peak was 0.0765, 0.0896, 0.1015 and 0.1078. Alternating
lower and upper responses peaked at 0.0945 with 0.0021 dB whole-take bass
mono loss. Original and alternate matched at −19.98 and −20.01 LUFS. Four
partition pairs matched; 33,980 guarded callbacks, zero allocations, 25
elapsed overruns.

### Playing and placement studies

Run these examples under the quick build slot, with a fresh final directory:

* `forge_lab_playing.py WORKER TIDE OUT`: A1 Prism, a Breath chord change and
  a Low Tide pickup. 11/11 WAV pairs matched at 127/511, 31,152 guarded calls,
  no allocations, eight elapsed overruns. In mono, the 5th to 95th percentile
  amplitude span of the isolated fundamental grew from 1.20 dB (stock or
  unison without detune) to 11.31 dB detuned and 23.09 dB spread. Scatter
  reversed the apparent pitch slope from +2.57 to −3.19 cents. This is
  phase movement of a composite; keep the centered stock bass. Entering the
  Crosswind pickup 45 ms early instead of on the bass increased its first
  80 ms lead/bass ratio from 7.12 to 11.09 dB at 250–3000 Hz. No inference
  of perceived masking. At equal duration, Breath release curves .25/.5/.75
  moved half the release energy to 176/257/355 ms, changing the old chord's
  level under the first 100 ms of the next from −7.79 to −3.81 dB relative.
* `forge_lab_shade.py WORKER OUT`: on A5, disabling frame movement kept the
  ±1 Hz sidebands of the first eight harmonics close (−17.80 → −17.96 dBc);
  disabling cutoff motion reduced them to −42.73 dBc. On A2 the frame-only
  variant was closer. The level route remains in every variant. Straight vs
  late bass answers under Breath peaked at .106/.110 over the pickup attacks.
  24,948 guarded calls, no allocations, ten elapsed overruns.
* [Lantern Sound](lantern-sound.md) uses seven stock parts. With the extracted
  project as `PROJECT`, `forge_lab_stage.py PROJECT OUT` reconstructed the
  float mix exactly. A wider balance raised the >600 Hz side/stereo RMS ratio
  .110 → .133 in the climax, bass mono loss .0003 → .0022 dB. Haze sounds
  928 ms after its last off, leaving 1,738 ms of actual silence.
* `forge_lab_kick.py SONG_WORKER PROJECT OUT` uses the original duration-extended
  worker. All five G1 coincidences among 73 attacks lost 3.74–3.82 dB against
  incoherent addition over the first 100 ms below 140 Hz. A 15-position sweep
  on the first selected a body onset at tick 8 instead of 12. Moving only
  those five bodies 2.5 ms earlier reduced worst loss to .71 dB including
  four held-out hits. Click stays on the beat. Peak −5.12 dBTP, −18.19 LUFS.
  Audition the trial at 2.4 and 3.6 seconds in the 9.6-second comparison.

### Lantern Sound: phrasing and simultaneous load

`forge_lab_chime.py SONG_WORKER PROJECT OUT` changed just the 15 Beacon
attacks within one semitone of the lead, beginning up to 60 ms ahead of or
during it. Around the lead fundamental (±7%, first 100 ms) median Beacon to
Arcwire energy was −10.37 dB, −13.63 with lower velocity and −73.31 when
raised an octave. The octave moves the fundamental outside that window by
design; harmonics can still overlap. Both retained −5.54 dBTP, with zero
elapsed overruns in 14,880 guarded calls. Keep both for listening.

Run `forge_lab_build.py NEW_WORKER 6196e56ed10f8f8e0c94943e51b98c876b12ab3f lantern-load`,
then `NEW_WORKER/forge_lab SCORE BLOCK RAW` (each command under the quick
slot; `RAW` contains the seven pre-gain WAVs from the stock individual
render). Both sizes matched every raw stereo sample. The probe times seven
serial node calls at the same musical position, including allocation guards,
then ranks their per-block sums. No allocations or invalid samples across
261,618 calls. Linux elapsed observations at 48 kHz:

| Frames | Blocks | Sum p50/p95/p99 ms | Past deadline | Haze p50 ms |
|---|---:|---|---:|---:|
| 127 | 29,934 | 0.644 / 1.064 / 1.276 | 23 | 0.373 |
| 511 | 7,440 | 2.601 / 4.474 / 5.892 | 9 | 1.494 |

Haze costs the most at both sizes. Bars 24–27 gave the highest median times
at 127. The probe excludes mixing, host and device scheduling. Elapsed
overruns include descheduling and do not establish audio-device xruns.

### Rehearsal edits and release history

`forge_lab_playing.py WORKER TIDE OUT --registers` extended the Prism control
to A2/A3. 10/10 partition pairs matched (28,320 guarded calls, no elapsed
misses or allocations). Centered/stacked unison spans were 1.40 dB at both
pitches; spread with detune reached 23.61/22.64 dB, with mono losses of
2.82/2.81 dB. `forge_lab_swell.py SONG_WORKER PROJECT OUT` advanced Haze
offs by one sixteenth before bars 5, 13, 19, 23 and 29. The last 100 ms
of the old chord fell by 2.65–9.71 dB. Every next chord matched exactly
between 1 and 2 s in, as did the full final chord. Trial only.

`forge_lab_clip.py WORKER PROJECT OUT` extracts bars 23–26 without cutting
any held notes. Keel and Thump match from cold. One bar of preroll restored
Beacon, but Haze, Arcwire, Brush and Fleck still differed. A new sequence
does not carry the full performance's phase and voice history.

For an exact editable excerpt use `lab --bars 23:26 Stems Lanterns.rizz`
in the extracted folder. FIRST:LAST is inclusive, one-based. This references
the full WAVs at sample 2,534,400, keeping every track separately editable.
`lab --verify` checked all seven media references and `rizzdaw-cli validate`
passed. `rizzdaw-cli render Lanterns.rizz out.wav --block 127 --rate 48000`
matched all 460,800 stereo frames of the full project's block-511 render.
Five invalid ranges and an existing target were rejected.

### Pedal and event overflow

On `21e6bbcc`, install `lab/pressure_hold.rs` and `lab/breath.patch.json` in
`crates/rizz-engine/tests`. `cargo test --offline --locked -p rizz-engine
--test pressure_hold -- --nocapture --test-threads=1` passed both guarded
cases. Pedal-up retires the sustained note; pressure persists independently.

On a disposable `e9de5f80` archive append `lab/event_limit.rs` to
`plugins/forge-vst3/src/tests.rs`. From that plugin run `cargo test --offline
--locked --lib lab_ -- --nocapture --test-threads=1`. Both regressions failed:
0 vs .057935413 tail peak on lists of 256 vs 257, plus a held pedal chord.
Apply `lab/event_limit.diff` at repository root and repeat: 2/2 passed,
0 vs 0, retrigger recovered and the additional `audio_callback_performs_no_heap`
test passed. Overflow reserves one slot for a final-frame panic under stable
ordering. This can silence unrelated notes on oversized lists, even if the
suffix is irrelevant. Trial only; Plugin owns host policy and adoption.

### Driven-chord negative control

`forge_lab_damp.py WORKER OUT` is an intentionally excessive edited cascade.
Audition **matched copies only**; the raw float cases exceed full scale.
At resonance 0.97 the best constrained sweep halved over-range channel samples
(215963 → 108167) while retaining the opening 10 ms RMS within 0.17 dB.
Peak remained 5.68 and increased in two of three held-out registers. Reducing
resonance to 0.30 gave 0.70–0.77 peaks in four registers at the expense of
23.8 dB of initial energy. Reject both as automatic protection. Use actual
output metering and deliberate gain staging; do not rewrite factory presets.

### Additional host arithmetic

PL-GRID-25 provided passing words in `ec05bd0a`. Call
`forge_lab_clock.compare_passing(Path('dev-legacy.json'))` on each stored
LX-GRID-13 observation. It checks the reference SHA, table fingerprints,
local FNV, matrix size and onset before comparing planar f32 words. In four
captures (dev and opt2, legacy and corrected) the 48 kHz all-valid and gap
cases have 105/320 changed frames; restart 157/384, seek 96/256. In each,
both channels first differ at frame 69 (`3ba4573b` vs `3ba4573c`). The
largest absolute difference was 1.12e−8. The mismatch also occurs with a
continuous valid transport. Preserve the historical pins.

`python3 -B "$slot" --quick python3 -B "$lab" clock "$D/grid2"`: two tests passed.
At 44.1 kHz, multiplying frame 106 by a precomputed PPQ increment also yields
onset 367 in the earlier trial. Accepting exact round-trips through four host
conversions restored onset 368 and identical PCM and cutoff for 0/95/106.
Eight other traces remained unchanged, including a tempo-only update followed
by a valid anchor before the next render. Musical changed frames 0 / 207031.
This checks immediate recovery; a gap spanning actual playback and historical
session policy still need coverage. The experimental clock stays isolated.

## Private listening

### Factory legato

`python3 -B "$slot" --quick python3 -B "$lab" voice "$D/voice"` projects
only `2c23f901`'s voice delta onto `6196e56e`. Each of the six legato presets
changes 141 frames, all inside the three 1 ms gain transitions. A Long Chute
derivative adds velocity → position and interrupts the ramp after 19 frames,
returning 17 frames later: 130 changed frames inside the allowed windows.
Poly control Wobble 1/8T is unchanged. Largest single-sample steps at note
changes (not maximum step across the whole sound):

| Program | Stock | Ramp |
|---|---:|---:|
| Long Chute | .04005 | .00076 |
| Lip Slide | .05838 | .00118 |
| Mud Skipper | .07451 | .00158 |
| Ice Ramp | .04737 | .00098 |
| Old Radio | .04150 | .00086 |
| Slalom | .04351 | .00093 |
| Interrupted derivative | .04324 | .00087 |

16/16 render pairs matched at 127 and 511 frames. 24192 guarded 127-frame
callbacks including short final blocks, zero allocations. Median CPU per
worker process including binding and file output was 88.83 vs 93.60 ms on
one VPS pass. Do not infer a callback regression or improvement from that.
The private workbench contains eight matched/raw pairs, loops and ABX.
Compare 0.50–0.85 s and 1.10–1.50 s before choosing an articulation.
This Class C trial remains isolated pending listening and paired callback cost.

### Preset exploration

`python3 -B "$lab" gallery "$D/live" "$D/FactoryRoom"` checks all 128 original
PCM hashes before producing 48 kHz PCM24 listening copies. A shared loudness
target respects the most transient preset's peak margin. An 80 ms fade is applied
only at preview end. Measured −24.36 to −24.18 LUFS, true peak at most −3 dBTP.
Extract the folder intact. `Explore.html` provides bank filtering, search, repeat,
favorites, notes and local JSON export. Keep named previews separate from ABX trials.

`python3 -B "$lab" listen pairs.json review.html` embeds 48 kHz stereo originals
and optional fixed-gain copies. Keep both the HTML and source WAVs private.
Use relative paths under the manifest directory:

```json
{"pairs":[{"study":"Timing","name":"Bass","a":"original.wav","b":"trial.wav","matched_a":"level/a.wav","matched_b":"level/b.wav","metrics":{"bpm":120}}]}
```

Start at low volume. Choose a passage, compare A/B or identify X, and export
the review JSON before moving the file. Browser local storage may be restricted
for local files. The source WAVs remain separate. Run `python3 -B "$slot" --quick
python3 -B "$lab" clock "$D/clock"` for the isolated three-way timing study.

## Clock study · initial correction

At tick 16 and 44.1 kHz the edge is at 367.5 frames. Subtracting the sample-95
PPQ anchor in `deafaa25` gave 272.49999999999994 relative frames and opened
one frame early. The new `lab/segment_grid.rs` overlay recovers integer frame
origins only on exact host PPQ round trips. It updates a cached modulation grid
when the tempo or anchor changes. The host's note seed and PPQ fields stay intact.

The paired test at `84a4d662` restored identical PCM and cutoff fingerprints,
onset 368 at both origins. Seven other trial traces stayed exact. Signed,
shifted and fractional grid test passed. Slow-tempo onset remains at 24,000
instead of 48,000. In the musical control the steady 120 BPM render was identical;
the 120→60→120 riff differed from stock in 207,031 frames from 96,000. Corrected
and previous experimental riff audio matched exactly. Fixed-gain A/B: −19.99 and
−20.00 LUFS. **Keep isolated**: verify additional PPQ conversion conventions,
position loss/reacquisition, host recall and paired callback cost. A corrected
edge does not establish a listening preference or authorize changing saved sound.

## Pulse-width triage

`python3 -B "$lab" motion "$D/frames" "$D/motion.json"` reuses the four
`*-source.f32` recipe frames from `forge_pulse_frames.rs`, their independent
static integration oracle, and the existing 16-frame FIR. It evaluates one
coherent 137-bin carrier in 8192 samples, two motion speeds and two width spans
plus static controls. Reference convergence is the difference between 128×
and 256× projected spectra in the time domain. All eight static cases also
compare the 256× projection with direct harmonic integration.

In the 16 moving cases, the 4× model beat 2× and 2× beat direct sampling on
unit-energy waveform error. The worst 128×/256× reference gap was 0.0404%.
The largest modeled peak rose from 1.685 to 1.933. This is a full-band source
model, not a comparison against the consumer mipmaps. Residual includes FIR
ripple and altered legal harmonics. Next measure the actual oscillator and
whole-node cost before deciding whether a latency-bearing option is worthwhile.
