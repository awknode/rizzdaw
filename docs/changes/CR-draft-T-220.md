# Style packs v1 · T-220 / G0

## Reason and previous behaviour

Factory studies each supplied their own construction script. No common
input let an agent describe genre conventions, section roles and measurable
mix targets or validate them before creating a project.

## New behaviour

`rizzdaw-cli style --check DIR` validates `style.json` (up to 256 KiB)
against the [closed v1 schema](../schema/style.schema.json), local source
files and cross-field constraints. `style --generate DIR --seed N` returns
the validated pack, ordered placements in ticks and a v1 recipe (at most
128 actions and 1 MiB). It does not write a project. The [example builder](../../examples/styles/README.md)
creates the editable clips and backing media, applies the recipe and
normalizes transient IDs and paths for same-seed reproducibility.

## Compatibility and consumers

The pack is an authoring input, not a new project format. Existing projects,
recipes, DSP, transport and core contracts are unaffected. The first subset
supports compose, synthesized v2 racks and local samples. Reject slice racks,
reserved Forge sources and track modulators rather than emitting a different
sound. G1 must connect the real Forge and modulation operations, including
rate patterns, before using these fields. A5 consumes mix targets. Agent
hints do not perform edits on their own.

## Verification

Run the CLI tests, `python3 -B examples/styles/check.py <cli>`, the asset
checker and the Linux gate. Check duplicate generation, actual renders,
reservation errors in both schema and CLI, and the six-section 64-bar budget.
Repeat on Windows. The [G0 review](../evidence/T-220-review-linux.md)
records the corrections; this is not acceptance of the G1 arrangement.
