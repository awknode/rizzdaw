# RW25 · RE2 blank-to-delivery probe

**Strict run pending.** [RE2 on d7e072ad9](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7961225689) saw the third child exit 0 before interaction twice. Manual reopen and export worked. The cause remains open. This revision separates the launches and distinguishes an early exit from a completed session with missing output. Keep the original results. Use the pinned Studio checkout as cwd, even if running this script by absolute path from a separate harness revision. Record both revisions and the script SHA-256.

## What to probe

The blank project has one empty **Audio 1** track (`controller.rs::create`). The base Edit menu offered only history and clip operations. A user who doesn't know the command palette could open MIDI notes without finding the ready-to-draw instrument route. This change exposes **Edit → Add Forge instrument track** (`Alt+E`, then `F`) using the same `tracks::create` as `Ctrl+K` → `forge`. It should select a new Gold Finch instrument and an empty four-bar clip in one undo step. Notes should open in place when Compose is mounted, otherwise as a page (`session.rs::switch`). No notes are prefilled: silence before drawing is expected. Check the menu regression `menus::tests::edit_menu_starts_an_editable_instrument_from_blank_in_one_step` in the next authorized Studio test slot.

## Guarded run (Linux, Python 3.10+, Git, tar)

Use the **assigned integrated pin containing this change**, not the review base. From the independent non-test Linux Studio build receipt, supply a local JSON object outside the checkout with these fields. Do not infer provenance from the file being tested. Missing receipt, mismatched features or missing demo blobs: stop. The script checks consistency, not the authenticity of the receipt.

```json
{"target":"linux-studio-non-test","commit":"FULL_SHA","tree":"FULL_TREE","parent":"FULL_PARENT","sha256":"EXECUTABLE_SHA256","features":"workspace-experimental,manifold-experimental"}
```

Use a disposable RE2 desktop with local audio routed to an isolated virtual sink. Export `PULSE_SINK` and any required absolute `XAUTHORITY`/`PULSE_COOKIE` paths before running. Confirm the actual output route in Settings: the environment alone does not prove it. The harness shares the VM's display, runtime sockets and session bus; it is not a sandbox. Use an offline checkout with a writable, executable `/tmp`. From the clean repository root:

```bash
set -o pipefail
python3 -Bu docs/rune/rw25-journey/re2.py --commit "$ASSIGNED_SHA" "$RECEIPT_JSON" "$STUDIO" |& tee "$(mktemp /tmp/re2-rw25.XXXXXXXX)"
```

Three launches, one new private run directory. Use only the printed paths. The harness copies the verified executable, stages the pinned Night Market backdrop via `git archive`, and isolates profile directories. `Song.rizz` **must be outside the child TMPDIR**: `studio/recents.rs::is_internal_path` filters transient files out of Welcome recovery discovery. The harness prints stage cwd, commit/tree/parents, tracked status, process and exit; it rechecks pin and executable before and after each stage. On an abort close any remaining test window manually. Preserve the directory and transcript for review.

## One continuous project

Use an interactive terminal. After step 7, finish the previous driver, release all keys and buttons and type `reopen` in the terminal. Target the **new** printed PID and matching mapped window, not a reused title. Log the window ID, focus and observed input/close times relative to the printed monotonic timestamps. Type `opened` after verifying the recovered controls with the window open. Type `exported` only after successful step 8 publication with Studio still open. Wait for the inventory acknowledgement before quitting. An exit before either confirmation fails the run even at status 0. These confirmations record operator observations, not automatic verification of window state.

For step 4, **Alt+E, D duplicates**; use Ctrl+K → `drum rack` → Add Drum Rack track → Enter to create the instrument. The menu route for Forge is different.

1. **Cold launch.** Confirm Welcome, no stale Recents/recovery, and no autoplay. Choose **Empty project**, save as the printed `Song.rizz`. Record any dialog fallback and whether creation is clear at 1280×720. Check Audio 1, 120 BPM, 4/4, loop off. Confirm the virtual output is live, not the silent driver.
2. **Draw.** Use the new Edit action. Check four empty bars and the selected instrument, then Undo once and check the blank returns. Repeat via the mnemonic. In MIDI notes draw C4, E4, G4, E4 on the first beat of bars 1–4, one beat each. Check visual placement. Use Arrange → Home → Space and stop after the phrase.
3. **Sound control.** Capture the dedicated sink monitor during stopped baseline, playback from zero, muted replay from zero and unmuted replay. Record rate, device, buffer, peak and first active frame per capture, excluding stop/release tails from baseline. Expect activity only on unmuted playback; moving meters alone do not count. Report physical listening separately or mark untested.
4. **Arrange and automate.** In Arrange select just the four-bar clip; Edit → Duplicate once. Verify bars 5–8 and no overlap. `Ctrl+K` → `drum rack` adds a one-bar Pulse part at the start; leave Audio 1 empty. Select the Forge track again. View → Automation → Mixer → Pan offset: place four points near beats 1/9/17/25, values 0/−0.5/+0.5/0. Record the actual ticks and values. Play through the second half; check the offset changes the stereo image without moving base pan.
5. **Mix and save.** View → Mixer, set Forge to −12 dB and drums to −9 dB. Clear mute/solo. Check both parts and master activity. Ctrl+S, wait for clean state and pending writes to settle. Type `saved` in the terminal. Wait for the original SHA-256 before the next edit.
6. **Interrupt.** Change only Forge to −18 dB, commit the field, leave the song dirty, do **not** save. Wait for a new sibling `Song.rizz.rune_*.rizz` and press Enter at the prompt to check. `controller/recovery.rs` coalesces workspace writes over 10 s; default can take 120 s. Record delay, filename and hash. No fresh checkpoint or wrong source: stop. Type `crash` only for this disposable project. The harness sends SIGKILL to its own first child; expected Python return code −9.
7. **Recover.** Second launch is argument-free. Check Welcome offers the correct project, inspect any review or missing-media notices and recover the newest edit. Check −18 dB, both clips, drum part and the four pan points. File → Save as… the printed `Recovered.rizz` sibling and quit normally. Never choose the original or checkpoint. The runner compares the original bytes.
8. **Cold reopen and delivery.** Third launch opens `Recovered.rizz`. Verify the same controls, editability, timing and playback without changing the document. File → Export / output… → Full song → 24-bit PCM → **Mix + stems** → Enter path…; use the printed existing `delivery` folder. Record preview, completion status, peak, any warning and actual directory. Quit after completion. Expect `Master.wav`, `02 - …` Forge and `03 - …` drums, no empty Audio 1 stem (`controller/export/stems.rs`). Expect stereo 16 s each (768,000 frames at 48 kHz). Confirm the drum stem is confined to the opening plus tail, the Forge repeats in the second half, and both start in sync with the master. Stems bypass groups/returns/master; don't require their sum to null against the master.

The runner measures file hashes, rate, frames, peak and first frame above −60 dBFS, and rejects wrong inventory, unequal rates, truncated, full-scale or effectively silent PCM. These checks don't prove the right notes, automation, recovery generation or audible output. Return the transcript, sink measurements, screenshots and per-step expected/observed results, including failed or skipped steps, against one pin. Keep a failed run separate from any retry.
