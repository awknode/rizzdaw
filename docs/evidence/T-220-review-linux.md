# T-220 · Independent Linux review of G0 (`bc0699a..47e236e`)

**Request changes.** The minimal compose study has a credible deterministic path. The validator can also approve a rack that the builder cannot print, and the schema is not self-contained for offline agents.

## Findings

1. **Unsupported rack output (static trace).** In a valid v2 rack, set an active pad's `sound` to `slice:1`. `style.rs::generate` calls `Rack::validate`, which permits slices (`crates/rizz-engine/src/rack.rs:190–199`). The source alternatives exclude an accompanying sample. `examples/styles/generate.py` calls `beat` without `--sample`; `rack/rhythm.rs:318` constructs a voice and `rack.rs:278` requires that sample. Reject slice pads in both style commands before reporting success. Test that negative case and render a positive synthesized rack.
2. **Offline schema failure (reproduced).** Adding `modulators: {}` to the first minimal track raises `Unresolvable: modulators.schema.json` rather than a validation error. The Rust checker rejects external references and Forge explicitly; neither is silently substituted. Use a locally resolvable reserved branch that fails closed until M0 lands, keeping Rust rejection explicit (`shape` does not generally implement boolean schemas). Mark Forge as unavailable to schema-only clients too.
3. **G1 readiness.** Timing, active roles, gain, chains, ducking and targets are useful now. Variation rotates compose degrees only; a rack repeats unchanged. G1 still needs Forge, modulation/rate patterns and section-specific drum changes. Three one-bar drum roles across 64 bars alone cost 192 clip actions against 128 allowed. Use longer racks or batch validated recipes; test the six-section arrangement before advertising G1 support.

## Agent and determinism review

`--generate` returns the pack (including targets and inert, role-checked mix hints), placements and recipe. An agent must use the Python scaffold or equivalent: the recipe addresses existing named clips, not an empty document. Duplicate keys, unknown roles, routing cycles, path traversal and oversized plans have explicit checks. No new RT path or third-party assets apparent.

Ordered section/role traversal and wrapping seed selection give Answer rotations 2 and 3 for seeds 7 and 8. The builder fixes dates, sorts media and rewrites transient IDs and references before final apply. Offline tests exercise synthetic rekeying, not actual project bytes. The CLI-backed test compares two seed-7 projects and checks PCM peak; execution left to lead.

## Checks run from worktree root

- `python3 -B examples/styles/check.py` → exit 0, two passed, CLI render skipped.
- `python3 tools/check-assets.py` → exit 0, no output.
- Offline probe below → printed `Unresolvable: modulators.schema.json` (caught exception).

```sh
python3 -B - <<'PY'
import json,jsonschema
v=jsonschema.Draft202012Validator(json.load(open('docs/schema/style.schema.json')))
p=json.load(open('examples/styles/minimal/style.json'))
p['tracks'][0]['modulators']={}
try: v.validate(p)
except Exception as e: print(str(e)[:150])
PY
```

No Cargo, CLI execution, audio or Windows checks in this review. I did not access forbidden sources (§0.2).
