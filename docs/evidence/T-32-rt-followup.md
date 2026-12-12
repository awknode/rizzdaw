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
  not a 512-event ceiling across all engine chunks or devices. Bounded work
  alone doesn't establish callback deadlines.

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
