# T-247 · Linux independent Astra review · catalog and clocked Pump

**Request changes.** Reviewed `c77487f` and `a147a8a` at `6510dd5`.
The [Pump DSP review](T-247-review-linux.md) stands. These are static host
traces, with paths relative to `crates/rizz-engine/src` unless qualified.

## Findings

1. **High — keyed Pump primes on PDC padding.** In the muted pre-key case
   from `../tests/clocked_effects.rs:73–98`, move the unit hit to frame 0,
   keep hard-left 0.5 DC and 100% depth, set `smoothing_ms=5` at 48 kHz.
   Compare with a 337-frame delay inserted before Pump using the factory at
   lines 101–117. `plan.rs:1287–1304` correctly delays the key too, but
   `render.rs:211–225` processes all 337 leading zeros. Even with automation,
   `automation.rs:362–370` only suppresses overrides at −1, not processing.
   `crates/rizz-dsp/src/pump.rs:293–310,313–349` primes gain at unity, so
   the first aligned sample is **0.497921 instead of 0**. Without latency
   the first target snaps to zero. An initial depth lane differing from the
   slot value can also introduce a spurious 20 ms ramp. Advance the alignment
   delays but skip unprimed positions in both keyed wet paths, keeping key
   indices aligned. Compare compensated output against the zero-delay render.
2. **High — changing history capacity bypasses an unchanged Pump.** At
   48 kHz/120 BPM run 0.5 DC through a 337-frame delay then 100% quarter
   Pump, with a further 64-frame delay on master. At input frame 24337
   append a *disabled* Pump after the master delay, keeping existing IDs.
   `plan.rs:1094–1104,1127–1138` increases history from 337 to 401.
   `render.rs:463,596–598` carries both delay processors, but
   `rt.rs:171–191` transfers no positions across a resize. The track Pump
   gets −1 for 337 real frames; `crates/rizz-dsp/src/clocked.rs:51–53`
   returns dry. At output frame 24401 the beat is **0.5 instead of 0**.
   Preserve the recent valid suffix with a bounded RT-safe handoff, including
   wraps. A bypass-only edit should null against uninterrupted playback.
3. **Medium — in-flight positions change musical meaning on a tempo swap.**
   Same track, no master delay, switch 120 → 150 BPM at frame 24337.
   `engine.rs:124–160` remaps the head to 19470 but equal-length history
   transfers old sample numbers. `render.rs:200–209,337–345` passes only
   the new map. Delayed frame 24000 was exactly beat 1, but now reads as
   1.25 beats. The standard curve gives **0.277778 instead of 0** on 0.5 DC,
   then jumps back toward the beat after 337 frames. Carry musical time or
   map provenance with pending positions; regress phase and depth automation
   across a tempo edit with an upstream delay longer than a block.
4. **Medium — a reserved kind can still be inserted by rack preset.**
   In a valid active audio rack preset replace a stage with
   `{"kind":"squash","enabled":true,"params":{}}`. The new enum decodes;
   `music_rack.rs:138–155` checks availability only indirectly for entries
   in `params`, so an empty map passes. `apps/rizzdaw/src/session/rack.rs:33–50,97–123`
   allows Load and Apply. Expansion creates the slot (`music_rack.rs:308–316`);
   playback warns and passes through (`plan.rs:1576–1595`), while CLI export
   aborts on that warning (`apps/rizzdaw-cli/src/render.rs:171–177`). Check
   each stage kind before iterating its parameters. Reject unavailable preset
   insertion and keep unsupported existing project data opaque.

## Dispatch, RT and evidence limits

- CR-016 order, labels, type strings and both schema lists agree. The 16
  established kinds plus Pump are offered; seven remain reserved. The CLI
  insert enum is enforced before editing (`agent/edit.rs:330–341`,
  `agent/catalog.rs:231–255`); CLI chains also check empty descriptor tables.
  GUI playback (`apps/rizzdaw/src/audio.rs:470–475`) and CLI export use
  `DspProcessorFactory`, which creates the typed instance before ordinary
  dispatch. Clockless `create_builtin(Pump)` deliberately errors. No new
  compile blocker identified here; see the separate T-250 test import.
- For a stable map and history, unkeyed spans split on actual delayed
  discontinuities, including loop wraps. Automated frames use preallocated
  scratch. Explicit v2 device keys use graph dependencies, compensated pre/post
  taps and the same instance. Key changes and keyed seek reset the detector;
  compatible processors and bypass state move by swap. No new callback heap
  operation, destruction of owned storage, lock, I/O, logging or panic path
  found. Delayed iteration is capped to the current block; corresponding key
  slices cover the same length.
- Follow-up for telemetry: `clocked.rs:27–30` constructs a default Pump and
  retains no reader from `Pump::new_with_meter` (`pump.rs:215–221`). Wire
  that reader through compatible swaps for X9. The host tests cover loop
  partitions, a zero-delay key and delayed **unkeyed** automation separately.
  Run the combined cases above at 64/256/480/512/4096 under the guard.

Static review complete for CR-016, R-RT-01–03 and R-ENG-03–06; artifact:
this report only. `git show --check c77487f a147a8a` exited 0.
`awk 'BEGIN {print 0.5*exp(-1/240), 0.5*(1-(1-0.25/0.75)^2), (24000+337)*120/150}'`
returned `0.497921 0.277778 19469.6` (reference arithmetic only). No builds,
tests, allocator runs, audio measurements or platform gates run (review scope).
No contract changes or dependencies requested. Lead: regress the PDC swaps,
key priming and preset admission. I did not access forbidden sources (§0.2).

## Independent static re-review · `65edc6e` at `060d30a` · finding 4 only

**Approve the rack admission fix.** Replace a valid filter stage in a rack
preset with `{"kind":"squash","enabled":true,"params":{}}`.
`crates/rizz-engine/src/music_rack.rs:138–145` now rejects the empty
descriptor table before examining `params`. The same guard applies to
disabled stages. GUI Load and Apply both validate before committing
(`apps/rizzdaw/src/session/rack.rs:46–50,102–111`). For existing unsupported
project data, `MusicRack::read` fails and `expand` skips the rack without
rewriting the extension or constructing unavailable processors (164–180,
251–257). Pump has descriptors and remains eligible.

`crates/rizz-engine/tests/rack_admission.rs:6–29` checks a valid empty-map
filter and rejection by label of every descriptorless wire kind. `git diff
--check 65edc6e^ 65edc6e` exited 0. The supplied `c550b5d` log predates
this test. No independent Cargo or runtime checks; the integrated `060d30a`
batch was pending. Findings 1–3 remain outside this re-review. I did not
access forbidden sources (§0.2).
