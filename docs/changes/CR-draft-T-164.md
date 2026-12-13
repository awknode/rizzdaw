# T-164 · Typed arrangement sources and routing

**Status: Proposed — needs owner acceptance** (2026-12-13; no approver).
Experimental branch only. No allocation of a CR number or authority to merge.

## Reason

T-164, R-P2-02/04/05, R-FILE-02/04, R-MEDIA-02, R-DOC-01/02,
R-RT-01 and R-ENG-06. A headless note or instrument edit can leave a
perfectly intact WAV that no longer represents the notes. The editor,
compiler and older readers can then disagree about what plays. Repeated
untyped parsing also obscures graph and take ownership invariants.

## Old behaviour

`Clip` references a `MediaId`; `Track` carries devices, clips and mix
controls. A v1 reader sees clip `org.rizzdaw.pattern`, `org.rizzdaw.freeze`,
`org.rizzdaw.comp.v1` and track `org.rizzdaw.mix` through CR-002 opaque
fields. A live native source replaces audio at compile time. Freeze and
older readers play audio. Comps are rendered as later-wins audio overlays.
`MediaRef::content_hash()` authenticates the bytes, not their recipe.

## New behaviour

Proposed **core** API after approval (names illustrate signatures):

```rust
impl Clip {
    pub fn pattern(&self) -> Option<&MidiPattern>;
    pub fn comp(&self) -> Option<&CompRegion>;
}
impl Track { pub fn routing(&self) -> &MixRouting; }
impl MediaRef { pub fn render_key(&self) -> Option<&Blake3Hex>; }
// EditCommand variants:
// SetPattern { clip: ClipId, pattern: Arc<MidiPattern>, backing: Option<Arc<MediaRef>> }
// SetRouting { track: TrackId, routing: Arc<MixRouting> }
// SetComp { track: TrackId, takes: Vec<ClipId>, regions: Vec<CompRegion> }
```

* `MidiPattern`: native synth instrument (stable tone ID or validated
  Inspire patch), live/frozen mode, grid, scale, root, bars and shared
  ordered notes `(start, duration, key, velocity)`. Validate version, 1–16
  bars at 960 PPQ, ≤4096 notes, positive duration inside the pattern, key
  0–127, velocity 1–127 and supported scale/step. Use checked absolute
  endpoint conversion with native trim offsets. Retain compiler limits
  (32 lanes/clip, 256 concurrent, 65536 notes); unsupported data keeps
  audio and must surface a warning. Track voice edits propagate to clips.
* `MixRouting`: Track, Group bus, Echo or Room return; main to master or
  Group, optional post-fader send to another bus/return (−60..0 dB),
  optional control-only sidechain from a track (0..24 dB duck), absolute
  ordered automation for volume, pan and cutoff. Validate roles, ranges,
  unique IDs, no self, duplicate destination or cycle including control
  edges. Deleted endpoints warn and fall back to master/disabled. Stable
  topological sort, solo isolation and compensated delay lines as today.
* `CompRegion`: overlay and take `ClipId`, half-open tick span from the
  overlay. Only bind to an earlier same-media pass of the equal-placement
  stack on that track. No overlapping/out-of-range regions. Gaps use the
  last take; preserve ordinary clips for detached copies or invalid stacks.
  Derive cuts from original native offsets. Never mix a take twice.
* Pure edits validate before publishing a new `Arc<Document>`; batch
  linked edits, media insertion and comp cuts into one undo step. Copy
  shared pattern/routing payloads; a split cannot inherit overlay identity.
  Undo/redo restore the exact snapshot including render keys and opaque
  fields, then recompile. Resolve IDs, parse/validate, hash and allocate
  off RT. Keep plan handover and callback ABI unchanged.

Until acceptance, use non-core projections in engine/UI/persistence with
existing snapshot ownership and edit paths. No new public core types or
shadow mutable model. Move the value types and validated commands into
core only with the integrator's CR. Keep DSP and JSON codecs outside core.

## Compatibility impact

Propose project `schema_version` **1 → 2**, not a container, preset or
application release bump. Promote the namespaced wire fields in place;
do not write a second copy that can drift. Pure 0 → 1 → 2 migration keeps
IDs, ordering, unknown fields including nested values and media untouched.
Old backings have unknown provenance: never stamp them just by opening,
editing, migrating or saving. Stamp a new render on its media with a
domain-separated BLAKE3 of canonical full pattern including instrument,
tempo, native rate and WAV digest. Compare per clip on open, including
shared media. Warn on missing, malformed or stale keys; use the existing
live/frozen source choice. Re-render explicitly to repair. This detects
staleness, not malicious tampering or renderer equivalence.

CR-002 remains binding: opaque fields follow snapshots, modeled values
win over stale compatibility maps. Refuse unsupported destructive edits.
Newer schemas open read-only where representable. Existing exhaustive
command matches require updates at core adoption. 0.1.0 can open a
representable newer file read-only, may reject newer devices, ignores
live/routing semantics and may hear stale backing. Share rendered audio
or retain original v1 projects; no down-save guarantee.

**Rollback:** test on copies with media, retain originals and autosaves.
Drop the isolated commits and reopen the originals in the prior build;
recover post-upgrade work in a matching build and bounce before reverting.
Do not relabel files, overwrite originals or silently rebuild backings.

## Affected crates and tasks

Core T-02/T-17 (owner), persistence T-12/T-34, engine T-13/T-53/T-64,
UI/desktop T-22/T-66, CLI T-24/T-74, T-164 and project generators.

## Checks to rerun

`./scripts/check.ps1`, persistence fault injection, journeys J-3/4/6/7,
all legacy/example migrations and renders, Afterglow PCM24 reference,
Mix Map, Live MIDI, Create, freeze/thaw and stale open in CLI and desktop.
See `docs/evidence/T-164-linux.md` for scope and pending native checks.
