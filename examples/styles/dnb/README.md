# Glass Viaduct · drum & bass / jungle

**174 BPM · D minor · 20 bars.** The first four bars pair a high Silk chord
with a skipping hat. When the pad disappears, listen for a bright rasp that
softens on the next bar. Each bar has a fresh attack at the same pitch as
its partner, followed by a short rest.

| Bars | Section | What to edit |
| --- | --- | --- |
| 1–4 | Intro | Change the `pad` triads or the panned hat replies. |
| 5–12 | Drop | Count the second kick on the **and of three**. The snare answers on two and four. |
| 13–16 | Roller | Pull down `perc` to hear how the pitched fills interlock with the ghost snares. |
| 17–20 | Break | The pad returns against the exposed backbeat. |

The four synthesized v2 racks rework the engine's `breaks` rhythm. The main
kick stays straight on steps 0 and 10; softer pickups land in bars two and
four of its loop. The hats keep the rack's 25 swing setting. All sounds are
generated from the editable grids, notes and built-in instruments.

`bass` starts from **Twin Tunnels** with two detuned copies of Basic. The
global transport sine moves `osc1.pos` from 0.08 to 0.56, crossing the saw
at 0.5. `1/1` at normalized fine 0 means half speed: one cycle every two bars
(0.3625 Hz at 174 BPM). Keep the motion on position when changing the
filter. Reducing slot 1 depth narrows the contrast. The centered **Floor
Pillow** sub stays on the sine end of Basic. Both mono voices take the last
note of each generated triad, so the sub plays A1, C2 and D2, two octaves
below the Reese. Keep their progressions and section rotations together.

## Generate and listen

From the repository root, set `CLI` to the executable path and use a **new**
output directory. On a build listing `dnb` in `style list`, create an
editable starter with `rizzdaw-cli new-song --style dnb --key Dm --bars 20
--seed 7 --out Glass`. For a reproducible directory build use:

```sh
python3 -B examples/styles/dnb/test_dnb.py -v
"$CLI" style --check examples/styles/dnb
"$CLI" style --generate examples/styles/dnb --seed 7 > plan.json
python3 -B examples/styles/generate.py "$CLI" examples/styles/dnb Viaduct --seed 7
cp Viaduct/Song.rizz.json Viaduct/Song.rizz
"$CLI" render Viaduct/Song.rizz Viaduct/mix.wav --range 20
"$CLI" listen Viaduct/Song.rizz --range 1:20 > Viaduct/master.json
"$CLI" listen Viaduct/Song.rizz --range 5:12 > Viaduct/drop.json
"$CLI" listen Viaduct/Song.rizz --range 5:12 --track bass > Viaduct/bass.json
```

Keep the byte-identical `.rizz` copy beside the generated media. Repeat seed
7 in a fresh folder to compare the plan and rendered audio; seed 8 exchanges
the two four-bar halves of the Drop. The offline tests need `jsonschema`.

**Listening targets:** check `summary` for
−11 to −7 integrated LUFS, estimated true peak ≤ −1 dBTP and zero clipped
samples. Check both the arrangement and the Drop; the quieter bookends can
lower the whole-song reading. Adjust limiter drive after listening.

**Movement check:** in the `bass` post-fader report, compare the middle
30% of each bar. Use the median of `mid_dbfs − low_mid_dbfs` (500–2000 Hz
relative to 120–500 Hz) over those frames. Use absolute `at_sample` times:
bar `b` starts at `(b−1) × 240 × sample_rate_hz / grid_bpm`. Expect more
midrange in bars 5, 7, 9 and 11 than in their following same-note bars.
As a control, generate a second copy from a temporary pack with only the
`bass` route depth set to zero. Compare the four paired differences against
that control. Keep detune, seed and ducking identical. This slow movement
spans eight beats; a per-beat wobble estimate cannot establish it.

### Directory verification · seed 7

On Linux, pack `7b1f8b35` with the `0609c773` release CLI generated two
identical master WAVs (SHA-256
`5df5b4d5e3e72813e83a490a70e5fc13f279b7f9370974780339ddc3fc906db8`).
The two sets of 12 source and print WAVs matched by content, each set
totalling 61,599,736 bytes. The editable score clips retained the generated
notes and durations, and the four drum tracks retained 3/8/8/4 rack clips.

| Range | LUFS | Estimated dBTP | Clipped samples |
| --- | ---: | ---: | ---: |
| 1–20 | −10.41 | −1.57 | 0 |
| 5–12 | −8.86 | −1.57 | 0 |

The grid is 174 BPM; the onset detector chose the half-speed pulse at
86.96 BPM. The four paired spectral differences were +9.00, +9.46, +8.92
and +9.87 dB. With the same notes and zero route depth, all four absolute
differences were below 0.035 dB. These results cover the directory commands
above. Check a compiled starter independently when changing its renderer.
