# T-191 / I2 — outstanding native strip ownership

## Status

Draft, 2026-12-14. Owner: integrator. Approver pending. Keep workers offline
unless this exception and a concrete implementation are reviewed and accepted.

## Reason

[I2](../parallel-core/engine.md) models an opt-in executor ahead of I3/I4.
After a deadline miss, moving an outstanding processor at install, running
its strip again or releasing its backing plan violates exclusive ownership.
Waiting for it violates R-RT-01. See [model evidence](../evidence/T-191-linux.md).

## Old behaviour

R-RT-02: at the next block boundary install the newest queued plan, preserving
compatible running devices. Retirement pressure may defer installation. No
worker owns part of the active plan. R-RT-03 covers silence after reset.

## New behaviour

Proposal for a future **explicit live opt-in only**:

1. Budget once per actual device callback, including all splits and serial
   tail. A failed enqueue retains ownership. On a missed return, disable new
   assignments immediately. Substitute zeros only for missing spans, never
   previous samples. Advance independent paths and downstream histories with
   the available inputs. Discard late audio. Never retry DSP for a dispatched
   segment. Keep the plan, device state and buffers pinned until exact return.
2. Gate the existing swap and ordered commands before dequeue. Preserve the
   normal bounded queues, producer rejection and retirement hold. At each of
   the **next two device callback boundaries** make one bounded drain pass
   (one outstanding packet per lane). No waits or spins. Neither edits, seek,
   reset nor multiple engine chunks restart this grace period. When drained,
   restore exclusive state before handover. Invalidate discontinuous strip
   history, reset its processors and smoothers to current targets, clear its
   stale delay taps and re-prime latency with silence. Fade it in over 5 ms
   after priming. Keep unrelated state. Resume serially and install the newest
   eligible plan subject to normal retirement backpressure. If a bounded reset
   cannot be guaranteed, enter the stopped path instead.
3. Still outstanding after pass two: latch a stopped fault, silence and freeze
   transport. No further installs in that engine. Shutdown goes straight to
   quarantine. Control stops the stream, closes admission and requests worker
   exit. Collect only after owners have returned and termination is confirmed;
   join only exited workers off callback. If a worker never returns, retain the
   entire affected engine and queues in one isolated quarantine until process
   exit; deny restart in that process. Report restart required. No forced free,
   detach-and-reuse or unbounded accumulation of abandoned engines. A control
   watchdog must also handle loss of callbacks. Two periods bound active
   deferral, not physical lifetime of inaccessible state.
4. Publish preallocated diagnostics: slot and ticket, missed segments, deferred
   installs, outstanding count/age, recovery and latched stop reason. Preserve
   existing load, xrun and retirement counters separately. Offline export must
   finish on a non-callback thread or fail explicitly without partial output.

## Affected crates and tasks

`rizz-engine` I3/I4, `rizz-audio-io` H1, desktop status and lifecycle,
Q1/Q2, integrator and RT reviewer. I2 models the gate and disposition only.

## Compatibility impact

No public API, serde, project or migration change here. Default serial
semantics stand. Any public status extension requires contract-owner review.

## Checks to rerun

`./scripts/check.ps1`, targeted engine/media and app/CLI tests in the engine
packet, allocation guards on callback and each worker, Q1 parity, Q2 fault,
load and hardware matrix. Require delayed and absent returns during seek,
replacement, reset and shutdown, queue pressure, missing callbacks, bounded
re-prime/fade and telemetry verification before considering live adoption.
