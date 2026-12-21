# T-276 · Forge registry and draft handoff

## Discovery

Use `rizz_dsp::forge::params::{V1, Registry, Taper, RATE_PATTERNS}`.
`V1.descriptors()` enumerates 394 exact scalar keys. `V1::get(key)` supplies
physical min/max/default, unit, taper, smoothing metadata and help. Wire
values for Linear/Log are 0…1 (`normalize`/`denormalize`); integers use their
physical range. Choice defaults are zero-based indices. Emit JSON booleans
when `is_boolean()` is true, otherwise exact choice strings. Table choices
come from the immutable recipe catalog. Reject unknown keys and never save
`ParamId`.

Families: two oscillators and filters, three envelopes, four LFOs including
32 value/glide pairs each, eight macros, sixteen occupied-slot depth controls,
voice mode, polyphony, glide and filter routing. The four `RATE_PATTERNS`
are structural objects validated by `modulators::rate_pattern`. They require
sync. Free origin requires free Hz; global LFOs require transport origin.
FM, ring, sub, noise and internal FX have no active patch bindings here.

`V1::destination` admits exactly the V8 prefix in ID order: `filter1.cutoff`,
`filter2.cutoff`, `osc1.pos`, `osc2.pos`, `osc1.level`, `osc2.level`,
`glide.time`. No route can feed a global LFO. Other scalar edits are patch
settings; 5 ms continuous metadata does not imply live automation support.

## Dispatcher contract

Call `rizzdaw_cli::forge_edit::patch(previous: Option<&str>, action: &serde_json::Value) -> Result<String, String>` on a worker after duplicate-safe action
decoding and track resolution. Supply the current slot's raw JSON, or `None`
for a new draft. Validate the existing raw patch even on preset reset. The
engine's typed binder checks 128 KiB before parsing and rejects duplicate
decoded fields before conversion to a generic map. The caller retains the
original project on error.

```json
{"op":"forge","track":"Bass","preset":"Wobble 1/8T","set":{"filter1.cutoff":0.35},"route":[{"slot":2,"source":"lfo1","dest":"filter1.cutoff","depth":0.6}]}
```

An explicit preset starts over using the J1 single-unison sweep. Only
`forge_edit::WOBBLE` is selectable pending V12. Saved preset text is provenance;
reopening uses the expanded overrides and v1 defaults. Otherwise merge `set`
into existing overrides. Omitting `route` retains assignments; supplying it
replaces all 1–16 slots and drops prior `matrix.S.depth` overrides. `[]`
clears. New normalized overrides apply last to occupied slots. Route depth
itself is signed −1…1. Errors reference input indices before sorting by slot.
The returned compact JSON contains version, set and route, plus provenance
when present. The API also accepts just the edit body.

## Publication and remaining work

The draft performs no file I/O. CR-014 requires explicit trusted admission,
stable device identity on edit, conversion or regeneration through
`ProjectForge`, verified backing and atomic publication. Preserve unknown or
unverified extensions and use the ordinary compatibility clip by default.
Never promote a draft by merely replacing the slot while retaining a stale
print. Instrument automation and rack inputs still need host verification,
render-key coverage and compiler wiring before advertising external targets.
The integrator owns recipe dispatch, catalog, MCP and real plan/apply tests.

`apps/rizzdaw-cli/tests/forge.rs` exercises the public draft, all scalar keys
and patterns, V8 ID parity, replacement and error paths. The host case saves
a converted Bass part, reopens both reader modes and compares the first
48,000 stereo frames at 256 vs 480 frame partitions. This is a persistence
and playback comparison, not a new J1 rate measurement.

I did not access forbidden sources (§0.2).
