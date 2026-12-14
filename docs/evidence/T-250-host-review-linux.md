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

## Independent static re-review · `060d30aa390fffa1000dd05ec5d2a442747d1f6e`

**Request changes.** Findings 1, 2 and 4 close. The original object-form
identity and byte-padding repros now behave correctly on first read, but
findings 3 and 5 have remaining cases. The new JSON feature also affects
projects without Forge. All repros below are static predictions.

1. **Closed — swap test.** `c550b5d` imports `EngineCommandSink` at
   `crates/rizz-engine/tests/forge_score.rs:5`. The supplied earlier log
   includes the successful `engine_renders_the_live_instrument_or_the_print_exactly_once`.
2. **Closed — WAV fallback.** `1df869b` makes `SynthBudget::parse`
   (`src/synth.rs:63–69`) decline any wrapper containing the score key,
   including when its value is null. This is shared by hosted note extraction,
   synth scheduling and instrument rack layers. The new regression at
   `tests/forge_score.rs:236–276` compares both DC channels bitwise with
   a bare WAV for absent, disabled and rejected slots plus an empty pattern.
3. **High — positional entries evade identity preflight.** `e3d37f2` and
   `d581517` now check project IDs, all ordinary entity types and repeated
   v1 source IDs before eligibility (`src/forge_score.rs:227–274`,
   `src/plan.rs:935,969`). The shared-ID stale/disabled order permutations
   and the device/media UUID cases are covered. However, take the two-track
   fixture at `tests/forge_score.rs:195`, enable both, use approved keys and
   replace one entry object with its values as an array in declaration order:
   `[id,media,nativeRate,start,length,sourceOffset,gainDb,fadeIn,fadeOut,fadeShape,name,color,passthrough]`.
   Serde accepts this for `Entry` (38–52,328), but projection to the one-field
   `Identity` leaves trailing elements, so lines 254–259 silently skip it.
   Both tracks can activate with the same nested ID. See pinned serde_json
   `src/de.rs:1072–1088,1954–1965` for sequence handling. Require object
   shape before accepting any entry and share that check between both reads.
4. **Closed — detached duplication.** In `apps/rizzdaw/src/session/arrange/duplicate.rs:19–32,159,233–241`
   a score without a validated replacement now fails before the edit batch.
   The modeled path uses the same project preflight. `tests.rs:122–142`
   exercises copying either owner of an ambiguous detached print, checking
   unchanged document and zero undo entries.
5. **Medium — raw limits work on input but quarantine is lost on resave.**
   `d581517` checks borrowed slices before `Wire` decode (107–123,324–328).
   `060d30a` checks raw JSON per track before lifting, including decompressed
   containers (`crates/rizz-persist/src/project.rs:192–205`,
   `project/score_bounds.rs:43–65,91–97`). Both original padding cases are
   covered on JSON input. Extend `tests/native_slot.rs:75–88`: compact-encode
   the padded load with its extensions and `Known`, then decode with `Known`.
   The first track now lifts: blocking was local to `CheckedCodec`, and
   `mapping/passthrough.rs:41–49,310–315` discarded padding. With atomic save,
   the reopened modeled slot differs from the opaque snapshot, so verification
   should fail before replace (`save.rs:295–301,379–389`, `mapping.rs:281–290`).
   Preserve the rejected representation or durable ineligibility through an
   unrelated edit and verified save. This repro needs an opting-in codec;
   production still declines Forge. `decode_json_value` has no original bytes.

**High — CR-002 opaque JSON changes even with `NoCodec`.** Both manifests
now enable `serde_json/raw_value`. Add an unknown field to an ordinary clip
in a small project: `"vendor":{"$serde_json::private::RawValue":"42"}`.
`project.rs:194–196` parses into `Value`. In locally cached serde_json
1.0.157, `src/raw.rs:358,492–525` and `src/value/de.rs:125–145,1361–1366`
classify that first key specially and parse the string as JSON. The vendor
object becomes the number `42` before passthrough capture; a non-JSON string
instead fails decoding. Verification compares an already altered snapshot.
Avoid changing ordinary `Value` semantics for byte counting; regress literal
unknown-object equality in both formats, independently of Forge activation.

`git show --check c550b5d 1df869b e3d37f2 d581517 060d30a 65edc6e` exited 0.
Inspected `/tmp/opencode/nl1-8894eaf/engine-c550b5d.log`: 162 passed, two
ignored, zero failed; four Forge score tests and a completed strict engine
Clippy run. That predates the subsequent fixes. Integrated `060d30a` batch
pending; no independent Cargo, tests or renders. I did not access forbidden
sources (§0.2).

## Final independent static re-review · `23a456b2e21fee0ae564c4cbe797825113881090`

Reviewed `414268d83b98b4a82b89373b98ffdaf90b95b492` and `23a456b`.
**Request changes on persistence (finding 5).** The positional-entry and
ordinary vendor-key defects close. The padded title-edit case now works by
inspection, but combining a rejected print with normal Studio data can block
both save and autosave. Repros below are static predictions, not test runs.

### Closed and verified by inspection

- **CR-002 ordinary passthrough.** `git grep -nE 'raw_value|arbitrary_precision' -- '*Cargo.toml'`
  exited 1 (no matches). The root pins serde_json 1.0.157; engine and
  score-wire use workspace defaults, persist adds only `float_roundtrip`.
  The cached crate defaults to `std` (`Cargo.toml:63–71`); its special
  `Value` branch (`src/value/de.rs:131–145`) is feature-gated. The vendor
  objects containing `"$serde_json::private::RawValue"` with `"42"` or
  `"not-json"` stay literal. `crates/rizz-persist/tests/native_slot.rs:110–129`
  covers both formats. `src/project/score_bounds.rs:12–34,139–182` selects
  only direct clip score fields and leaves ordinary vendor data alone.
- **Finding 3.** `crates/rizz-score-wire/src/lib.rs:24–57,65–103` measures
  token spans, checks the 1 MiB score, 128 KiB entry and 256-entry ceilings,
  and rejects positional entries before typed decoding. Lines 109–124 cover
  escapes, tuples and the inclusive entry limit. In `crates/rizz-engine/src/forge_score.rs:92–112,233–249,313–317`
  both ID preflight and live admission call `raw_score`; the prior tuple
  cannot reach `Wire`. `23a456b` keeps a single document-wide preflight if
  any native slot exists, before testing enabled status (`plan.rs:931–936,962–968`).
  Persistence alone is a byte guard, not a shape validator for small scores.
- **Original padded repro.** In `crates/rizz-persist/src/`, `project.rs:185–200`
  checks the original or decompressed bytes and restores rejected tokens by
  clip ID after decoding. `project/score_bounds.rs:59–127,139–182` puts the
  original text back on the clip and splices it into output before compression
  (`project.rs:80–106`, `save.rs:295–318`). The two padded title edits in
  `tests/native_slot.rs:76–107` can use the exact snapshot comparison.

### Remaining cases · paths relative to `crates/rizz-persist/src/`

1. **High — Studio side data blocks verified save and recovery (R-FILE-02/03).**
   In either padded fixture, load with `NoCodec`, add `"org.rizzdaw.studio":1`
   only to `loaded.extensions.extensions`, then `save_atomic` with that map
   and `NoCodec` in each format. This mirrors desktop detachment and capture
   (`apps/rizzdaw/src/session.rs:349–353,539–543`, `project.rs:364–409`);
   recovery also calls `save_atomic_checked` (`autosave/session.rs:222–228`).
   Reopen embeds Studio, so `doc == loaded` fails. The second comparison in
   `mapping.rs:281–290` merges the side data but repacks every clip through
   `Value` (`mapping/passthrough.rs:41–58,225–245,310–315`). It compares a
   compact score against the restored padded text. `Passthrough` equality
   includes that text (`rizz-core/src/document.rs:295–297`). Expect
   `VerifyMismatch` before rename (`save.rs:346–351,381–392`), leaving the
   old target intact. Preserve rejected spans in the merged comparison
   snapshot too; keep the independent semantic and raw checks.
2. **Medium — pretty export can itself cross the limit.** With `NoCodec`
   and no side supplements, use the compact fixture at `tests/native_slot.rs:67`
   with `{"name":"…"}` containing 131061 ASCII `x` characters (131072 bytes
   including syntax). The entry fits exactly. `save.rs:298–308` pretty-prints
   `.rizz.json`; `project/score_bounds.rs:147–158` returns those bytes with
   no live or previously rejected score. The larger entry is now rejected
   and restored verbatim on verification (36–38,79–115). Neither the original
   nor the repacked snapshot contains this indentation, so verification fails.
   Keep an opaque score compact when formatting alone would change eligibility.
3. **Medium — an ambiguous input can still lose the rejected bytes.** Repeat
   the backing clip's `id` field with the same UUID in the padded JSON.
   `field(clip, "id")` fails before recording the token (`project/score_bounds.rs:27–29,62–71`).
   `projection_ok = false` prevents lifting on this read, but `restore` has
   nothing to restore (79–82,121–127). The ordinary `Value` parser collapses
   repeated keys (`serde_json` `src/value/de.rs:136–144`). Save with `NoCodec`
   and reopen with the fixture's `Known`: the now-compact first track can
   lift. Refuse ambiguous score-bearing input or preserve its ineligibility
   across saves. This last lift requires opt-in; production still declines it.

`git show --check 414268d 23a456b` and `git diff --check cf42202..23a456b`
both exited 0. Evidence only. No builds, Cargo, runtime tests, fault injection
or platform gates run (static scope). No contract or dependency requests.
Lead: regress the three cases before acceptance. I did not access forbidden
sources (§0.2).

## Final persistence verdict · `af2423241df19accbbaaebeb2a57bfb6ceece790`

**Approve on static review.** `abc369d516ac8f93678295cb4ea08078165ae08d`
adds the three regressions; `af24232` closes all three. No further CR-002
passthrough or verified-save blocker found. Paths below are in `crates/rizz-persist/`.

1. **Studio detachment.** `tests/native_slot.rs:115–148` supplies the side
   map directly. Traced actual desktop detachment (`apps/rizzdaw/src/session.rs:349–353,539–543`):
   `src/mapping/passthrough.rs:71–85` moves only the project key. On comparison,
   lines 310–319 now repack the merged clip with its original rejected score
   token, using the same replacement as reopen (`src/project/score_bounds.rs:53–78,116–140`).
   Save and recovery share this check (`src/save.rs:280,346`, `src/autosave/session.rs:222`).
2. **Exact-budget pretty JSON.** `tests/native_slot.rs:150–173` exercises
   131061 ASCII bytes plus 11 syntax bytes with `NoCodec` and `Known`.
   Both writers call `for_save` (`src/project.rs:93`, `src/save.rs:308`).
   Previously rejected spans take precedence; otherwise only the expanded
   score is compacted and a still-rejected live score fails serialization
   (`src/project/score_bounds.rs:162–219`).
3. **Repeated backing clip `id`.** `src/project.rs:185–200` and
   `src/project/score_bounds.rs:12–34,85–114` check original score-bearing
   bytes even below 128 KiB. A repeated decoded key now propagates
   `InvalidValue` before slot lifting, including after container decode.
   `tests/native_slot.rs:175–191` covers both codecs with and without padding.

Embedded fields still beat stale supplements. Only the direct score token
is replaced. Verification still requires both snapshot equality and independent
re-encoding without side data before rename (`src/mapping.rs:281–290`,
`src/save.rs:346–351,379–393`). `git show --check abc369d af24232` and
`git diff --check abc369d^..af24232` exited 0. No builds or tests run;
integrated tests pending. I did not access forbidden sources (§0.2).
