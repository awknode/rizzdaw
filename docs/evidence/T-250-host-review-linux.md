# T-250 · Linux independent Astra review · Forge host

**Request changes.** Reviewed `9ad1d12`, `9ebe877`, `1224cae` at `6510dd5`.
This covers the score worker, track duplication and host integration. The
[standalone verdict](T-250-review-linux.md) at `6811286` stands. Locations
below are in `crates/rizz-engine` unless qualified; repros are static traces.

## Findings

1. **Blocker — the swap test cannot resolve `submit_plan`.**
   `tests/forge_score.rs:4–12,169–205` calls it on `&mut EngineHandle`.
   Only the trait impl supplies it (`src/handle.rs:86–89`); `common::*`
   doesn't import the trait. Expect E0599 from `cargo test --locked -p
   rizz-engine --test forge_score --no-run`. Import
   `rizz_core::engine_api::EngineCommandSink` in the test.
2. **High — rejected wrappers can play a different instrument instead of
   their WAV.** In the DC fixture at `tests/forge_score.rs:169–190`, also
   put a valid top-level `org.rizzdaw.pattern` on the wrapper, with an empty
   notes array. `src/forge_score.rs:215–218` rejects it, but
   `src/plan.rs:978–1004,1387–1401` sends the same clip through normal
   pattern detection. `src/synth.rs:63–90,106–130` accepts the empty pattern;
   the synth wins over DC. Disabled and opaque slots also reach that path
   without even attempting `read`. Force media-only scheduling for score
   wrappers, including the hosted-pattern branch. Compare both channels to
   a bare WAV with the same placement/trim; keep unrelated clips unchanged.
3. **High — nested identity validation is incomplete and order-dependent.**
   `src/plan.rs:913–918,944–958` seeds only ordinary ClipIds and visits
   enabled slots in route order. `src/forge_score.rs:124–135,227–229`
   commits IDs before patch approval. Set `/clips/0/id` to the slot's UUID:
   `read` accepts a collision forbidden by the shared UUID namespace in
   `crates/rizz-core/src/validate.rs:129–147,191–225`. Or give A and B
   distinct wrappers/devices but one shared nested ID. With `ApprovedPatch`
   and A's syntactically valid but stale key, A reserves the ID then falls
   back; B falls back too. Put B first and it plays live. Disabling A also
   hides the collision. Preflight project-wide identities before source
   selection; quarantine ambiguous owners consistently. Use that preflight
   for duplication too: `apps/rizzdaw/src/session/arrange/duplicate.rs:151–157`
   checks the selected score against ordinary clips alone.
4. **Medium — detached scores duplicate with stale IDs.** Remove a modeled
   slot with `SetNativeInstrument { slot: None }` (core `edit/mod.rs:503–518`
   leaves the wrapper). Duplicate the track. `duplicate.rs:106–110,218–239`
   guards only the track extension and remaps only when a slot exists.
   `copy_clip` gives the wrapper a fresh ID but copies the old score device
   and nested IDs verbatim. Refuse an orphan score atomically unless it can
   be safely rebound; test unchanged document and undo depth on refusal.
5. **Medium — the byte limits are checked on normalized data.**
   `src/forge_score.rs:76–82,128–131,215–223` parses up to 1152 KiB of
   wrapper JSON into a map, then measures a reserialization of the score
   and each typed entry. In a small valid fixture, pad the first entry with
   131072 spaces inside its object, or the score with 1048576 spaces.
   Both fit the outer allowance and collapse before the respective checks.
   Enforce the V0 raw UTF-8 limits at ingestion, before normalization;
   worker checks on a `Value` alone cannot establish them.

## Execution path and boundaries

- The worker validates nested clip arithmetic, media references, rate and
  pattern shape, counts encoded notes before trimming, stably sorts placed
  onsets across clips and assigns up to 32 reusable lanes. Original signed
  ticks survive trim. With an approved source the ordinary schedule is empty.
  `src/plan.rs:1127–1148,1274–1312` reserves positions and accounts for
  intrinsic latency once; `src/render.rs:309–345` renders before input
  summation and inserts. The current node reports zero latency. Test a
  delayed parallel path and nonzero intrinsic latency when available.
- Loop splits fill absolute positions; stopped frames carry −1. Handover
  matches TrackId and DeviceId, then delegates compatibility, box swap or
  chase to the node (`src/render.rs:463–476`). Skipped plans need no Forge
  owner since each draft builds a node. No new callback heap operation,
  destruction of owned storage, lock, I/O, logging or panic path found by
  inspection. Exercise wraps, seeks, negative transfers and retirement
  pressure under the allocator guard after fixing the test.
- **Deliberate opt-in boundary:** `src/adapters.rs:69–81` refuses by default;
  `crates/rizz-persist/src/mapping.rs:42–52` defaults to opaque preservation.
  Only tests opt in. The duplicate's copied digest needs the planned worker
  refresh. Production registry/digest/media verification, compatibility
  printing, freeze, and exact full-graph range replay with the 600 s guard
  are separate integration work. `OfflineRenderer::start_at` alone is a
  seek. The test factory's constant key is not verification of a print.

## Handoff

Static review complete for CR-014, R-RT-01–03 and R-ENG-01–06; artifact:
this report only. `git show --check 9ad1d12 9ebe877 1224cae` exited 0.
`git grep -nE 'fn accepts_forge|\bfn forge_patch|check_prefix\(' -- '*.rs'`
found defaults and test use only for activation and prefix checks. No builds,
tests, allocator runs, renders, timing or platform gates run (review scope).
No contract changes or dependencies requested. Lead: fix and regress the
cases above before host acceptance. I did not access forbidden sources (§0.2).
