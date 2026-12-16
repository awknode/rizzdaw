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

## Follow-up review · `nl1-effects-33b41ff338`

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py effects` repeated
the six commands above on four revised tips. **336 passed, zero failed,
one ignored**, with formatting and strict Clippy clean. Reviewed the diffs,
matched the log's exact input hashes to clean task checkouts and verified
all four on origin after an atomic fast-forward push.

- **X6 `93f9dd7`** now switches from 128 to 256 frames of delay above
  96 kHz. Both spans fit the fixed history and tap arrays. The doubled
  span keeps all odd-index reads within the circular buffer, including
  after a downward rate change. The 1 kHz +100 Hz test now checks the
  900 Hz image against −50 dB at 44.1, 48, 96, 176.4 and 192 kHz. The
  impulse tests passed for wet, dry, ring and bypass. The engine already
  prepares the processor's sample rate before querying latency.
- **X7 `f228bc4`** uses a 72 ms peak release with instantaneous onset.
  The bass and midrange test passed the ±0.2 dB limit at 40, 50, 60, 80,
  200 and 1,000 Hz. The original drum hit and tail checks still pass.
- **X8 `17c6221`** adds all missing shifted peak checks. At 176.4 and
  192 kHz the longest 20 Hz comb reset and feedback tests passed with
  both −0.95 and +0.95 feedback under the allocation guard.
- **X10 `a0be2ca`** adds separate Squash band readers. At 50% mix and
  neutral trims, the DC probe measured the effective reduction within
  0.1 dB of the output while the wet reader remained at −18 dB. Bypass
  and reset checks passed. The extra publications precede the freshness
  flag. The existing audio path is unchanged.

The initial signal findings are closed. X6–X8 still need the NL2 registry,
persistence and host checks, including synced morph. X10's live observer
and mixer binding is a separate check on the same task branch.

## Live mixer review · `nl1-gainreaders-be0e58a189`

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py gainreaders`
tested `5021ff4eff0ad85e389ac3624e8d7abbc983e0ab` on `14c9aa3`.
336 passed, zero failed and one ignored. Formatting and strict all-target
Clippy passed for DSP, engine, UI and desktop. Verified that origin holds
the exact task tip. The four `audio::bass::dynamics::tests::x10_*` cases
passed, including the ±0.1 dB comparison and guarded keyed calls.

Reviewed processor creation, prepared-plan and compatible reader transfer,
publication and strip projection. The wrapper forwards both process calls
and publishes a release sequence after the DSP writes; reset invalidates it.
The UI samples by device ID and kind across tracks and master, discards
stopped, disabled and removed readers and expires held values after 150 ms.
Compressor reduction is negated once. Band minima and the strip's largest
cut prevent a boost masking another device's reduction. The Squash wet
reader and notification flag are independent of this poll. Only the UI
builds the display vector. Prepared prefix notifications are discarded.

No blocking finding for the tested paths. Repeat live visual checks on
Windows, including simultaneous detached and embedded mixer views. No
forbidden sources accessed (§0.2).
