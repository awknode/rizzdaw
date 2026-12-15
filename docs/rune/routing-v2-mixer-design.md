# Routing v2 → Rune mixer design (U9 input, from merged-tree analysis)

Condensed from the implementation spec produced against the combined
worktree. Full behavioral detail lives in the spec agent's report; this
is the durable reference. Key facts:

## Structural findings

- Routing v2 data lives entirely in `track.passthrough()` JSON under
  `"org.rizzdaw.mix"` — NO typed document fields. Rune's existing
  passthrough edit path (`controller/routing.rs`) is compatible.
- Wire types: `rizz_engine::mix::v2::Patch` — sends (≤8, pre/post,
  −60..+6dB), duck v2 (amount/attack/release/full-depth/key-tap;
  PreFader tap = "use muted trigger"), device_keys (Compressor/Gate/Pump
  per `rizz_dsp::key::supports_key`), roles incl. Return.
- Engine already fully v2: `mix/graph.rs` resolves sends/keys/duck,
  topo-sorts, rejects cycles. Rune's `audio.rebuild` needs zero engine
  work — only UI/VM layer missing.
- v1 bit-exactness is automatic: `v2::Patch::apply` writes v1 JSON back
  when `as_v1()` holds. v1 `Patch::read` ERRORS on v2 — that's the
  version-detection mechanism; all call sites must switch to
  `v2::Patch::read` + downconvert.
- VM adoption verdict: `rizz-ui` crate dep is NOT feasible (egui+wgpu
  poison vs rune's patch overrides), but `vm/mixer.rs`+`layout.rs` are
  egui-free and CAN be `#[path]`-included — Rune's established pattern.
  The projection builder + intent applier (~190 lines in
  apps/rizzdaw/src/session/mix.rs) must be ported.
- Routing has no fast-param preview slots — all routing drags are
  draft-then-commit, one commit = one undo (matches NL1).

## First landing scope (tasks 1–7 of the spec)

1. `#[path]`-include vm/mixer + layout; doc-revision counter
2. Port projection + intent-merge into DocumentController; v2::Patch
3. Switch all v1 Patch::read call sites to v2 + downconvert
4. add_return(ReturnKind) with wet insert creation
5. Strip send rows (collapsed 2+N/expanded 8, picker, level, pre toggle)
6. Duck row + popup (source/amount/attack/release/muted-trigger)
7. Right-pinned returns bank

## Deferred to later waves

- Recipes menu (needs rizzdaw-cli::patch::routing_recipe port — layering
  question for owner)
- Device-key jack UI on pedals + atomic unbind coupling on remove/move
- Key-level metering — needs new telemetry channel, does not exist
- Two independent horizontal banks — rune framework capability check
  needed (nested scroll containers)

## Risks

- vm/mixer.rs lives in rizz-ui: edits require Linux-agent coordination;
  clean long-term answer is extraction to a leaf crate `rizz-vm` — CR
  candidate.
- NL1 Size widths (90/148/228) vs Rune WidthMode (104/128/156+adaptive):
  keep Rune's constants, reuse only the arrangement logic.
