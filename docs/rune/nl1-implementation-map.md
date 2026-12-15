# Rune-native Next Level implementation map (U9 input)

Status: draft map from the compatibility assessment. Companion to
`windows-campaign.md`. Base: Rune `313d8294` + pinned NL1 preview
`068d7811` (55 of 64 NL1 cards; all 23 Linux stages passed).
NL1 shipped `crates/rizz-ui/src/vm/` — framework-free view-models
designed for exactly this adoption (no egui imports, intents →
`EditCommand`s). That is the primary consumption surface.

Interface legend: **[S]** stable/in pinned preview · **[F]** in flight
under the Linux agent · **[C]** needs coordination.

## Shared substrate NL1 already provides

- `crates/rizz-ui/src/vm/` [S]: `filter.rs` (worked example + tests),
  `help.rs` (registry-driven help cards — maps onto Rune's `.help()`
  tooltips), `mixer.rs` + `mixer/` (the two-placement mixer VM: fold,
  overflow, sends up to 8, duck, key source), `welcome.rs`.
- Parameter registry [S]: single descriptor tables (key/unit/range/
  taper/default/help) — Rune's pedal framework already consumes
  `device_param_descs`; new devices/parameters arrive data-driven.
- `rizz-dsp` additions [S]: `squash`, `shaper`, `crush`, `auto_filter`,
  `pump`, `key`, `clocked`, `oversample`, `motion/`, `zdf/`, `forge/`,
  `template_effect` — the bass-music device set.
- `rizz-engine` additions [S]: `modulators/` (tempo-synced LFO/envelope/
  step/follower on any param), `forge_node|patch|print|score`, `key_peak`,
  `mix/graph.rs`, `mix/dsp.rs`, `mix/recipes.rs` (routing v2), `music/`,
  `prepared.rs`.
- New crate `rizz-score-wire` [S]: Forge score wire format — must enter
  `experimental/rune` deps only if Rune reads/writes Forge scores
  directly; prefer consuming via engine/controller paths first.
- Persistence: v1 routing stays bit-exact; v1-typed projects save as v1;
  unknown data preserved via `Extensions`/`Passthrough` (CR-002).
  Rune's passthrough-preserving routing tests are the oracle.

## A. Forge synthesizer

| Piece | Status | Rune path |
|---|---|---|
| Engine: voices, ZDF filters, wavetables, synced LFOs, mod matrix, glide | [S] `rizz-dsp/forge`, `forge_node`, `forge_score` | Host via `DspProcessorFactory` + plan device params — same path as built-ins |
| Parameter registry entries (cutoff/resonance/envs/LFO rates/macros) | [S] | Pedal-style Forge enclosure in `studio/fx.rs`: hero cutoff knob, env/lfo sections, macro row |
| Forge VM | [F] V10 owns it | Adopt `vm/` module when it lands — do not hand-roll editor state |
| Factory presets + browsing | [S] V12 banks | Integrate into Rune browser as a source (tag-filtered), not a competing UI |
| Trusted-print flow (`forge_print`, `RIZZ_FORGE_EXPORT`) | [S] | Expose as project action once verified; stays in controller |
| Safe activation/editing (bypassable, preview limits) | [S] | Reuse pedal footswitch + board-node bypass semantics |

Design: Forge pedal enclosure family color (new — suggest deep indigo
"module" identity distinct from the 16 effect families); hero = Filter
cutoff with modulation ring; section knobs for OSC/MOD/MACROS; preset
nameplate + selector inside the enclosure chrome. Macros get the same
modulation-ring treatment as effect params.

## B. Modulation

| Piece | Status | Rune path |
|---|---|---|
| `modulators/` synced LFO/env/step/follower on any param | [S] engine | Consumed via plan/device params — modulation is engine-side |
| Modulation ring visualization (base + range band) | [S] U5 spec — paint as outer arc with end ticks | Add ring rendering to Rune `knob()` — ring shows base pointer + modulated range from telemetry |
| Mod routing source/dest lists per param | [S] registry | Context-menu or inspector section on pedals: "Modulated by ▸" list |
| Macro lanes (rack + write modes: Read/Touch/Latch) | [S] M4/M7 | Lanes page or pedal macro strip; write-mode gestures map onto existing knob undo-gesture machinery |
| Automation-lane editing of mod params | [S] | Extend existing `studio/automation.rs` lanes to new targets |
| Follower/key display (measured key level) | [S] B-area spec | Meter readout on the mod source row |

Design: modulation is a property OF controls, not a separate page —
rings on knobs, source lists in context menus, macro lanes in the
inspector. This matches Rune's direct-manipulation idiom better than a
mod-matrix page.

## C. Bass processing (new built-ins → pedalboard)

| Piece | Status | Rune path |
|---|---|---|
| Squash (up/down multiband), Shaper (120-sample delay), Crush (jitter), Auto Filter, Pump | [S] rizz-dsp + registry | **Data-driven free win**: they appear through `device_param_descs` automatically; work is per-device pedal layouts in `fx.rs` |
| Key/sidechain-capable devices (Compressor, Gate + plugins) | [S] engine `key.rs`, `key_peak` | Key input jack on pedal enclosure + source chooser; key-level LED |

Design: each new device gets a pedal in the established family system —
suggested colors: Squash/Shaper/Crush = orange-red "drive-adjacent"
family, Auto Filter = filter slate, Pump = dynamics graphite with
synced-rate hero knob. Clockable params (rates in 1/8T etc.) reuse the
Delay pedal's sync-division UI idiom.

## D. Mixer and routing v2

| Piece | Status | Rune path |
|---|---|---|
| Routing v2: up to 8 pre/post sends per track | [S] `mix/graph.rs`, `mix/recipes.rs` | New sends section in `studio/mix.rs` strip (two shown + `+N` collapsed, per W2 spec) |
| Return buses with post-effect inserts | [S] | Return channels in the mixer; inserts shown as mini pedal-chips |
| Duck v2 + ghost (muted-trigger) key | [S] | Duck row per strip with source + "use muted trigger" state |
| Sidechain key on devices/plugins | [S] | Key jack + source menu on pedals (see C) |
| `vm/mixer.rs` two-placement VM | [S] | Rune float windows already implement "one controller, two placements" — adopt the VM's fold/overflow/sizing logic, render natively |
| Legacy v1 routing bit-exact | [S] guardrail | v1 projects render + save identically; Passthrough preservation tested |

Design: Rune's mixer keeps its compact strip visual; sends appear as an
expandable per-strip row section; returns become right-pinned channels
already implied by the current layout; the detached-mixer path needs no
new machinery (floats already share session/undo/focus) — J8 maps onto
`float.rs` almost verbatim, minus the OS-window-per-monitor geometry
rules which we already persist.

## E. Browser and composition

| Piece | Status | Rune path |
|---|---|---|
| Forge/Inspire/effect/rack presets + styles + samples in one browser | [S] U2 spec; V12 banks in | Extend existing `controller/browser*` sources with preset/style indexes; tag filters; audition in key at project tempo |
| Style packs (Dubstep first) + generators | [S] G0/G1/G6/G8; [F] more genres/dubstep completion in flight | "New from style" flow: welcome gallery → generated project; style preview auditioned like samples |
| Guided tour + welcome (U1) | [S] `vm/welcome.rs` shipped | Adopt VM; render natively in Rune start flow |
| Agent `listen`/`critique` descriptors | [S] A1–A7 in preview | Surface as project action (Analyze → critique panel) — low priority |
| K-compose generators/scales/chord tools | [S] K1/K7/K8 | Context menu + Ideas surface actions; don't rebuild generators in UI |

## Coordination flags

- **Wait for**: Forge VM (V10), remaining 9 NL1 cards (Forge editor,
  browser unification, perf, dubstep completion, agent eval), B4
  plugin-sidechain (NL2 anyway).
- **Coordinate before building**: any typed-routing UI that writes
  `mix/graph` structures directly — use `mix/recipes` + controller ops;
  Forge score editing (rizz-score-wire) — only if/when Rune edits
  scores natively; duplicated modulation-ring semantics — follow U5.
- **Rune-side owned**: all pedal/board/browser/mixer rendering, float
  windows, menus/context menus, theming, Windows platform verification.

## Sequencing proposal (post-verification)

1. Merge-validation landing (this phase) — compatibility only.
2. C: new built-in pedals (pure UI, data-driven, zero engine risk).
3. D: routing v2 mixer surfaces (sends/returns/duck/key) — biggest win;
   J7 human journey reproducible in Rune.
4. A: Forge pedal + preset browsing (once Forge VM/B12 banks verified).
5. B: modulation rings + macro lanes (depends on M-data telemetry path).
6. E: unified browser sources + welcome/style gallery.
7. U9 adapter formalization once the adoption decision is made.
