# T-251 · independent Linux review (M2)

Reviewed `16f195b1a77a6374513757c73514b118a046f83c`. **Request changes** on
discrete LFO timing. Scope: standalone `crates/rizz-engine/src/modulators.rs`;
the lead owns host wiring. Line numbers below refer to this revision.

## Blocking numerical finding

`position` (726–741) snaps the division starts, but `State::sample` (751–764)
passes `frame: None` to V4. That bypasses `motion/lfo.rs::snap_phase` for
square half-cycles and phase-shifted discontinuities. A transport square at
1/4T (640 ticks), phase 0, 48 kHz, 140 BPM changes sign at tick 320.
The rounded boundary is frame **6857**, but the inverse phase there is still
below 0.5. Neither 0 nor 640 snaps there. V4 therefore returns +1 instead of
−1 until 6858. Partition equality can hold even with this one-sample error.

Static probe (Python arithmetic, not a Rust execution):

```sh
python3 -B -c 'print(320*60*48000/(140*960),6857*140*960/(60*48000)/640)'
```

Output: `6857.142857142857 0.4999895833333333`. Supply V4 the actual absolute
frame and rate as well as the snapped tick. Add a bipolar square regression
at 6856/6857 and a phase-offset hold or square case. The existing 1/8T step
probe checks a full division, and the PCM harness uses sine only.

## Other audit results and integration risks

- Codec matches the closed schema by inspection: compact byte limit, field
  allowlists, canonical IDs/divisions, finite bounds and f32 underflow guard,
  unique slots and per-slot addresses. Macro 1–8 is checked before subtraction.
  Decode errors disable the whole payload and prevent editing it. `edit` returns
  a replacement only after validation, retaining siblings and permitting existing
  dangling addresses. Verified-save round trips remain untested here.
- Resolution checks original local device identity, enabled state, descriptors,
  discreteness and host BPM, consistent with Flow. Missing/zero links contribute
  nothing; missing keys disable the source. Undo rebinds by ID. The caller must
  supply unique original keys and only that owner's enabled Forge registry.
  Rack validity/bypass is checked, but an empty expanded consumer list does
  not remove a macro link. Check unused macros for unnecessary taps/DSP.
- Iterative SCC passes include both edge classes before any removal. One
  internal edge rejects the whole owner/slot, including multi-strip fanout;
  audio edges survive. Supply all candidate edges, not previously pruned ones,
  and rebuild order, solo dependencies and PDC after pruning. Edit rejects
  self explicitly; load relies on the union containing the return path.
- Ascending slot accumulation uses f64, correct signed/envelope polarity and
  one final clamp for plain writes. Exact zero preserves base. Forge receives
  valid plain base or default and unbounded sum. Host must provide fresh Flow
  or manual bases, never previous writes, and finalize Forge only downstream.
- No evident allocation, free, lock or I/O in push/write/transfer. Internal
  indices are constructed together and rings have at least one element. Reset
  rebuilds followers off RT only. History compares actual transport stamps at
  lag, including wraps, suppressing empty/preroll writes. Keys must **already**
  be aligned; tap latency is a transfer discriminator, not a delay line.
  Size history for compensated lag plus strip readback; out-of-range reads
  silently return no write. Reject unsupported layouts before playback.
- Transfer matches owner/rate/slot/config/key latency, not tap order. Equal
  rings and follower storage swap; resizing copies the newest common suffix.
  Different paths with identical key ID and latency cannot be distinguished.
  Test path invalidation and resize under guard; copying up to 8 × 65536
  entries per track on a swap needs deadline measurement. Prepared replay
  must bypass ordinary transfer and retire old storage off callback.

## Evidence and limits

`git diff --check 79b6321e..HEAD` exited 0. Inspected source, schema, CR-013,
design and supplied `/tmp/opencode/nl1-8894eaf/T-251.log`:

```sh
grep -E 'test result|error:|FAILED|modulators::' /tmp/opencode/nl1-8894eaf/T-251.log
```

Logged filtered runs: 10/10 twice, then 3 passed / 7 failed (including seek,
partitions, full_plan and Forge offset 0 instead of 1.5, consistent with the
no-op mutation), then 10/10 and a finished dev check. Manifest warnings remain.
The log does not independently identify the mutation diff. Real Filter PCM
with silent prefix, depth-zero comparisons and 512 active guarded routes are
useful module evidence. The harness always processes one sample at a time;
it supplies lane values and aligned taps directly. It does not exercise
Engine dispatch, prepared seek installation, actual Flow/PDC, rack mappings,
or retirement. No builds, mutation reruns, Windows gate or runtime checks by
this reviewer, per static-only assignment. No CR or dependencies requested.

I did not access forbidden sources (§0.2).

## Independent re-review · 0c386b6 → 232a0e5f0a7d0ba7557349817fa97900f36d7d4d

**Request changes: the original square blocker is closed, but a separate
absolute-boundary error remains.** `modulators.rs:765–774` rounds an f64
quotient. Unlike `ConstantTempoMap::exact_ticks_to_samples`, it can turn a
value just below a half into a tie. Static arithmetic probe run here:

```sh
python3 -B -c 'from fractions import Fraction as F; b=141.0831067675803; print(320*60*48000/(b*960), F(960000)/F(b)-F(13609,2),6804*b/3000)'
```

Output: `6804.5 -5813/9927841047917914 319.9764861488721`. At 48 kHz the
exact tick-320 frame is just **below** 6804.5, so §3.1 and core select 6804.
`position` instead snaps at 6805, leaving frame 6804 in step one. With the
existing `payload()` (1/8T, no swing), base 200, expect 2000 at 6803 and 20
at 6804; by inspection the latter stays 2000. Use core-equivalent exact
rounding for integer starts and checked rational comparisons for swung
starts. Add that guarded regression and a true half-away tie control.

`State::sample` now supplies V4 the absolute frame and rate. `snap_phase`
checks both square edges and hold rollover. The guarded tests assert the
actual cutoff before/on/after 6857 and the 1° shifted 6364 edge, include a
frame-less negative control and preserve the fractional sine. Batched reads
exercise lag 34, preroll, reset and delayed wrap across six partitions.
These are meaningful source tests, not proof of prepared-seek PCM.

Host: call `expand` with actual enabled strips before union/SCC pruning;
`dependencies` alone leaves empty assignments alive. Self keys are now
explicitly rejected. Test mixed empty/live macro fanout in integration.
Rebuild scheduling, solo and PDC, align surviving keys, size lag including
batch readback, and use delayed stamps and fresh bases. Keep Forge offsets
unclamped. Guarded resize/reroute probes cover shared suffix and cold
follower restart. Use fresh plans and `transfer_matching` with a borrowed,
bounded continuity lookup against the actual outgoing plan; measure resize
cost. Prepared seeks require revision-checked full replay, no transfer and
off-RT retirement.

`git diff --check 0c386b6..232a0e5` exited 0. Inspected `git diff 0c386b6 HEAD`
and ran `grep -E 'test result|error:|FAILED|modulators::|left:|right:|Finished' /tmp/opencode/nl1-8894eaf/T-251-fix.log`:
13 passed, 86 filtered, dev profile finished; manifest warnings remain.
No red run shown in that log. Static review only; no builds, tests, mutation
or gate reruns. No CR or dependencies requested.

I did not access forbidden sources (§0.2).

## Final static review · f4a938c → bf193a5921a65a582a06bca5a5a1d5b161985bf7

**Approve standalone M2. Both reported timing blockers are closed.** Integer
starts now use `ConstantTempoMap`. Fractional starts use the exact binary64
tempo scaled by 2^48 and M1's ten-millionth swing units. The signed residual
is boundary minus frame: at positive frames include only the lower tie, at
negative frames only the upper tie, at zero neither. Negative preroll still
suppresses writes. The signed test checks the helper against reduced-rate
core at the chosen frame and both neighbors. Guarded plan writes independently
pin the cutoff on either side of four edges through delayed wrap readback.

Independent arithmetic run (units of 1/50 tick):

```sh
python3 -B - <<'PY'
from fractions import Fraction as F
from math import floor
for t,r,b in [(16000,48000,141.0831067675803),(16001,48000,140.02187705097353),(16001,48000,120),(16000,44100,96)]:
 x=F(t*r,800)/F(b)
 print([s*floor(x+F(1,2)) for s in (1,-1)],x-floor(x)-F(1,2))
PY
```

Results: ±6804 and ±6856 just below the positive ties (residuals
−5813/9927841047917914 and −89/3284387881825426); ±8001 and ±9188 at ties.

Compilation prepares the map, ratio and per-source delay. Push shares one
inverse tick. Each timed source checks three candidates; exact conversion
is gated within 0.5 tick (half a frame spans at most 0.182 tick). Validated
rates and tempos bound the i64 pair arithmetic and i128 residual products;
the subsequent scaling and addition are checked. No new callback allocation,
free, lock, I/O or panic path found. Allocation guards do not measure cost:
profile simultaneous boundary conversions and resize swaps in the host.
Earlier integration obligations remain, including prepared seek and retirement.

`git diff --check f4a938c..bf193a5` exited 0. Inspected `git diff f4a938c..bf193a5`,
core time conversion and M1 steps. `grep -E 'test result|error:|FAILED|modulators::|left:|right:|Finished|Build slot' /tmp/opencode/nl1-8894eaf/T-251-round.log`
showed 15 passed, 86 filtered, dev profile finished. Manifest warnings remain.
No builds, Rust tests or gates rerun (static assignment). No CR or dependencies.

I did not access forbidden sources (§0.2).
