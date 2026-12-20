# Round 7 · combined engineering inventory

`task/rune-live-integration` at `e85da7cdb026e8ed6738bc06b184fabbae2db972` (tree `26ebff7adf2eacf68c63a5f1a58d7947aad7fd48`). Development integration, pending combined verification. The independent musician exercise remains Round 6 at `3a452530`; carry those results forward. Publication HOLD.

## What landed

| Code | Musician-visible change or diagnostic | Remaining decision |
|---|---|---|
| `99029147`, `a63f5f53` | Selected Windows changes through `cd41c53f`: fades, slip and overlap controls, unit labels, mixer exact entry, monitored peaks, selection follow, device layout/bypass, endpoint picker, browser layout/search, oscillator stack, interchange vectors, loaded-patch comparison and revision-guarded draft replacement. Shared wet monitor and user-bank paths retained. | Combined compile, guarded modal behavior, undo and reopen on native desktop. Branch-only green results do not certify the combination. |
| `ee785d8a` | Reject explicit unknown preset with empty settings on direct MIDI; keep verified embedded data playable independently of the label. CLI inspection reports per-track failure; validate/info/render and Studio admission reject unverified direct slots. | Prove mutations succeeded, include malformed slot, disabled sibling, anonymous default and unmarked compatibility audio controls. |
| `9b1fb5f4` | Fixed PCM starts on its beat and keeps absolute played span and fades. Refuse an inexact tick representation atomically. Live MIDI follows tempo. Reprint only exactly reproducible whole drum sources. Frozen and bound printed sources retain their separate guards. | Test native and playback sample rates, offsets and end impulses. A refusal is not time stretching. |
| `64bd69d2` | Master inserts → fader and transport ramp → meter → final output clamp. Report over-range channel samples and sample peak before clamp in the delivered interval. Same processor block boundaries, no stem-only or cancelled measurement. | Compare limiter at unity and +6 dB, leading trim in the middle of a callback and post-limiter silence. No true-peak guarantee at the output. |
| `6120057c` | Project-scoped drum print reuse after reopen requires exact WAV content. Never delete old generations; backups and other saves can still point at them. Separate MIDI witness for 975 intended notes: six overflowing pastes versus six end-trimmed attacks. | Count stored and scheduled notes independently. These are hypotheses, not attribution to the original composition. |

## Independent branches and experiments

- Windows `8d7bb158`, `fc288c39`, `738440df`: mix-offset editing and divergent automation gesture/tests still need reconciliation. Combined Studio already has effect and macro ranges, physical-unit mapping and envelope strips. Do not replace one transaction model wholesale. New step entry and independent Lantern hashes are separate assignments.
- Shared VM through `47bbe1e9`: held states, pitch, pedal, envelope ruler, tempo-aware LFO, modulation travel, focus traversal, matrix and LFO shape preview remain on the shared branch unless specifically consumed above. Plugin `c4399b3f`: host expression, duplicate-note ownership, replacement confirmation, idle tails, resize, file identity and automation fixtures remain VST3-side.
- `4b4aa1cc`: test-only normalized stereo WSOLA with unit-rate transient windows between marker boundaries. Require release measurements of duplicate attacks, timing, pitch, stereo image and runtime before changing print semantics.
- `78cba09b`: test-only exact pitch reuse on overlapping voices. Alternating pairs, unchanged queues, guarded callbacks, compare both channels bitwise. `e85da7cd`: full graph at 8/16/32 instruments including automation, two groups, Shaper, wet delay, sidechain and master limiter. Unpaced service times are not hardware measurements.

## Acceptance boundary

Round 6 owner report: 72.5/100. Keyboard 10/10, bank 7.5/15, tempo 0/15, automation 15/15, drums 5/10, live consistency 10/10, export 15/15, portability 10/10. Both full productions delivered exact aligned unclipped audio (791.76 → 69.31 s, 841.55 → 71.80 s). Cancellation, retry and 24 distinct custom presets through reload passed. The new 88-bar piece delivered 12 stems in 76.05 s. Preserve these passes. Next musician checkpoint needs combined evidence and a playable composition journey, not another unchanged sweep.
