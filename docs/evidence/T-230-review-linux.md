# T-230 B5 independent Linux review · 6870dae

**Request changes before sign-off.** Reviewed the CLI delta from 5570f48
against B5, its packet and CR-015. Two recipe edge cases need resolution:

1. `edit/route.rs::legacy_to_v2` removes send zero before applying `send_db`.
   With sends A and B, `{"op":"route","track":"Bass","send":null,"send_db":-3}`
   silently changes B's gain as well as removing A. Preserve the surviving send
   or reject the ambiguous combination; regress the surviving target, tap and dB.
2. `number` converts to f32 before range checks. For example `sends[0].db`
   of 6.0000001 rounds to +6 and passes despite the catalog ceiling. Check
   nested bounds in f64 before narrowing and test just-outside values.

The guide's `Glue` key example should use `builtin.compressor` or a real
local UUID. Unlike track selection, key lookup also accepts CLAP names even
when UUID-shaped; guard against redirection before hosted keys are admitted.

Legacy reads retain the v1 state shape with explicit empty cutoff. The v2
fallback exposes the full patch; automation reads and reapplies it rather
than dropping sends and keys. Pure legacy edits use the old writer. Nested
objects are closed, sends capped at eight, taps enumerated, and catalog
limits distinguish +6 dB sends from the legacy 0 dB ceiling. Track selectors
reject ambiguous names and missing UUIDs. Local insert lookup checks
uniqueness; batch validation calls the engine graph before publication.

Evidence reviewed, not rerun here: `b5-6870dae.log` records 10 batch and 5
route tests passing. Coverage includes v1 recipes, v2 round trip, automation,
opaque sibling preservation, list clears and disconnected duck timing, wet
returns, malformed recipes, and exact graph errors. Those tests do not cover
the two cases above. No implementation edits. I did not access forbidden sources (§0.2).
