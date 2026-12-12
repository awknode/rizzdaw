# T-32 — independent RT follow-up (static only)

**Keep G-3 open.** The three original callback panic inputs appear addressed.
I found no double `RtCell` borrow, RT plan destruction or new normal-path
allocation/lock in the changes. Builtin remove/undo and fixed-delay toggles
look correct for compatible owners. App recovery, plan/command ordering and
CLAP retirement with pending edits still need work. These are source traces,
not executions or sign-off. The [preview findings](T-32.md) remain the baseline.

Compared Git objects from `task/T-32`. Lines in `E` = `crates/rizz-engine/src`,
`D` = `crates/rizz-dsp/src`, `C` = `crates/rizz-core/src` and `U` =
`crates/rizz-ui/src` are at T-37 `f8b6583`. `P` = `crates/rizz-plugin-clap/src`,
`I` = `crates/rizz-audio-io/src` and `A` = `apps/rizzdaw/src` are at T-36
`b14d507`. The two diffs from `a728ee8` touch disjoint files; combined behavior
below is inferred. Test references describe coverage in source only.

## RT1 — input safety and fault containment (R-RT-01/03, §8)

- **Timeline and rates (T-37):** `E/config.rs:29-34,51-65`, `E/engine.rs:267-274`,
  `E/plan.rs:627-667,871-906` reject invalid sizes/rates and overflowing tick
  ends before scheduling. Positive clip length fits both `end - start` and
  `frames - src`; `E/render.rs:63-85` can safely add the length and index the
  source. Nonnegative position, strictly ahead loop end and nonzero stopping
  fade ensure progress. Saturating the exclusive segment end still consumes
  the output span at `i64::MAX` (`E/engine.rs:106-110,129-141,165-205`).
  Shortest output bounds frames (empty → 0); chunks fit plan and engine scratch
  (`E/engine.rs:374-389,526-554`). `D/filter.rs:111-126` avoids inverted clamp
  bounds even below 3 Hz. See `crates/rizz-engine/tests/rt_safety.rs:55-153,486-558`.
- **CLAP ID (T-36):** `A/plugins.rs:238-243` dirties only after success.
  `P/host_service.rs:1066-1085` → `P/instance.rs:315-364,626-649` rejects the
  sentinel, unknown/read-only IDs and non-finite edits on the main thread;
  queries and inactive flush use fallible conversion. RT also checks capacity,
  finiteness and `ClapId::from_raw` before pushing, otherwise counts a drop
  (`P/processor.rs:259-267`; `clack-common-0.2.0/src/utils/id.rs:34-51`).
  Direct block events don't validate metadata; the engine supplies `&[]`
  (`E/render.rs:97-103`). See `crates/rizz-plugin-clap/tests/instance.rs:98-122`
  and `crates/rizz-plugin-clap/tests/host_service.rs:299-315`.
- **Callback boundary:** `I/backend.rs:130-162` uses checked period measurement
  and atomic fault reporting; `I/bridge.rs:63-105,130-162` takes one exclusive
  CAS or returns silence. `P/processor.rs:84-94,122-132,149-180,195-255,280-296`
  reuses fixed port buffers and event storage. `clack-host-0.2.0/src/process.rs:243-260,299-305,462-509`
  retains a non-final shared handle on start and calls the plugin; capacities
  match the unchanged port/channel counts (`process/audio_buffers.rs:115-157,178-184,270-295`).
  Host requests set atomics (`P/host.rs:65-144`). This assumes the shipped
  implementations and well-formed CLAP. Native plugin behavior, panic hooks,
  unwinding and wrapper diagnostics are outside this normal-path conclusion.

**High blocker — T-22 recovery.** A host panic should silence, notify the UI
and recover with fresh owners. `E/engine.rs:374-382,402-410,424-436,461-485`
now retires the failed graph even after pressure, rejects unresolved pre-links
and clears internal `faulted` on a complete install. The status bit is separate.
`A/audio.rs:76-83,170-178,200-235,255-280` retains the submitted Arc and uses
`recompile`; `A/session.rs:274-318` never handles `fault_reset`. The backend's
separate panic bit (`I/backend.rs:137-147`) isn't even folded into app status.
The UI Arc can pin a retired checkout; even after release, recompiling against
the stale metadata again advertises an instance with no processor
(`E/plan.rs:580-583,939-961`). A graph retaining that link can stay silent.
`crates/rizz-engine/tests/plan_queue.rs:118-163` simulates UI acknowledgement
and fresh compile, skipping the guard for the injected panic. Verify both
pressure cases through the app: release stale references, drain/poll checkouts,
compile fresh, acknowledge and measure restored wet output. Catching an unwind
does not make the panic itself RT-safe.

## RT2 — exclusive ownership and bounded work (R-RT-01/02)

- `E/plan.rs:169-185,363-390,522-536,807-823`: one initially false claim bit,
  never reset; only the AcqRel swap winner accesses the `Send` state. Public
  queries and recompilation use immutable metadata/shared atomics. At every
  `rt_mut` call (`E/engine.rs:441-449,461-481,524-526`) the engine holds the
  claim. A wrong-rate or duplicate Arc, even across engines, gets no borrow.
  The queue head and staged Arc stay owned until the two distinct borrows end,
  before `pop` releases the head slot. The final staged/active borrows likewise
  end before swap/retire; rendering borrows just active. See locked
  `rtrb-0.4.1/src/lib.rs:346-356,592-603,639-645,666-670`.
- `E/engine.rs:413-458,467-493,496-509` snapshots command and plan counts.
  A skipped predecessor supplies only missing processors. The final candidate
  must own each advertised processor or match an active owner. Unique IDs and
  parallel indices (`C/validate.rs:127-135,189-219,233-238`, `E/plan.rs:641-667,762-786`)
  make that test one-to-one. Only the winner takes audible state; ID, signature,
  block size, latency and descriptors must match. Processor and bypass state
  swap together, leaving displaced instances in the retiring plan
  (`E/render.rs:197-216,226-281`). Thus a skipped builtin introduction can
  supply later edits, and audible release wins over a fresh undo instance.
- Every failed retire push returns the Arc to an empty holding slot. Retry
  precedes any new retirement; pressure preserves the staged candidate and
  stops installation. A fault while holding leaves failed active quarantined.
  Final drops occur off RT (`E/handle.rs:87-95,142-149,177-194`); the CLAP
  wrapper sends its release only on drop, after dropping the inner processor
  (`P/host_service.rs:314-350,1179-1224`). See `crates/rizz-engine/tests/plan_queue.rs:18-116,165-211`.
- T-36 also bounds the old refillable event drain. It borrows at most 512
  queued events per processor call and commits only on success. Host FIFO
  accounting acquires that read position (`P/processor.rs:22-25,149-171,237-242`,
  `P/instance.rs:76-102`; `rtrb-0.4.1/src/chunks.rs:342-367,977-1019`,
  `src/lib.rs:377-381`). Commit drops only plain events. This is per call,
  not a 512-event ceiling across all engine chunks or devices. Even enabled,
  edit 513 in a pre-block burst waits for another call despite the next-block
  promise (`P/host_service.rs:1066-1067`, R-PLUG-03). Check burst admission
  or coalescing without reintroducing an unbounded drain.

## RT3 — fixed-delay bypass (R-DSP-04, R-ENG-03/05)

`E/adapters_impl.rs:33-51` returns wet DSP; `E/render.rs:90-110` has one switch.
`D/latency.rs:34-67,95-137` advances a stereo dry ring every frame. Disabled
skips wet and resets warmup to L. On resume the first `min(remaining, n)`
delayed dry frames are saved, the rest of the input feeds history, wet runs
on **all** n frames, then only that prefix is replaced. A second bypass
restarts warmup; L=0 resumes immediately. Prefix and cursor move with the
processor. This preserves alignment for a working fixed delay; it doesn't
reset arbitrary longer tails or guarantee a click-free change in gain.

`E/plan.rs:607-610,686-687,728-737,910-919,1014-1033` charges 2L stereo frames
per device plus track PDC against 2²³ frames (64 MiB of delay storage only),
bounding latency sums. Unchanged track delay lengths swap history
(`E/render.rs:203-216`, `E/rt.rs:122-152`). `crates/rizz-engine/tests/mixing.rs:256-342`
uses real Gain/Pan but synthetic 64-frame delays. `crates/rizz-dsp/tests/realtime.rs:202-232`
distinguishes wet from dry. `crates/rizz-engine/tests/plugins.rs:213-255,369-430`
tests real fixture PDC separately and simulates retirement by dropping the
renderer. Combine numbered stereo frames, a parallel clean track, nonunity
fixture gain, one-frame and repeated toggles, staged edits and actual retirement.

## Remaining counterexamples for the combined harness

### Critical · RT3 × PL1 — bypassed edits can strand saves or disappear on undo

**T-22 with T-36/37 · R-PLUG-03/04, R-DOC-02, R-FILE-03.** An accepted edit
must survive save and removal/undo. Edit gain on a disabled, checked-out slot.
`A/windows.rs:257-270` permits this. No wet call means no acknowledgement.
`P/instance.rs:338-345,661-670,692-709` correctly refuses stale capture, but
pumping cannot consume the FIFO. Active `request_flush` is also taken without
an inactive flush; the app ignores `ProcessRequested` (`A/plugins.rs:232`).
`A/plugins.rs:173-203,246-268` has no pending-edit restart path. Manual save
fails before worker launch; after 500 ms the quiet capture can fail **every
frame before autosave**, including for unrelated edits (`A/session.rs:211-233,274-302`).
`tick()` can skip even the re-enable submission on that error; native UI still
calls `end_frame` (`A/session.rs:306-318`, `A/app.rs:68-71,99-101`).

Remove the device before capture, reconcile once, then undo. `A/session.rs:513-519,306-313`
applies the removal without checkpointing. `A/plugins.rs:92-100,135-169` clears
dirty and later restores from the old document blob. Retirement can flush
events into an instance being destroyed, not into the undo snapshot
(`P/host_service.rs:914-932,1186-1204`, `P/instance.rs:386-403,789-795`).
Keep the pending revision through asynchronous retirement/flush and checkpoint
before destructive edits. Verify 1 and 1025 edits, immediate save/close,
autosave, restart and removal/undo across UI frames; reopen and measure gain.
The host tests explicitly process or retire (`crates/rizz-plugin-clap/tests/host_service.rs:143-187,214-245`).

### High · RT2 × RT3 — CLAP remove/undo can install a zero-latency placeholder

**T-37/T-36 · R-RT-02, R-ENG-05.** With P0 owning a live 64-frame CLAP delay,
submit P1 without it and P2 restoring the same IDs, each recompiled against
the last submission, before processing. P1 has no link for P2. Unlike the
builtin factory, the provider cannot create a replacement while P0 holds
the only checkout. `ProcessorBusy` becomes a
warning, `has_instance=false`, latency 0 (`P/host_service.rs:801-814`,
`E/plugin_node.rs:73-95`, `E/plan.rs:936-948,985-1006`). `E/render.rs:226-252,268-280`
allows installation but forbids transfer to this slot. P0 retires with the
processor; draining it alone cannot repair P2 or its PDC. Distinguish transient
busy from genuinely missing; retain a compatible link or require explicit
retirement and retry. Test wet gain and the parallel impulse at 64, with and
without pressure. This is the **direct provider** path. The app instead omits
retiring IDs until removal completes (`A/plugins.rs:87-100,151-153,192-199`);
that avoids a busy recheckout but still needs the checkpoint above.

### High · RT2 — backpressure resolves a seek against the old tempo

**T-37/T-22 · R-ENG-04, R-RT-02.** `A/audio.rs:189-192,272-291` submits the
plan before its commands so seeks use its tempo. Start stopped at 48 kHz,
P0 at 120 BPM, empty retirement queue of capacity 1. Queue P1, P2, P3 (60 BPM
winner) and Seek(960). P1 fills retirement, P2 goes to holding, P3 stays
staged. Commands still drain against P0; the seek resolves to **24,000**.
Drain and install P3: no pending seek remains to resolve to **48,000**
(`E/engine.rs:138-141,437-458,485-505`). The test at `crates/rizz-engine/tests/plan_queue.rs:94-116`
starts without an active plan. Bind/defer the affected seek through pressure;
assert the stopped position after release and the first frame on Play.

### Medium · RT2 — skipped drafts can change the audible graph's parameters

**T-37 · R-RT-02, §2.1.** Repeat that pressure sequence playing positive DC, without the seek.
P0 has Gain/Pan, P1 sets `phase_invert_l=1`, P2 removes it, P3 restores P0's
slot. P1 writes P0's shared block while compiling; P3 has a fresh block because
P2 lacks the device (`E/plan.rs:939-971`). Held P0 therefore renders **negative**
left samples although neither P0 nor P3 requested inversion (`D/gain_pan.rs:64-74,166-201`).
This is atomic visibility, not `RtCell` aliasing. Even a later failed delay
reservation cannot undo earlier writes (`E/plan.rs:910-919,1016`). Separate
draft writes from deliberate live knob updates; assert unchanged polarity
through holding and rejected compilation, with no explicit fast edits.

### Medium · RT1 — limits outside `process_block`

- **T-22/36/37 · R-IO-03:** a negotiated rate outside 3–768000 Hz can fail
  engine creation while the stream starts with the old engine. `A/audio.rs:31-38,58-65,212-221`
  queues the error; `I/bridge.rs:41-48` already recorded the new rate and
  `I/io.rs:484-516` only rolls back a failed `play`. Reject unsupported rates
  before commit; use `I/fake.rs:129-136,255-260` with default 768001 and check
  for consistent Null fallback, then reconnect at 48000.
- **T-13/24 · R-ENG-06:** unlike `E/null_io.rs:37-47`, direct `E/offline.rs:41-58,99-104`
  accepts `usize::MAX` block or output length into `vec!`. CLI compiles with
  its block but imports media before validation and only converts total frames
  to `usize` (`apps/rizzdaw-cli/src/project.rs:219-233,317-345,358-372`). Check
  byte bounds before allocation. The compiler's tick guard also doesn't protect
  UI split (`U/model/controller.rs:253-263`, `C/document.rs:705-709`, `C/time.rs:48-52`);
  reject start 1 + length `i64::MAX` before editing.

## Verification and handoff

- `git merge-base f8b6583 b14d507` → `a728ee8c1d8b349fff171e5b17c2ea3aba8f3b6b`.
  Inspected `git diff a728ee8..f8b6583`, targeted T-36 diffs, `git show d3356f0`
  and revision-qualified `git show`/`git grep` plus locked queue/CLAP source.
- `git diff --check a728ee8..f8b6583`, `git diff --check a728ee8..b14d507`,
  `git diff --check 14f9096 -- docs/evidence/T-32-rt-followup.md` and
  `git diff --exit-code 14f9096 -- docs/evidence/T-32.md` → all exit 0.
- Static-only request: no builds, tests, combined checkout,
  Windows gate or hardware checks. Integrator: guard normal blocks for zero
  alloc/realloc/dealloc in checked and release builds (`E/alloc_guard.rs:43-85`),
  including failed start/process, queue wrap/refill and duplicate claims. Track
  drop threads and checkout counts. Run intentional panic recovery separately.
- No contract or dependency requests. I did not access forbidden sources (§0.2).
