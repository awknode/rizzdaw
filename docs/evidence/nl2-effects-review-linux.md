# NL2 effects · independent Linux review

First combined snapshot on `5b3f25d`, `nl1-effects-7d71d4b1cb`:

| Task | Pinned implementation | Review outcome |
|---|---|---|
| T-272 X6 | `655e8a8` | Verify rejection at 176.4 and 192 kHz |
| T-273 X7 | `c130812` | Verify steady low-frequency tones |
| T-274 X8 | `d33cd66` | Add transposition and feedback boundary coverage |
| T-275 X10 | `1457fdf` | Distinguish wet and mixed reduction; host integration pending |

Each task tip matched its test input, and `git diff --check 5b3f25d..TIP`
passed on each. The combined archive included all three new DSP module
declarations in sorted order. No reserved factory or schema was enabled.
`git ls-remote origin 'refs/heads/task/T-27[2-5]-*'` matched all four tips.

## Worker execution

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py effects` ran these
commands under the shared build lock. All exited zero. DSP 263, engine 49,
mixer UI 10 and desktop 10 passed. The release-only modulation performance
test was ignored. Formatting and strict Clippy passed.

```sh
cargo fmt --check
cargo test --locked -p rizz-dsp --lib --tests --no-fail-fast
cargo test --locked -p rizz-engine --test rt_safety --test routing_time --test transport --test modulation_inserts --no-fail-fast
cargo test --locked -p rizz-ui --lib -- views::mixer --test-threads=1
cargo test --locked -p rizzdaw --lib -- app::mixer audio::bass --test-threads=1
cargo clippy --locked -p rizz-dsp -p rizz-engine -p rizz-ui -p rizzdaw --all-targets -- -D warnings
```

## Findings

**X6.** The first FIR has a 128-frame center delay, with separate aligned
dry history. Its tap offsets 1…127 cannot underflow the center index. An
independent frequency-response calculation at 1 kHz gives an image/main
ratio of −84.50 dB at 48 kHz and −69.22 dB at 96 kHz, but −24.58 dB at
176.4 kHz and −22.04 dB at 192 kHz. These are analytical predictions,
not captured audio. The acceptance threshold is −50 dB. Require rendered
tones and measured dry/wet latency for the high rates.

```python
import math as m
for sr in (44100, 48000, 88200, 96000, 176400, 192000):
    g = sum(4 * m.sin(2*m.pi*1000*d/sr) / (m.pi*d) *
            (.42 + .5*m.cos(m.pi*d/128) + .08*m.cos(m.pi*d/64))
            for d in range(1, 128, 2))
    print(sr, 20*m.log10(abs((1-g)/(1+g))))
```

**X7.** The fast and slow envelopes operate on a shared stereo peak.
The worker's steady-state measurement used 200 Hz. A separate scalar
simulation at 48 kHz with attack +12 dB and sustain −12 dB predicts RMS
changes of −0.297, −0.383 and −0.280 dB for 40, 50 and 60 Hz over the last
half second of a one-second sine. Check the actual processor at those
frequencies against ±0.2 dB while retaining the hit and tail limits.

**X8.** V2 supplies the vowel table and the stated shift maps to the filter
cutoff relative to 1 kHz. Current measurements use default shift. Check
both ±12 semitone endpoints, low comb frequency and maximal feedback after
changing rate. Delay storage is prepared at setup; processing reads bounded
fractional taps. M2 synced morph needs a registered processor in NL2.

**X10.** The band writers report measured state. The existing Squash
readers describe the wet path before trims. At 50% mix a −12 dB wet
change produces about −4.07 dB after mixing at steady unity trim. Preserve
the X9 display contract and expose the effective gain for X10. Test the
result on rendered audio, including bypass. Still needed: readers bound to
active slot identities, freshness after swaps, and the live mixer call.

**Status:** partial. No platform checks, full workspace run, registry
cutover or completed device journeys on these four branches. No contract or
dependency changes requested. I did not access forbidden sources (§0.2).
