# T-158 — independent review of the WASAPI fork

**Keep the service-thread correction. Hold Windows RT and recording-integrity
sign-off.** The builder/worker mismatch in [T-52](T-52.md) and [T-102](T-102.md)
is fixed for the three `GetService` interfaces in source. Stronger claims about
all COM pointers, teardown and early capture loss do not follow. This is Linux
source inspection at `907ba411b34edb2d7afb7e3c6fac6278559e1f66`, before any
follow-up diagnostics. High = potential loss, hang or unsafe lifetime; medium =
resource, observability or scheduling risk; low = maintenance. These are code
paths and counterexamples to test, not observed Windows failures.

## Exact inventory

Baseline: [published 0.18.2][crate], SHA-256
`6f02e8d0327b42d3e2e4ab2119af397344eb9fc54a34bf0ddeaa1277af8681f1`.
[Reproduction and checks](T-158-linux.md); [ongoing register](../../vendor/cpal/RIZZDAW-PATCHES.md).
Both trees had 80 files: 76 identical, three edited, package `Cargo.lock`
omitted (1,639 lines), `.cargo-ok` added (`{"v":1}`, seven bytes). This task
adds the register separately. The root `Cargo.toml:105–112` description and
historical two-file summary are incomplete. No CPAL manifest changes.

All 36 source hunks, by **old → new start** in Git's three-line-context
diff. Paths relative to `vendor/cpal/src/host`; D = `wasapi/device.rs`
(+130/−32), S = `wasapi/stream.rs` (+260/−59). Subsequent citations use
the reviewed vendor lines unless qualified.

| File | Hunk starts | Change |
|---|---|---|
| `mod.rs` +1 | 239→239 | Low: unconditional dead-code lint allowance on `frames_to_duration`; no timing change. |
| D | 34→34, 77→77 | Remove monitor import; introduce `DeviceInit`, default GUID or copied NUL-terminated endpoint ID + flow, fresh activation. |
| D | 126→222, 149→247 | Build closures for input/output, pass optional default flow; preserve callback wrapping and latch release. |
| D | 545→645, 596→697 | Replace monitor factory with flow query; remove cache-taking `build_audioclient`, retain capability cache. |
| D | 828→920, 840→932, 851→943, 935→1030, 947→1042 | Inner builders take activation data instead of `self`, activate fresh; input loopback uses saved render flow. |
| D | 902→994, 910→1003, 1005→1100, 1013→1109 | Capture/render and clock acquisition trace sites. |
| D | 924→1018, 1027→1124 | Initialize frame counter in both stream variants. |
| S | 1→1, 296→333 | Import `Cell`, add worker-local `u64` frame counter. |
| S | 27→28 | Environment-gated trace helper. |
| S | 43→60, 54→70, 79→107 | Remove stored monitor flow; initialize COM and create enumerator at registration. |
| S | 211→238, 260→283, 449→642 | Remove monitor from public handle and its output initializer, put it in run context. |
| S | 279→307 | Unsafe `Send` wrapper for command event, without `Drop`. |
| S | 311→362, 377→505 | Constructor generics, init channels and default flow in, period from worker; also remove input handle's monitor initializer. |
| S | 334→394, 406→536 | Transfer event, initialize COM, run factory, create monitor, publish period, assemble context, wait, run, trace exit; local error/abandon paths. |
| S | 370→481, 442→618 | Wait for result; join on failure/disconnect. |
| S | 546→738, 818→1011 | Reset after successful Start; gate xrun before saturating frame increment. |

## Ownership and teardown

1. **High, original defect addressed.** Microsoft requires `Release` on the
   `GetService` thread for [capture][capture], [render][render] and [clock][clock],
   and the same thread as client release for [all services][service]. In
   [0.18.2 D][oldD]:117–155,901–933,1004–1036 the caller acquired them;
   [S][oldS]:245–274,346–365,418–437,639–650,698–708 moved their owner and
   cloned the flow service on the worker. `windows-core` 0.62.2
   [IUnknown][unknown]:31–46 maps clone/drop to AddRef/Release. Joining B
   on A did not move destruction to A.

   Now D:80–174,225–258 passes plain activation inputs, never the capability
   client (D:660–698). B initializes COM, executes both setup and the loop
   (S:401–475,543–612; D:922–1135). Pinned endpoints are reopened by ID.
   `Initialize`, `SetEventHandle`, both `GetService` calls per stream, clock
   reads, Start/Stop, packet processing and all those service drops stay on B.
   Partial construction drops acquired locals there too. Monitor failure or
   abandoned reply drops built state there. Normal exit consumes `RunContext`
   by value. S:293–299,328–334,720–726: command event closes in context Drop;
   audio event closes in inner Drop, then fields drop **client, clock, flow**
   in declaration order ([Rust][drops]), then remaining context fields including
   monitor. This is not explicit services-before-client retirement; [GetService][service]
   specifies same thread and release of all references, not that order. Prefer
   services first and audio event last. `unsafe impl Send for RunContext` and
   monitor Send/Sync remain unnecessarily permissive (S:66–70,301–302).

2. **High, activation is not wholly worker-local.** `host/com.rs:10–32,43–50,62–65`
   requests STA in TLS, accepts an existing incompatible apartment, balances
   successful calls (including S_FALSE) on thread exit, panics otherwise;
   compare [CoInitializeEx][com]. D:446–509 takes an `IUnknown` from
   `GetActivateResult` in the **completion** callback and sends it over mpsc
   for casting on the waiting thread. [Activation][activate] says completion
   occurs on a COM MTA worker. This is not a transferred `GetService` result,
   but no explicit [marshaling][sta] or agility proof for that pointer is shown.
   Timeout can also leave late completion to dispose of the result. The fork
   moves default activation off the builder even for capture: render IAudioClient
   is explicitly safe off UI; microphone consent can require UI invocation.
   Preserve UI initiation where required, marshal results or retrieve in the
   owner apartment, test first-use/denial and late completion. `Device` itself
   still permits cross-thread use (D:398–399); pinned `GetId`/flow read on the
   caller is not proof the original endpoint was acquired there. Flow query
   `expect`s (D:276–285) can panic, now also during pinned output resolution.

3. **High, notification and removal hazards remain.** Moving registration and
   unregister from the handle into B removes the self-drop monitor/wait lifetime
   split. It does **not** remove notification-thread COM calls. S:147–208
   signals for eConsole default change, checks for no replacement on disable,
   unplug, not-present or removal. `get_current_default` there and in B's error
   classification (S:54–56,923–975) still reaches D:1243–1280, the global
   `OnceLock` enumerator and TLS COM initialization. Thus [Link's](link-windows.md)
   blanket exclusion of [#1302][issue1]/[#1402][issue2] paths is too strong.
   The cache may be first initialized elsewhere; neither `OnceLock` nor a
   long-lived UI proves apartment safety. Lookup can wait, panic on first
   initialization or release a temporary endpoint in a notification. Microsoft
   requires [nonblocking callbacks, no last MMDevice release or registration
   changes inside them][notify]. Defer lookups to a control owner; signal only.

   The monitor holds the callback while registered; [registration][register]
   and [unregister][unregister] do not own its refcount. S:115–138 assumes
   synchronous quiescence. Failed unregister preserves the event but drops
   the Rust client field anyway; if still registered, the callback object
   itself can dangle. Verify completion semantics, retain the entire failed
   registration until safe retirement. S:945–974 collapses lookup failure or
   no replacement into `DeviceNotAvailable`, replacement into `StreamInvalidated`;
   it emits and **continues**, no automatic rebind. Failed SetEvent leaves a
   flag checked only on a future iteration. Pinned streams have no monitor;
   depend on API failures. Exercise removal with and without a replacement.

4. **High, progress is not bounded.** S:381–510,526–647: B reports period or
   setup failure before running. Failure or pre-reply unwind/disconnect joins
   and returns the original error or `BackendError`; spawn errors map to
   `ResourceExhausted`. Command event and QPC setup still `expect`. Success
   precedes wait-vector construction, priority boost and clock-frequency read.
   [Latch][latch] parks off the data path, but `wait()`'s bool is ignored;
   `signal_ready()` precedes actual return. An error callback can race the
   caller receiving its handle. Play/pause only enqueue, not acknowledge Start.
   [CPAL's overview][lib] describes nonblocking operation, [traits][traits]:238–244
   qualify timeout support. The app's 5 s (`capture/device.rs:39`,
   `cpal_backend.rs:20`) only limits the default activation receive. Pinned
   activation, `init_rx.recv`, unregister, and join have no deadline.

   S:655–686,730–790: Drop releases latch, enqueues Terminate and joins unless
   on B itself. No explicit Stop on Terminate. A worker fault can close the
   command handle between send and SetEvent (even before receiver drop), risking
   signaling a reused handle. An ignored wake failure plus infinite wait can
   stall join. Continuous capture drain (S:989–1062) can also delay commands.
   [Infinite waits][wait] on a COM-initialized STA without message pumping
   deserve special scrutiny: A waits for B while B or a notification may
   need A's apartment; B can also wait in teardown on an in-flight callback.
   Never hold a lock needed by callbacks across construction or join. Use
   lifetime-shared event ownership, owner-safe cancellation and watchdogs;
   test stalled callbacks and shutdown races. Do not close a waited handle.

5. **Medium, new repeatable handle leak.** Command event now exists before
   fallible audio setup; only `RunContext::drop` closes it. Spawn failure,
   setup failure (including unsupported config), monitor failure or abandoned
   reply bypass that context. Existing leaks also possible between audio event
   creation and inner construction (D:984–1015,1082–1121) and on registration
   failure (S:89–106). Use RAII from creation; sample handle counts under faults.

## Capture, scheduling and real-time boundaries

- **High, unreported early loss.** S:735–743,1012–1027: successful Start
  resets the counter, redundant play while running does not. A flag becomes
  `Xrun` only when device position is nonzero **and** prior packet frames
  reach `floor(rate/10)` (4,410 at 44.1 kHz; 4,800 at 48 kHz). Count advances
  before timestamp/data delivery, not by elapsed time. With 512-frame packets
  at 48 kHz, a flagged packet starting at 4,608 is hidden through 5,120;
  a stalled stream may mask flags far beyond 100 ms wall time. Applies to
  restarts and loopback; no deliberate packet discard, no suppressed count.
  [Flags][flags] allow a state transition **or** glitch; [capture GetBuffer][getin]
  supplies no 100 ms exemption. The [Clip View probe](windows-clip-view-integration.md)
  reports a repeatable +27 ms symptom on one setup. That does not establish
  lossless early packets elsewhere; [Signal](windows-signal-integration.md)
  records preservation, not exhaustive validation. Count raw/suppressed flags
  separately, correlate positions and timestamps, flag real gaps even at start.

  `apps/rizzdaw/src/capture/input.rs:31–54,130–145` separately rejects only
  forward excess **over** 5 ms on Windows after a previous accepted block.
  A 96-frame loss at 48 kHz is 2 ms: neither check need report it. Delivered
  input xruns set `failed` before the data callback (`device.rs:122–153`),
  preventing further accepted data; `worker.rs:190–229,279–293,363–370`
  rechecks and can retain a partial WAV. A masked loss can look complete.
  S:1067–1115 has no corresponding render xrun signal.

- **High, inherited packet failure paths.** Normal [capture][getin] and
  [render][getout] GetBuffer/ReleaseBuffer pairs run on B. Both timestamp
  `?` exits after acquisition (S:1054,1093) and unwinding callbacks can skip
  release. Use a same-thread packet guard with defined discard/silence policy.
  `AUDCLNT_S_BUFFER_EMPTY` is success with zero frames and no data pointer
  written; `windows` 0.62.2 `Media/Audio/mod.rs:2437–2439` uses HRESULT `.ok()`.
  The `Err` guard at S:1005–1012 cannot detect that status. Even after a
  positive size hint, check returned frames before using flags/pointers.
  `SILENT` and `TIMESTAMP_ERROR` are not handled explicitly; do not trust
  invalid samples/times for continuity. Exercise these in a test double.

- **Medium, MMCSS is attempted, not assured.** Root `Cargo.toml:52–56`,
  `Cargo.lock:439–442,922–927` select `realtime` and `audio_thread_priority`
  0.35.1. Unchanged S:809–815,854–860,907–921 tries once per run, both
  directions. [Windows helper][priority] uses `OnceLock`, DLL lookup, `Once`,
  [AvSetMmThreadCharacteristicsW][set] task `Audio` and logging; failure falls
  back to `THREAD_PRIORITY_TIME_CRITICAL`. Success discards the promotion
  token; no explicit [same-thread revert][revert] or fallback restoration
  before teardown. Thread exit is not an observed revert. Keep a guard and
  measure teardown priority. If both fail, `context` wraps a Windows error
  (`wasapi/mod.rs:57–85`, `src/error.rs:218–227`), typically `BackendError`,
  **not** necessarily `RealtimeDenied`. Worker emits and continues; app may
  treat this as fatal (`capture/device.rs:133–149`,
  `crates/rizz-audio-io/src/cpal_backend.rs:119–127,298–307`).

- **High for end-to-end RT claims.** Setup allocates endpoint ID, channels,
  handles vector, latch, monitor, callback Arc/Mutex; i24 scratch allocates
  once after boost (S:817–824). Trace checks environment, can allocate, lock,
  print or panic on stderr failure, only at setup/teardown. Rust ThreadId and
  reusable event token surround aggregate drops; no native Release, pointer,
  OS thread ID or count proof. No new heap/lock in the counter arithmetic.
  Existing S:832–845,890–903 clones a service per wake (COM calls, not proof
  of heap allocation); prefer borrows. Command mpsc can free storage. Xrun
  `try_emit_error` uses a mutex and ignores contention failure; this backend
  appears to have one emitter per stream. `emit_error` locks and invokes user
  code under lock (`host/error_emit.rs:11–39`); HRESULT conversion and
  `context` allocate text. App output maps then drops owned diagnostics on B;
  capture queues 1,024, then drops rejected payloads inline and fails. Callback
  captures, scratch and last references can free on worker exit. Keep compact
  facts on the deadline path, retire resources and format off-thread. These
  are backend risks outside the narrower `Engine::process_block` scope of
  SPEC §4.1; offline allocation tests cannot certify the driver loop.

## Upstream disposition

[Master D][masterD]:138–199,892–1098 still obtains clock and flow services
before spawning [S][masterS]:328–480,718–733,776–789, including explicit
loopback. It has changed stream controls, priority handling and xrun API:
S:617,867–872,909–937 skips only the first packet after Start regardless of
position and delivers `CallbackInfo.xrun`. Do not propose the blanket 100 ms
policy upstream. See [local draft PRs](../upstream/cpal/) and [remaining native
checks](T-158-linux.md). No upstream submission or Windows sign-off.

[crate]: https://static.crates.io/crates/cpal/cpal-0.18.2.crate
[oldD]: https://docs.rs/crate/cpal/0.18.2/source/src/host/wasapi/device.rs
[oldS]: https://docs.rs/crate/cpal/0.18.2/source/src/host/wasapi/stream.rs
[traits]: https://docs.rs/crate/cpal/0.18.2/source/src/traits.rs
[lib]: https://docs.rs/crate/cpal/0.18.2/source/src/lib.rs#92
[latch]: https://docs.rs/crate/cpal/0.18.2/source/src/host/latch.rs
[unknown]: https://docs.rs/crate/windows-core/0.62.2/source/src/unknown.rs
[drops]: https://doc.rust-lang.org/reference/destructors.html
[priority]: https://docs.rs/crate/audio_thread_priority/0.35.1/source/src/rt_win.rs
[issue1]: https://github.com/RustAudio/cpal/issues/1302
[issue2]: https://github.com/RustAudio/cpal/issues/1402
[masterD]: https://github.com/RustAudio/cpal/blob/7e5f262ac0fd531dd0dadc6fcd53a92d155e0ed7/src/host/wasapi/device.rs
[masterS]: https://github.com/RustAudio/cpal/blob/7e5f262ac0fd531dd0dadc6fcd53a92d155e0ed7/src/host/wasapi/stream.rs
[capture]: https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nn-audioclient-iaudiocaptureclient
[render]: https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nn-audioclient-iaudiorenderclient
[clock]: https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nn-audioclient-iaudioclock
[service]: https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient-getservice
[getin]: https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudiocaptureclient-getbuffer
[getout]: https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudiorenderclient-getbuffer
[flags]: https://learn.microsoft.com/en-us/windows/win32/api/audioclient/ne-audioclient-_audclnt_bufferflags
[com]: https://learn.microsoft.com/en-us/windows/win32/api/combaseapi/nf-combaseapi-coinitializeex
[sta]: https://learn.microsoft.com/en-us/windows/win32/com/single-threaded-apartments
[activate]: https://learn.microsoft.com/en-us/windows/win32/api/mmdeviceapi/nf-mmdeviceapi-activateaudiointerfaceasync
[notify]: https://learn.microsoft.com/en-us/windows/win32/api/mmdeviceapi/nn-mmdeviceapi-immnotificationclient
[register]: https://learn.microsoft.com/en-us/windows/win32/api/mmdeviceapi/nf-mmdeviceapi-immdeviceenumerator-registerendpointnotificationcallback
[unregister]: https://learn.microsoft.com/en-us/windows/win32/api/mmdeviceapi/nf-mmdeviceapi-immdeviceenumerator-unregisterendpointnotificationcallback
[wait]: https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-waitformultipleobjectsex
[set]: https://learn.microsoft.com/en-us/windows/win32/api/avrt/nf-avrt-avsetmmthreadcharacteristicsw
[revert]: https://learn.microsoft.com/en-us/windows/win32/api/avrt/nf-avrt-avrevertmmthreadcharacteristics
