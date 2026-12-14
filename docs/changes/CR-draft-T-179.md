# T-179 · Bounded main-only audio layout policy

## Status

Draft, 2026-12-14. Decision and approval pending with the contract owner
(integrator). This card adds policy and fixtures only.

## Reason

R-PLUG-01/02/04, R-RT-01/03 and R-ENG-05/06: a stereo path may exist in a
larger layout. A plugin can report arbitrary counts before activation. Neither
truncation to the mixer width nor unbounded backing storage is acceptable.

## Old behaviour

`AudioPortLayout::is_stereo_effect` requires `[2] → [2]`; the instrument path
expects no audio input and `[2]` plus notes. Optional ports prevent admission.
Missing probe data gives no supported layout.

## New behaviour

Propose an opt-in main-only path using `rizz_plugin::layout` after adapter and
cache review. Budget per instance, including **all** inactive, main and extra
ports. These are proposed host limits, not properties of the standards:

* Before enumeration, 0–32 ports per direction per media type. Use
  `checked_count` also for events and native negotiation arrays. Audio width
  1–64 per port (one 64-bit silence/constant mask), ≤128 channels per
  direction. Excludes impossible negative counts and zero-width audio. A
  32-output stereo instrument fits with room for wider auxiliaries.
* For the actual positive maximum block, checked multiply channels by frames:
  ≤524,288 float32 samples per direction and ≤786,432 combined (2 and 3 MiB
  respectively). At 4096 frames that permits 128 + 64 channels. Bounds apply
  even if a native API can avoid backing samples. Budget counts one full
  set of planar sample buffers, not extra copies, metadata, plugin-owned
  memory, delay lines, concurrent instances or engine buffers. Never allocate
  per plugin count first and validate later. Shorter blocks do not waive caps.
* Verify native float32 support and actual stereo main arrangements, unique
  main at zero, usable instrument event input zero, IDs and roles. Main-only
  effects require a main input; instruments cannot have a main input. Default
  active is a preference, not a requirement. A known mandatory extra rejects.
  A declined arrangement needs a fresh verified inventory. Native query errors
  remain probe errors; no guessed layouts. Revalidate on restore/rescan.
* Prepare complete ordered bus tables off-thread. Explicitly deactivate extras
  where supported. For CLAP retain neutral samples and constant masks when
  disabled; if activation is absent, use valid cleared buffers and discard
  extra outputs only when safe. Refusal must not be mistaken for success.
  Roll back partial activation in reverse order. No allocation/reprobe on
  RT; reject before checkout or suspend on an invalidated layout; preserve
  the existing failure, missing-state and authorization paths.

## Affected crates and tasks

`rizz-plugin` (P1, P4), `rizz-plugin-clap` (P2/P3), both fixtures, and
eventual cache/browser/printing integration. No routing of secondary signals.

## Compatibility impact

No `rizz-core`, persistence, ID, wire, dependency or schema changes. No
migration. P4 must version derived capabilities before enablement. Rollback
to strict stereo, re-probe derived successes without disturbing quarantine,
authorization or project bytes. Changing serialized descriptors would require
a separate decision.

## Checks to rerun

`./scripts/check.ps1`, persistence fault-injection and the commands in
[P1–P4](../parallel-core/plugins.md); include the [fixture matrix and
boundary tests](../evidence/T-179-linux.md), allocation guard, activation
rollback, real adapter latency, recall, print, unsupported and failed probes,
old-cache invalidation, missing-plugin and trusted Windows journeys.
