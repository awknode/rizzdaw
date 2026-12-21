# T-215 · Q7 recording acceptance review (Linux, static)

Reviewed `bc0699a..e404046` on `task/T-215-nl-q7`; Q7 in
`docs/next-level/q-foundation.md` and `verification.md`. Static inspection
only. **Verdict: changes required before integration.**

## Findings

1. **Out-of-lease edit / target wiring (high).** Q7 owns only
   `tests/journeys/` (`dispatch.json`), yet `e404046` edits
   `apps/rizzdaw/src/capture/worker/tests.rs` to `#[path]`-include
   `tests/journeys/punch.rs`. The standalone journeys target neither declares
   nor runs `punch.rs`; its tests only run when `rizzdaw`'s private `worker`
   unit-test module is compiled. Running `tests/journeys` alone misses the
   punch assertions, and workspace format/clippy coverage depends on the
   `#[path]` include. The include also couples a journeys file to private
   `Plan`/`Tap`/`FileSink`/`Saved` internals plus `worker/tests.rs` private
   `fixture`/`finish`/`samples` through nested `use super::*`; this is
   brittle and outside the owned path.
2. **No null/fake capture-device journey (high/acceptance gap).** The punch
   tests call `Tap::packet` and `FileSink` directly with a hand-built `Plan`,
   `Live` and ring, bypassing `worker::record`, `Recorder`, CPAL and any
   null/fake capture device. The GUI test launches with `null_audio` (output
   only), arms "Overdub here" and checks the transport seek; it never starts
   a take. Thus no test drives punch recording end-to-end through the
   requested null/fake capture path.
3. **Assertions mostly match actual APIs, but are narrower than the claim.**
   `punch.rs` constants match `Plan::new`/`Window` (bar 3 tick 7680 =
   192,000 frames; 15,360 ticks × 25 = 384,000 frames; 4 passes × 384,000),
   `Part.silence` and sidecar JSON (`pass`, `tick`, `rate`, `frames`,
   `part.silence`) match `FileSink`. Count-in rejection is verified by
   negative marker samples; clean `.take.json` absence matches the writer's
   omit-when-default rule. The gap test injects an explicit `lost` count
   (not timestamp split). The GUI test checks `target.at == 15_360`,
   `phase == "Ready"`, track latch and `engine.position_samples == 384_000`;
   it does not check a recorded take or the destination frame 192,000 itself
   (that is covered in `punch.rs`). No definite compile/API mismatch found
   statically, but lead still owns compilation of both targets.

## Checks

- `git diff --check bc0699a..e404046` → exit 0.
- Static inspection only; no builds/tests run (per review instructions).
  Lead must compile `rizzdaw` lib tests and `tests/journeys --features gui`,
  and be aware the latter alone does not execute `punch.rs`.

**Clean-room attestation:** I did not access forbidden sources (§0.2).

## Independent Astra re-review · `bc0699a..28f3cfb`

**Verdict: Q7 technical acceptance met; confirm app ownership before merge.**
Rechecked `9c5643b` findings against the revised code. `gui.rs` now includes
`punch.rs` in the standalone GUI suite; private worker tests are self-contained.
The remaining scope issue is explicit: `dispatch.json` lists only
`tests/journeys/`, while Q7 now also changes `apps/rizzdaw` (manifest,
capture, Studio and unit tests). The integrator should confirm that extension.

- `gui` activates the optional app dependency with non-default `journey-capture`.
  Fake input is skipped by serde and requires explicit configuration on a
  writable, idle null-audio session. Ordinary preferences still select hardware.
  The fake bypasses CPAL input and monitor output, pumping at most 4,096 mono
  frames per writer iteration through the real Tap, ring and file sink. No new
  engine callback path or detached producer. Stream/source drop precedes output
  teardown and finalization; Recorder joins on poll or stops and joins on drop.
- Six punch cases cross Off/1/2 bars with clean/explicit loss. At 120 BPM and
  48 kHz each checks four imported clips at frame 192,000, each 384,000 frames,
  zero offsets and every WAV sample against an independent ramp excluding the
  negative lead. Clean means no sidecar; loss means one exact four-entry JSON
  report and 37 zeros at pass-one offset 192,000. This tests reported loss,
  not detection of device clock discontinuities.
- The real arrangement menu click checks bar 5, lane, seek and no edit before
  capture. Delivery adds one clip on that lane at frame 384,000 with a 96,000-frame
  WAV and one undo entry. **GUI boundary:** `studio.rs::JourneyCapture::start`
  re-arms the copied target in a separate Studio on the same Session. Punch uses
  a preconfigured loop; recording settings, start and latch are programmatic.
  These tests do not prove panel control wiring or continuity of the app's own
  armed Studio through Record.

`git diff --check bc0699a..28f3cfb` → exit 0. Supplied
`/tmp/opencode/nl1-8894eaf/T-215-capture.log` reports 3 filtered-selection
worker tests and 2 GUI journeys passed, zero failures (344 and 16 filtered
out respectively). Its parentheses warnings predate the cleanup at `28f3cfb`;
this is not a fresh HEAD run. No Cargo or hardware checks run by this reviewer.

**Clean-room attestation:** I did not access forbidden sources (§0.2).
