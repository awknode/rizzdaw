# T-298 · Headless frontend models

**Integrator scope:** requested by the Rune owner after the mixer and pedal
waves (`127a1e9c`). Rune has its own renderer and Cargo workspace. Depending
on `rizz-ui` brings in incompatible graphics packages; copying its models
creates two independently changing implementations of the same edits.

Move the mixer and layout, Forge draft and analysis, browser activation,
parameter and local proposal models to `rizz-vm`. Re-export them from
`rizz_ui::vm` so the desktop keeps the same names and types. The ordinary
dependency set is `rizz-core`, `rizz-dsp`, serde and serde_json. Optional
`engine` bindings provide control-thread projections and validated intents
to hosts that already depend on `rizz-engine`. No UI or window system
dependency, new public core contract, file-format or callback change.

Register the workspace member, workspace path alias and local lock entries
together. Keep the former layout file as a temporary forwarding module for
Rune's path import. Rune can remove the local `mixer.rs` copy after adding
the workspace-relative dependency and updating its own lockfile. See the
[consumption guide](../next-level/frontend-consumption.md).

Verify `cargo tree -p rizz-vm` and `cargo test --locked -p rizz-vm` with and
without the engine feature, then run desktop VM, routing, browser, Forge and
proposal tests. Repeat the real Rune controller and geometry tests on Windows.
