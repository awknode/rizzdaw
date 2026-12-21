# Rune feasibility · source audit

Pin **be411453add75cc6c9fae62d627a54d7a4e9a8a3**: `git ls-remote` HEAD and
dev matched `git log -1` of the inspected clone. This revision includes the
benchmark runner (#7065), virtual overscan policy (#7062) and committed
overlay callback (#7063). [Architecture](https://github.com/anomalyco/rune/blob/be411453add75cc6c9fae62d627a54d7a4e9a8a3/ARCHITECTURE.md)
and [consumer guide](https://github.com/anomalyco/rune/blob/be411453add75cc6c9fae62d627a54d7a4e9a8a3/crates/rune/README.md).
Upstream declares MIT. Its root patches wgpu-hal, naga, winit, sctk-adwaita
and parley_engine. Cargo ignores workspace patches from a dependency: verify
the consumer resolution. Upstream licensing does not cover all transitive code.

Upgrade as one change: review the upstream diff and licenses, update pin and
patch sources together, regenerate the isolated lock, verify the resolved
tree and build locked on fresh Linux and Windows caches. Rerun the interaction,
capture, render parity and timing matrix before advancing. Revert pin, patches
and lock together on failure. No floating revision.
