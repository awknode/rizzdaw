# G7 lab: inspect a Rune panel and preview parameter migration

`tools/renderer_lab/device_layout.py` implements the data-only part of the
[device authoring proposal](device-authoring.md). Both functions consume
already decoded JSON data and return detached Python dictionaries. They do no
I/O, device loading, expression evaluation, UI rendering or project editing.

## Panel

Pass **one** `nodes[]` entry from `DescriptorCatalog::to_json()` (schema 1,
`a6536df1`, `crates/manifold-core/src/descriptor_catalog.rs`). The caller
owns bounded decoding, duplicate JSON member rejection, schema checking and
unique node selection. The browser port table is a different format.

```python
from tools.renderer_lab.device_layout import present

# For a catalog node with just the key param_0, e.g. gain:
layout = {"pages": [{"label": "Main", "sections": [
    {"label": "Level", "rows": [{"key": "param_0", "widget": "knob"}]}
]}]}
panel = present(node, layout)
assert not panel["fallback"] and panel["controls"][0]["readOnly"]
assert present(node, {"script": "ignored"})["fallback"]
```

The node has `typeId`, `version`, `displayName`, `inputs`, `outputs`,
`parameters` and optionally `alwaysActive` and `capabilities`. Capabilities
are opaque here. Controls retain `id`, `key`, `label`, `min`, `max`, `default`,
`discrete` and the exporter's explicit nullable `unit`, `scale`, `step`,
`choices`, `smoothingMs`, `automatable`. Null means unknown, including for
core parameters. No control can write, even if `automatable` is true. Bind by
`key` within the instance, never label, array position, focus or numeric ID.

Each key must appear once. Traversal gives zero-based `focus`, `page` and
`section` labels. Rows allow just `key`, `widget` (`text`, `knob`, `slider`,
or `choice` with declared choices) and optional display `label`. Invalid or
missing layout discards **all** customization and produces text controls in
key order. Invalid descriptors raise `ValueError` instead: duplicate keys,
IDs, per-direction port labels, choice tokens or choice values cannot be
repaired by fallback.

Lab limits: 1–8 pages, 1–16 sections/page, 1–64 rows/section, 256 parameters,
256 choices/parameter, 512 ports/direction, 128 printable characters per
validated string. Parameter numbers are finite; integers must fit the exact
JSON-safe range. These are test limits, not engine budgets.

## Copy-only migration

Example using the synthetic two-parameter node from the tests:

```python
from copy import deepcopy
from tools.renderer_lab.device_layout import migrate
from tools.renderer_lab.test_device_layout import node

old = node()
new = deepcopy(old)
new["version"] = "2"
new["parameters"][1]["key"] = "tone"
state = {"typeId": "lab/filter", "version": "1", "base": {"mode": 2, "freq": 440},
         "automation": [{"key": "freq", "points": [{"tick": 9, "value": 880}]}],
         "extra": {"keep": True}}
preview = migrate(old, new, state, {"mode": "mode", "freq": "tone"})
assert preview["candidate"]["automation"][0]["key"] == "tone"
assert preview["requiresApproval"] and preview["diff"]["changes"]
```

This lab state separates sparse saved `base` values from ordered automation
lanes. Values are plain numbers. Map every source key explicitly to a distinct
target of the same node type. Choices resolve **old value → stable token → new
value** on both base and points. All old tokens must survive; labels and order
are irrelevant to lookup. Units must match; numeric parameters require known
units, no narrower range and the same step on a compatible grid. Discrete
numbers without choices require a known step. Both ends must explicitly allow
automation for each lane. Unknown metadata can therefore permit inspection
but block migration. No clamping, guessed conversions or implicit lane drops.

`diff` records source/target versions, added keys and per-key before/after
descriptor changes, comparing choices by token. Additional state, lane and
point fields survive unchanged; undeclared parameter references fail. State
is limited to depth 16, 100,000 values and 1,024 lanes. `ValueError` yields
no candidate and leaves the source intact. The preview grants no approval;
bundle identity, ports, capability review and persistence remain outside it.

Run from the repository root:
`python3 -B -m unittest -v tools.renderer_lab.test_device_layout`.
