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

## Private listening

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
