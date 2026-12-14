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
