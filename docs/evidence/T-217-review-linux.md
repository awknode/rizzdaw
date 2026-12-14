# T-217 M0 · independent Astra review · Linux

Reviewed `bc0699a..c592c4f` on `task/T-217-nl-m0`. **Request changes before freezing the M1/M2 handoff.** The red result is expected; the blockers are what the interfaces can express and what the tests would accept. References below are to `docs/modulation-design.md` at `c592c4f` unless qualified.

## M0 blockers

1. **The M2 fixture can go green with no modulation.** Lines 157–160, 176–210: replacing only `render`'s silence with constant 0.25 PCM passes both `blocks` and `seek` (experiment below). `normalized_sum` checks correct log arithmetic but never drives an automation lane, and `dormant_and_undo` only intersects IDs. No test calls `Plan` or requires a live assignment to change a parameter. Add an adapter fixture with a real varying Flow base and a known signed source on that same Filter key. Assert independently calculated pre-smoothing values at specific frames, compare LFO-on PCM against depth-zero, remove/restore the device through compile and verify the surviving assignment. Require the guard fixture to report 512 active routes as well as zero allocations/frees. Keep block and seek equality. These can all be red contracts now; no engine implementation needed.

2. **The proposed input/state contracts lose information.** Lines 39–48, 71–95, 122–128, 163–175: `Plan::compile` lacks tempo/rate, resolution and latency context; `process` has one absolute index and unspecified flat slices. The same arguments can require different phase at 140 vs 150 BPM, or different key samples for two followers with different inputs. Specify a borrowed compile context or explicit pre-resolution stage, delayed timeline and key/buffer layouts, bounds, and state handoff. Define who snaps the M1 tick at rounded starts: at 48 kHz/140 BPM tick 320 rounds to frame 6857, whose inverse is 319.9933…, still in the old step if passed directly. Add that red vector. A scalar `Follower.state` also cannot retain two independent SVF histories; expose opaque initialized state or an adapter owning those memories, and exercise focus with nonidentical channels.

## Scope and downstream checks

- **Schema:** Draft 2020-12 structure, example, source variants and two negative probes passed. Slot/address uniqueness, byte cap, numeric representation, registry resolution, cycles and opaque round trips are deliberately semantic (16–48), not established by schema validation. Test these in the compiler and persistence integrations. Add isolated negatives for nine targets, mixed address forms, unknown fields, and step bounds; `[mod]*9` conflates count and duplicate slots.
- **Cross-lane:** Flow plain base, one final clamp, private block, macro mapping and global Forge placement (50–67) agree with `flow-automation.md:29–31` and `crates/rizz-engine/src/music_rack.rs:32–47`. Specify conversion from persisted macro 1–8 to internal 0–7 and M5 shorthand/default expansion; check against the shared descriptor registry. `docs/schema/modulators.schema.json:40–51` is a closed, synced V4 subset. M7 patterns cannot be added by writers alone: coordinate a schema/reader revision and old-reader behavior before enabling them (20–23 make the entire extension inactive on unknown fields). M7 implementation is not an M0 blocker.
- **RT checklist:** No production callback change. Fixed capacities, off-thread compile/replay, collector retirement, absolute grid, swap/reset rules, smoothing and follower sanitization are specified. At M2 verify bounded delay/history across wraps and plan swaps, no last drops/locks/panics, finite/denormal behavior, repeat and range PCM, guard and release CPU. Explicitly distinguish prepared seek from live `TransportCmd::Seek` (`engine.rs:210–213`); preserve restored histories rather than overwriting them via normal device transfer. Test pre-fade PCM or define fade treatment. Existing seek dispatch alone does not demonstrate replay.
- **Acceptance:** J1 still needs Forge rate/depth, peak, pattern reopen, block/range parity and 16-voice guard; J2 style metrics and editable routing, J3 agent trials and transcripts remain milestone work. None follows from red fixtures. CR draft covers scope and compatibility; integrator approval pending.

## Reproduction (worktree root)

`git diff --check bc0699a..c592c4f` exited 0. `git status -sb --ignored` initially showed only `## task/T-217-nl-m0`. Commands below used temporary directories automatically removed on exit:

```bash
export PATH="$HOME/.rustup/toolchains/1.100.1-x86_64-unknown-linux-gnu/bin:$PATH" TMPDIR=/tmp/opencode
sed -n '/^```python$/,/^```$/p' docs/modulation-design.md | sed "1d;\$d;s/TemporaryDirectory(dir='.')/TemporaryDirectory()/" | python3 -B
python3 -B - <<'PY'
import re,pathlib,subprocess,tempfile
s=re.findall(r'```rust\n(.*?)```',pathlib.Path('docs/modulation-design.md').read_text(),re.S)[1]
with tempfile.TemporaryDirectory() as d:
 subprocess.run(['rustc','--edition=2021','--test','-','-o',d+'/m'],input=s.replace('vec![0; frames]','vec![0.25f32.to_bits(); frames]'),text=True,check=True)
 subprocess.run([d+'/m','blocks','seek'],check=True)
PY
```

Harness exit 0: schema assertions completed, both fences compiled, M1 0 passed/4 failed and M2 0 passed/7 failed (both exit 101 as required). Mutation exit 0: 2 passed, 5 filtered out. No Cargo, platform gates, runtime audio or journey checks: docs-only review packet.

## Follow-up · 88a79e7 — approve M0 handoff

Both blockers closed. The revised fixtures exercise Flow plus signed steps, removal/restore with a surviving route, depth-zero comparisons and 512 active links (264–315, 372–387). Stereo state, compile context, delayed positions, transfer, the frame-6857 boundary, separate keys and wrap history now have explicit contracts (154–164, 209–253, 293–301, 319–353).

`git show a16992f:docs/forge-design.md` (88–93, 190–218) matches the 320-tick triplet and Forge handoff (69–76, 354–368): pair the delayed sample with the exact plain base and unclamped ordered f64 offset; Forge alone finalizes. At integration test cancellation and delayed sample identity through V5. Nonblocking: `stereo_focus` (184–195) also admits a bypassed filter; add off-band attenuation coverage in M1.

`git diff --check f971eef..88a79e7` produced no diagnostics. With PATH/TMPDIR above, `sed -n '/^```python$/,/^```$/p' docs/modulation-design.md | sed '1d;$d' | python3 -B` exited 0: schema checks passed, M1 5/5 and M2 12/12 expected failures, both render tests rejected constant PCM. TemporaryDirectory cleaned up under `/tmp/opencode`. No Cargo or runtime gates.
