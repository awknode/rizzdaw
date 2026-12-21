# Writepass independent static review

- **M5 b86e600, 95cfc01, a29693a**: the catalog validator separates legacy
  lane + points from target + exactly one source. Local UUID/unique label,
  enabled continuous descriptor and engine Owner checks precede append;
  follower validation includes outputs, sends, ducks and device keys. The
  nested source schema is only discovery: strict engine decoding is essential.
  Expansion counts boundaries plus the inclusive endpoint before allocating
  points (1024 cap), rejects subdivisions shorter than a tick, restarts
  ramps after period minus one, and clears on empty explicit points.
  **Integration risk:** device edits check track-local Lanes, not the Flow
  compiler's project-wide 64-lane ceiling. Adding lane 65 across tracks can
  produce an accepted edit whose lane or a later track is skipped at playback.
  Check project admission before publishing. Descriptor checks alone also
  don't establish processor availability or active rack consumers.
- **V8 258531f**: explicit trusted reader checks path/hash around open,
  re-verifies modeled slots and rejects residual opaque Forge fields. Poll
  checks epoch, generation, Arc identity, source, dirty and saving state.
  A file replaced after the final worker hash but before poll is not detected
  by that guard. Consume once, drop superseded receivers and retain origin
  conflict checks. Dropping the receiver doesn't stop an in-flight read;
  bound overlapping requests in the caller. No automatic trust inferred.

Review only; no CLI or reader execution claimed. I did not access forbidden
sources (§0.2).
