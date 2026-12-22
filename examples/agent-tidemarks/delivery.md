# Tidemarks delivery comparison

Use Python 3.10+ from the repository root. `compare_delivery.py` reads existing
WAVs in blocks and prints JSON to stdout. It needs only the standard library.
The fixture check uses tiny in-memory files:

```sh
python3 -B examples/agent-tidemarks/compare_delivery.py --self-test
```

## Inputs

For automated R5, set `OUT` to the fresh `run.py --render` output directory,
`NATIVE` to a new empty private directory and `DELIVER` to the exact built
`rune_delivery` executable. Stop on the first failure:

```sh
set -eu
"$DELIVER" "$OUT/Tidemarks.rizz" "$NATIVE" 215040 > "$NATIVE/a.json"
"$DELIVER" "$OUT/Tidemarks.rizz" "$NATIVE" 215040 > "$NATIVE/b.json"
python3 -B examples/agent-tidemarks/compare_delivery.py --reports \
  "$OUT" "$NATIVE/a.json" "$NATIVE/b.json" > "$NATIVE/comparison.json"
```

This selects `Tidemarks.wav` and each report's published `directory`. It checks
that the tracked native deliveries report the same project generation. Keep
the original CLI project and hashes with the run: this check cannot prove
the provenance of an arbitrary WAV. Exit 2 means input or invocation error.

Use `Tidemarks.wav` from the [example runner](README.md) with `--render`
or `--measure`. The equivalent CLI command for the finished project is
`rizzdaw-cli render Tidemarks.rizz Tidemarks.wav --rate 48000 --range 56`.
In Studio, open the same unedited `Tidemarks.rizz` with its backing folders,
use 48 kHz, **Song**, **32-bit float**, **Mix + stems**, and let publication
finish. Repeat to a fresh set for a determinism check. Pass the two published
directories that directly contain these six WAVs, not their common parent:

```text
Master.wav
01 - Drift.wav
02 - Plumb.wav
03 - Shingle.wav
04 - Skiff.wav
05 - Flint.wav
```

Studio numbers source tracks by document order. Grotto and Ripple are returns;
their contribution to the master means summing these source taps is not a
master reference. The MIDI backing WAVs are also unsuitable as stem inputs.

```sh
python3 -B examples/agent-tidemarks/compare_delivery.py \
  Tidemarks.wav delivery-A --repeat delivery-B > comparison.json
```

Omit `--repeat` for a single delivery. In that case the JSON explicitly says
`repeat_checked: false`; only the master has a reference. Use distinct, closed
files. Symlinks and reused input files (including hard links) are rejected.
Keep the report outside the delivery folders.

## Reading a result

- Each set must have exactly the six WAV names above and a single encoding.
  Every file must have two channels, 48,000 Hz and **6,720,000 complete frames**
  (56 four-beat bars at 96 BPM, 140 seconds). Checks use frame zero as the
  common origin. There is no time shifting, gain adjustment or resampling.
  Matching lengths alone cannot prove that an instrument enters on the right beat.
- `files` records the encoding, absolute sample peak, whole-file `sha256` and
  `payload_sha256` of the `data` chunk for each input. The parser handles
  little-endian RIFF/WAVE float32, PCM16 and packed PCM24, including the CLI's
  extensible headers and Studio's float `fact` chunk. Metadata, padding and
  header lengths can differ for identical audio. Nonfinite samples fail validation.
- `signal_detected` requires a nonzero float peak or a PCM peak **above one
  integer code**. Studio's TPDF dither can make digital silence alternate among
  −1, 0 and +1 codes. This conservative check rejects dither-only stems but
  cannot prove pre-dither silence, perceptual audibility or musical content.
- `cli_vs_native` compares the two masters; `native_vs_repeat` compares each
  corresponding file, including the master. `exact_payload` requires the
  same encoding and byte-for-byte equality of every interleaved sample.
  `first_differing_frame` is zero-based, or `null` if none. For matching
  encodings this includes bit differences such as signed zero. Across encodings
  it is the first *numeric* difference, so `null` can coexist with non-exact bytes.
- `peak_residual` is the largest absolute sample difference. `rms_residual`
  is the square root of the mean squared difference across all **2 × frames**
  samples. Both are linear full-scale units. PCM16 and PCM24 divide by 2¹⁵
  and 2²³ respectively. Float amplitudes, including values above unity, are
  preserved. PCM quantization, dither and saturation can change a comparison.

Exact payloads are required by default. For a separate numeric comparison,
choose both allowable residuals **before** evaluating the result. For example:

```sh
python3 -B examples/agent-tidemarks/compare_delivery.py \
  Tidemarks.wav delivery-A --repeat delivery-B --tolerance 0.000001 0.0000001
```

These example limits are illustrative. Only CLI versus Studio master may
receive `within_tolerance` when both inclusive limits hold. It remains distinct
from `exact`. Repeat comparisons always require exact payloads. A different
depth cannot be exact even if every normalized sample agrees.

Exit **0** means all requested checks passed; **1** means a mismatch or a
failed signal check (inspect the JSON); **2** means invalid arguments, file set,
format or I/O (diagnostic on stderr). Record the input project revision,
renderer versions and settings alongside the JSON. Matching payloads alone
cannot establish independent renders or identify which project produced them.
