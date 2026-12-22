# Forge performance material and shared-grid check

These are editable examples from the [Forge handoff](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7959201887), not an addition to the installed preset library. The original files below `experimental/forge-visual-model` at `dec530578e510494263da55697e224bf7f96a679` retain their relative paths here. The historical evidence describes the contributor's own executable. Read the results below before combining any parts.

- [FW265–276](song-sketch/FW265-276-TWELVE-SOUNDS.md) `a7763fcb433ed5900bad8b23c7f9191819f16624`: twelve `performance-sounds` patches, role index, demo and variations. These demonstrations are at **100 BPM**.
- [FW277–288](song-sketch/FW277-288-ARRANGEMENT-WORKFLOW.md) `b88a5c2443b3fb8c0cf604fd6b0b8564be46f414`: six-part 108 BPM cell, independent duplicate and reprise, automation and sends. The three FW287 cases must be rejected without creating a project.
- [FW289–300](song-sketch/FW289-300-COMPANION-DUETS.md) `dec530578e510494263da55697e224bf7f96a679`: [index](song-sketch/fw289-300-companion-index.json), six foundation/duet pairs and four fallback recipes. Index SHA-256 `200f424c2574bdcc05e6e14bf5be676e2afd1980bf6f309b28201778e2d4b4c8`.
- `examples/*.rs` are the three original contributor evidence validators, preserved with their original Cargo manifest-relative paths. Run them in the contributor checkout. They validate saved metrics; they do not synthesize sound.
- [Lucas Shamanic's grid](manifold/forge_shared_grid_ensemble_p244_p255_v1.json) and [notice](manifold/LICENSE) come from `ShamanicArts/manifold` at `1d4f140867c7d57f27fad2d9a3b8cdb65683f620`. `compare_grid.py` transcribes the control schedule in [P248–249](https://github.com/ShamanicArts/manifold/blob/1d4f140867c7d57f27fad2d9a3b8cdb65683f620/crates/manifold-core/tests/p244_p249_shared_grid_ensemble_call_response_bridge_and_arrangement.rs#L233-L386). Studio stays on `cc42fb663b94811eea403b369a63cc8c53659d03`.

From this directory with Python 3.10+, set `CLI` to the exact CLI executable and `NEW` to a nonexistent private output directory. Replay validates all 56 contributor hashes and runs the project operations. Comparison needs no executable and emits no audio.

```sh
python3 -B replay.py "$CLI" "$NEW"
python3 -B compare_grid.py song-sketch manifold/forge_shared_grid_ensemble_p244_p255_v1.json
```

Use `--json` for event-level results or `--p248-source FILE` to check a local copy of the pinned Rust reference. `--production` needs the **original contributor** song-sketch directory including FW254–258. The earlier FW253–264 production is preserved there as a separate reference, not an alternate version of these duets.

## What lines up

At 960 PPQ in 4/4, place an eight-bar duet at tick 7,680 (bars 3–10) or 38,400 (bars 11–18). The 16-bar arrangement starts at 7,680. The Dm–Bb–F–C cycle fits both placements. The A7 transition patch plays in local bars 7–8; its name does not place it in global bar 19. All ten duet variants leave local bar 1 beat 1, bar 4 beats 3–4 and the second half of bar 8 clear, including written sustains. The FW277 cell occupies 960, 1,700 and 1,540 ticks in those windows.

| Version | Notes | Distinct attacks | Rest ticks | P248 pluck times shared | Pluck unisons | Unison / octave overlaps with FW277 |
|---|---:|---:|---:|---:|---:|---:|
| Low-end | 19 | 19 | 23580 | 0 | 0 | 13 / 11 |
| Pluck-articulated | 22 | 22 | 26580 | 0 | 0 | 0 / 31 |
| Pad-keys | 41 | 25 | 19280 | 3 | 3 | 39 / 122 |
| Leads | 21 | 21 | 20900 | 4 | 0 | 1 / 14 |
| Gate-transition | 27 | 27 | 24180 | 7 | 0 | 6 / 12 |
| Performance | 59 | 48 | 23280 | 6 | 0 | 2 / 19 |
| Single-hand | 25 | 25 | 19280 | 3 | 3 | 39 / 76 |
| Sparse | 13 | 13 | 25260 | 0 | 0 | 13 / 9 |
| Softer-register | 21 | 21 | 20900 | 4 | 0 | 10 / 5 |
| Simplified-gate | 16 | 16 | 26560 | 7 | 0 | 5 / 4 |

The last column counts positive-duration pitched pairs, not attacks, and excludes percussion. Low-end's electric bass enters at tick 1,440 before the sub at 2,400, despite the listening note. Sparse removes the out-of-scale 44/51 notes. Leads contains MIDI 71; softer-register transposes these to 59 and puts 19 notes outside the advertised ranges. FW277 contains 71 and 75 twice each. Treat the ranges as guidance.

**Pad-keys and single-hand double three reference plucks** at global bars 5/7/9 or 13/15/17; these attacks are also octaves of the bow targets. Performance coincidences are percussion. The six-part cell shares all eight downbeats (12 unisons, 10 octave pairs with pluck). The modeled pitched primary and alternate reprises give 11/11 and 12/10 respectively. Swung reprise percussion is not modeled.

The grid describes section activity. The test schedules downbeat plucks at MIDI 50/46/53/48 and bow targets an octave above. Its compressed study uses 12,000 frames per bar at 48 kHz; actual 108 BPM placement uses 106,666⅔ frames per bar, rounding absolute positions. A bow control update need not reattack. Pluck tails, sympathetic resonance, grain timing and audible masking still need rendered and monitored comparison. No general non-doubling claim is warranted.
