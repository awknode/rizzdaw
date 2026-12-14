# T-185 · Opt-in verified native WAV pages

## Reason

[M1](../parallel-core/engine.md) prepares long recordings without allocating
the entire decoded source. R-MEDIA-01 currently requires a resident buffer.
R-MEDIA-02 identity, R-MEDIA-03 peaks and R-RT-01..04 still apply.

## Old behaviour

Worker import decodes the whole asset with Symphonia, resamples when needed,
and caches immutable buffers by `(MediaId, engine_rate)`. A clip cannot play
until import succeeds. A resident channel slice is stable for the whole plan.

## New behaviour (proposed)

Retain resident by default. Allow explicit worker selection of `rizz_media::stream::scan`
for seekable RIFF WAV with one data chunk, mono/stereo, same rate, more than
8,192 frames, full-width signed PCM16/24/32 or IEEE Float32/64. For this
subset permit direct fixed-block PCM conversion, tested against Symphonia.
Report unsupported layout/encoding, channel count, short length or rate change
and use the existing worker path with ordinary verification and memory checks.
Reject invalid input, non-finite floats, changed files and read errors explicitly.

After a full incremental hash, native peak build and successful verification,
prepare immutable leased pages keyed by content, rate, page and pool generation.
Invalidate on seek, cancellation or relink. Require the saved hash on reopen.
Use a sibling source with bounded lifetimes rather than changing `channel`.
One shared budget covers ready, outstanding and leased PCM. Future M2 must
prime off-thread, deliver/retire via bounded RT-safe transfers, preserve clip
ordering on misses (zero only the missing span, count and continue), and split
or fail offline instead of exporting silence. No callback access to the pool,
reader or filesystem. No live activation in T-185.

## Affected crates and tasks

T-185/M1 `rizz-media`; M2 `rizz-engine`, GUI and CLI resolution/playback/export;
M3 native editing, stretch, print, collect and recovery. Integrator owns the
decision and all wiring. Keep unsupported workflows resident pending review.

## Compatibility impact

No `rizz-core`, schema, serde, lockfile or persistence migration. Same portable
BLAKE3 and `.rizzpeaks` v1. Do not persist page keys. Roll back by selecting
resident on a newly prepared plan after draining and retiring outstanding work.

## Checks to rerun

See [Linux evidence](../evidence/T-185-linux.md). Repeat media, engine RT safety,
transport/routing, app/CLI and persistence fault tests, `./scripts/check.ps1`,
integrated media journeys and Q1/Q2 parity, memory, starvation and device checks
before adoption. Include changes during reopen, looping and offline export.

## Status

Draft, 2026-12-14. No approver yet; integrator review required.
