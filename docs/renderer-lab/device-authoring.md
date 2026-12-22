# G7 RFC: opening a programmable device is a data operation

**Proposal, no `.rizz` writer or registry change.** A recipient should be able
to inspect a song and save a copy without installing or executing any extension.
Only a prepared, approved graph with bounded native processing may reach audio.

## Identity and persistence

Separate the project instance UUID, portable type (`publisher/device`),
package version, bundle content digest, state schema, control ABI and required
engine/pack identities. A build cache additionally keys on compiler, target,
features and resource digests. Display names and transient node indices never
address automation. A preset pins its originating type, schema, bundle and
stable parameter keys; host IDs survive edits and are never recycled.

* **Embedded**: retain immutable content and its resource index once per digest.
  Allow collection only with appropriate redistribution rights. Do not unpack
  arbitrary package paths into the project or search path.
* **Referenced**: resolve the exact digest from a local approved catalog.
  A locator is a hint, not permission to fetch or select the newest version.
  Offer explicit relink, verify bytes, show any change of identity and retain the
  previous reference for undo. A downloaded file has no execution privilege.
* **Missing, incompatible, revoked or unapproved**: keep original opaque bytes,
  lanes, routes, names, latency declaration and preset reference. Show an inert
  Rune panel with status and relink actions. Offer a verified frozen print if
  available. Block normal export when a required path is unresolved. An explicit
  diagnostic preview may silence an instrument or bypass an effect with admitted
  latency compensation. Never label that preview a faithful render.

## Native presentation and contracts

Rune renders inert page/section/row descriptions. An example binding is
`{widget: knob, key: cutoff_hz, label: Cutoff, page: Tone}`. Its descriptor owns
the finite plain range, default, scale, unit, step or stable choice tokens,
smoothing and automation eligibility. Validate keys, nesting depth, string sizes,
focus order and references before rendering. Provide keyboard and accessible
text controls. No expression evaluation in layouts. Invalid layouts fall back to
a generated parameter list. Keep dynamic descriptors owned by the package;
`rizz_core::ParamDesc` uses static strings, so never leak runtime text to fake a
static table. Preserve saved base vs audible automation as defined in G2.

| Role | Input → output | Required behavior |
| --- | --- | --- |
| Instrument | Labelled MIDI/expression and historical clock → stereo | Signed occurrence ID, f32 velocity, held-note chase, sustain, Panic, bounded voices and tail |
| Effect | Labelled stereo and optional key ports → stereo | Explicit latency, tail and reset; delayed bypass, key and history continuity across accepted swaps |
| MIDI generator | Clock, optional labelled MIDI → bounded labelled MIDI | Stable ties, seed and loop policy, cancellation and owned note releases on stop, seek and replacement |

Do not infer port zero or silently drop an unsupported signal kind. Resolve
stable port labels/types through the same upstream registry for authoring,
reopen, CLI and export. Keep user-defined Rust/native code out of project loads;
it requires separate reviewed installation and explicit human authorization.

## Worker, approval and audio boundaries

1. **Inspect** under bounded parse and decompression limits. Reject duplicates,
   unsupported ABIs, inconsistent lengths and dependency cycles. Validate all
   references without loading code. Preserve original bytes on failure.
2. **Review** an immutable candidate showing origin, content changes, capabilities,
   dependencies and resource estimates. A human approves executable extensions
   locally for that exact identity and capabilities. Neither a project, imported
   preset, publisher string nor agent can grant this. A changed digest, expanded
   capability or revoked approval requires review again.
3. **Prepare** on a worker. Lucas owns `manifold-node`/`NodeRegistry`, native
   compilation and the `manifold-project-js` engine. Use its confined controller
   only off audio. At `c5202220`, `HostCommandKind` includes route, graph and
   metadata writes as well as parameter and event requests. RizzDAW validates
   each against the device instance and granted port scope; reject edits escaping
   the subgraph. Match command ID and active graph/timeline generation before
   acknowledgement. A failed command leaves the last accepted snapshot intact.
4. **Admit** using checked arithmetic. Charge decoded resources, voices, graph
   buffers, PDC, event/scratch queues, script heap and retained generations
   together. Bound jobs, deadlines, operations per callback and emitted events;
   reserve note-release capacity. Exceeding any per-instance or aggregate bound
   rejects the candidate before publication. Do not guess numeric production
   budgets from the spike's 64 MiB aligner default.
5. **Publish** prepared state only at an approved boundary with exclusive audio
   ownership. No scripts, I/O, allocation or reclamation on audio. Stage retirement
   capacity before swapping; on backpressure keep the current plan and surface
   a bounded retry or explicit expiry. Revoke through the same boundary, then
   reclaim on the designated owner thread.

## Reproduction, migration and assisted authoring

Freeze bundle and approved graph hashes, resource inventory, engine version,
sample rate, initial state, seed and absolute sample-stamped external commands.
Offline export receives no wall-clock, network, live input or UI event source.
Generate bounded command windows deterministically ahead of consumption. Refuse
export if a window is incomplete; never substitute a real-time timeout result.
Compare fixed vs irregular partitions, seek with preroll vs uninterrupted play,
loop wrap, same-frame edits and reopen. Render MIDI both as events and through a
reference instrument to detect lost note ownership.

Migrate a copy through explicit source→target steps. Preserve unknown fields,
map discrete choices by token, validate units/ranges and retarget every lane.
Present the semantic diff, require approval and preserve the previous package
and state. A failed migration leaves the original project readable. A stale
compiled controller session must not be resumed under a different build.

Hermes may propose source, layouts, preset diffs, seed fixtures and test results
in an isolated draft. Show the human the exact reviewed content and permissions
before executing a new extension. Do not send project audio, embedded resources
or device state to external services implicitly. The authoring assistant has
no installation, approval, signing or publication authority.

First joint evidence request: versioned port/descriptor catalog, controller
command scope and rejection traces, resource high-water marks and deterministic
replay across two partitions. Downstream tests include revoked package reopen,
missing dependencies, changed capabilities, malformed layout, failed migration,
stale ACK, event saturation and close during replacement.
