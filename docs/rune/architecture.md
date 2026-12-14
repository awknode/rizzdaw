# Frontend boundary

`rg -l 'egui|eframe' apps/rizzdaw/src crates/rizz-ui/src` found 81 desktop
and 63 UI files at the base. Do not depend on the desktop composition root.
`rizz-ui/src/model/controller.rs` owns `DocumentController`, but the crate
also includes painting and egui dependencies. Reuse framework-free commands
and history from `rizz-core`; any production extraction requires a CR.

| Owner | Responsibility |
|---|---|
| Core / persist | One immutable document revision, track IDs, clips, plugin state, undo, verified saves. No second editable project DTO. |
| Application boundary | Resolve project and media, validate commands by ID, compile/publish plans and retire off callback. Group continuous edits into one history entry. |
| Rune | Layout, hover, transient gestures, selection by ID, viewport, focus order and shortcuts. Discard stale snapshots after edits, undo and reopen. |
| Engine / audio I/O | Play, pause, stop and seek via existing controls. Only read telemetry from UI; no framework callbacks, file access or plan destruction on the audio thread. |
| Media and renderer | Reuse `rizz-media` peaks, visible clip ranges and PCM identity. Reuse WGSL only if the render pass contract and ownership are compatible. |
| Plugins and exports | Main-thread instance/editor lifetime, exclusive processors, explicit authorization. Prefer existing CLI export on saved copies with revision and media checks. |
| Agents | Existing CLI/MCP permissions remain authoritative. Proposal fixtures have no transport. Live edits require authenticated v2 and local approval. |

Single experimental package initially. Separate Cargo resolution allows a Rune
renderer version alongside production without sharing graphics handles or
changing the root lock. Keep serial DSP and resident media as the reference.
