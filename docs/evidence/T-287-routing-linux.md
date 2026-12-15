# T-287 · A6 scripted J7 routing evidence · 2026-12-15

With the [harness at `bdff9dff`](https://github.com/mojomast/rizzdaw/tree/bdff9dffda9a93b4a43f3d738ec0e19df854e836/tools/agent-eval)
and [the revised pressure CLI](T-286-pressure-linux.md#revised-sub-and-generated-builds--2026-12-15),
`python3 -B tools/agent-eval/check_j7.py ABS_CLI ABS_NEW_DIRECTORY` completed
with `technical`, `musical` and `isolation` true. The four scripted calls
were plan, apply, render and listen. Independent probes used 31 derived
projects and five additional calibration copies. All were made privately
with the selected revision and source hashes pinned. `model_gate` is null;
the required Flash runs are outstanding.

## Actual saved graph

At 48 kHz the master had six kick detections at samples 10,320, 51,360,
92,640, 133,680, 174,720 and 216,000. Maximum grid error 2.857 ms, maximum
gap error 0.333%. Median dips: master 11.996 dB, Bass 11.788 dB, Pad
11.786 dB. Drums fed Parallel pre-fader at a −60 dB source fader. Bass
and Pad fed Space post-fader. All three isolated wet contributions and
leave-one-out comparisons passed, including the lower-send and source-fader
controls. The three direct returns reconstructed the wet contribution with
relative RMS error 2.81 × 10⁻⁷.

## Muted detector

Removing just the muted trigger's clips in the send-free Bass and Pad
references isolated its action. The audible Kick clip was absent in both
paths. The master with just the muted Ghost measured exactly 0.0. Every
40–90 ms window was compared against the dry counterpart.

| Trigger | Bass, six bursts | Pad, six bursts |
|---|---:|---:|
| 100 Hz sine, 0.8 peak | 11.8666–11.8669 dB | 11.8654–11.8686 dB |
| Steady 0.8 plateau | 11.99998 dB | 11.99998 dB |

The first attempt (`bdee887e`) failed when it treated sine bursts as
steady keys. The sine crosses below the 0.5 threshold twice per cycle.
The independent prediction for the 1 ms attack and 40 ms release agreed
within 0.00025 dB. For steady-state acceptance the second project used a
flat trigger; every other WAV and both dry renders were identical. All
twelve steady measurements met 12 ±0.1 dB. Its muted master was also zero.

An earlier B8-style fixture (`a01e795e`) had a seventh master onset at
sample zero from the abrupt start of the three sustained tones. `ba77d25d`
applied the spectral fixture's 100 ms fade to those tones only. Independent
review confirmed the Kick and Ghost WAV hashes and all six intended sample
positions matched. No detection is dropped by the scorer. Empty and
single-hit reports now fail timing explicitly. `python3 -B -m unittest
discover -s tools/agent-eval` passed 33 tests. Private receipts are in
`j7-bdff9dff-5149c903/{bootstrap.json,record.json,steady/receipts.json}`.

The follow-up `d16fb0d8` checks that attenuation actually releases. A
constant 12 dB cut fails even when it matches the steady depths. The 33
offline tests passed. Rechecking the eight hashed `reference` and
`no-ghost` renders from the run above with `audio` and `ghost_depth`
preserved every original dip reading. Across all 24 stereo windows from
+510 to +560 ms after onset, the largest deviation from dry was 0.000314 dB
(rounded up; limit 0.01 dB). This was a reanalysis of the saved audio.
