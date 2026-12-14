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
