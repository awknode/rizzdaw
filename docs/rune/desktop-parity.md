# Desktop parity baseline: egui 0.9.0 → Rune Studio

> **Historical baseline at `1ffd283`.** See [the integrated Studio test route](studio-parity.md)
> for the changes since this inventory. The missing-command counts below describe
> the original build; they are not a current pass count.

**Reference:** shipping `apps/rizzdaw` at `origin/main` **745e4ab**. **Candidate:**
`experimental/rune` **1ffd283**, `studio` binary. Source audit only, before
the parity workstreams. No builds or journeys run for this comparison.

Rune can explore a verified song, play it, edit two levels, undo and save a
copy. **It cannot yet replace the desktop editor.** The first blockers are
safe project replacement/recovery, opening real projects with unavailable
media or plugins, and sharing a single editable session across tools. A
working mixer, transport, clip editor, device chain and WAV writer still leave
the browser, Studio editors, recording, routing, automation, production tools,
plugin lifecycle and Link journeys below.

## What counts

Trace the shipping [keymap](../../crates/rizz-ui/src/keymap/mod.rs) through
[`AppShell`](../../crates/rizz-ui/src/app_shell/mod.rs), Arrange,
[`RizzApp::actions`](../../apps/rizzdaw/src/app.rs) and
[`Session`](../../apps/rizzdaw/src/session.rs). Compare the actual Rune
[root and key handler](../../experimental/rune/src/bin/studio.rs),
[view bindings](../../experimental/rune/src/studio/art.rs),
[score](../../experimental/rune/src/studio/score.rs) and
[controller](../../experimental/rune/src/controller.rs). The two histories
fork at `de48e14`; `git diff 1ffd283 745e4ab -- apps/rizzdaw crates/rizz-ui`
changes only `apps/rizzdaw/src/acceptance_tests.rs`. The shipping workspace
version and release evidence moved forward. The 0.9 behavior below is already
in the shared production sources; that does **not** wire it into Rune.

Count a command only if the musician can invoke it in the same running Studio
on the current selection, document, engine and history. A controller method,
CLI operation, rendered mock, or second app opening its own document is not
that route. Use the [existing Rune evidence](integration-status.md) for the
narrower demonstrations. Keep the shipping app available for incomplete work.

### Command inventory

All **62** entries in `COMMANDS`, grouped by workflow. **Direct** = equivalent
action wired for Rune's supported edits (2); **Partial** = related interaction
with different scope, key or effect (8); **Missing** = no in-session route
(50); **Dev** = gated in egui, absent in Studio (2). These count entry points,
not tested passes or a percentage of the product. Keys are the shipping
defaults in command order; a dash means no table binding.

| Shipping `CommandId` | Keys | Rune at 1ffd283 |
|---|---|---|
| `NewProject`, `OpenProject` | Ctrl+N, Ctrl+O | Missing · startup path only |
| `Save`, `SaveAs` | Ctrl+S, Ctrl+Shift+S | Missing · Save copy never changes target or saved state |
| `ImportAudio` | — | Missing |
| `PlayStop` | Space | Partial · Space plays/pauses; Stop also seeks zero |
| `ReturnToStart`, `GoToStart`, `GoToEnd` | Enter, Home, End | Missing · Enter seeks selected clip |
| `ToggleLoop`, `LoopSelection`, `LoopOne`, `LoopTwo`, `LoopFour`, `LoopEight` | L, others — | Missing |
| `PreviousTrack`, `NextTrack`, `PreviousClip`, `NextClip` | Alt+↑/↓, Alt+←/→ | Partial · arrangement arrows select, including nearest clip in time on vertical moves |
| `FirstTrack`, `LastTrack`, `FirstClip`, `LastClip` | Alt+PgUp/PgDn, Alt+Home/End | Missing |
| `Undo`, `Redo` | Ctrl+Z, Ctrl+Y | Direct · buttons and command keys, also Shift+command+Z for redo |
| `Copy`, `Cut`, `Paste`, `Duplicate`, `SelectAll` | Ctrl+C/X/V/D/A | Missing |
| `Delete`, `Split`, `Consolidate`, `EditSelectedClip` | Delete, S, Ctrl+J, Ctrl+E | Missing |
| `NudgeLeft`, `NudgeRight`, `NudgeUp`, `NudgeDown` | ←/→/↑/↓ | Missing · Rune selects instead of moving |
| `Crossfade`, `ToggleAutoCrossfade` | — | Missing |
| `MidiStudio`, `Drums`, `Sampler`, `Record` | Alt+1/2/3/4 | Missing · viewing notes is not editing |
| `MixMap`, `Ideas`, `AgentLink` | Alt+5, Alt+6, — | Missing · footer says Link offline |
| `CommandPalette`, `ToggleBottomDock`, `ToggleBrowser` | Ctrl+K, Tab, — | Missing |
| `ToggleInspector` | I | Partial · resizable clip detail button, no track/multi-edit inspector |
| `ShowMixer`, `ShowDevices` | — | Missing · separate mixer and device lab |
| `ZoomIn`, `ZoomOut` | Ctrl+= or Ctrl++, Ctrl+− | Partial · buttons and anchored wheel, no command chords |
| `ZoomReset`, `ToggleOverview`, `ToggleReduceMotion` | Ctrl+0, others — | Missing · zoomed navigator is automatic; appearance cycling is separate |
| `About`, `ShowShortcuts` | — | Missing |
| `ToggleDevOverlay`, `StyleGallery` | F12, — | Dev · separate gallery is not the in-app toggle |

**Beyond the registry:** `app_shell/transport.rs` adds **Add audio track,
Collect and Save, Export WAV, Export JSON (debug), Plugin controls, Production
tools, Settings** to **Project**. `windows/workbench.rs` then opens **Print,
Plugin library, Arrange, Automation, Stretch, Rizz Rack**. None of those
seven menu routes or six tabs exists in this Rune snapshot. Also exercise
recent files, `FollowClip`, dock actions, drag targets, context menus, local
editor keys and dialogs; enumerating the palette alone misses them.

## Acceptance checklist by workflow

All boxes are open. Run through the UI with disposable copies and isolated
profiles. For each box record candidate commit, OS, fixture, input route,
expected vs observed state and evidence (tree/interaction trace plus project,
audio or file comparison where applicable). Compare against the pinned desktop.
For document edits check playback, undo/redo and reopen; for cancel, rejected
input and navigation check that history, dirty state and source files survive.
Mark hardware-dependent steps blocked until actually exercised. Paths below
are relative to `apps/rizzdaw/src` or `crates/rizz-ui/src` unless qualified.

### 1. Start, replace, save and recover · J-3, J-4, J-7

**Blocked:** Rune starts `RIZZ_PROJECT` or Night Market; loading and copy saving
are synchronous. `controller/project.rs` refuses newer read-only projects,
external track/master slots even bypassed, and missing/unverified media. The
[resident budget](controller.md) is 512 MiB with a 256 MiB per-file snapshot
cap. Copy publishes a fresh sibling `.rizz` via hard link; no in-place save,
dirty-close prompt, autosave, recovery UI or relink. Never silently substitute
dry audio or drop unsupported project data to pass an open test.

- [ ] Launch empty, by project argument and with null audio. Exercise the beat,
  notes and take quick starts. Open `.rizz` and `.rizz.json` via dialog and
  recent file; cancel or open a damaged file without replacing a good session.
- [ ] Edit, then try New, Open, recent/song and window close. Exercise Save,
  Don't Save, Cancel, cancelled file picker and failed save. Continue the
  pending action only when appropriate; a later edit during save stays dirty.
- [ ] Save, Save As from JSON to `.rizz`, export debug JSON and Collect and Save.
  Move the collection, reopen and compare media hashes, opaque fields, mix,
  Studio drafts, plugin bytes and paths. Check history survives collection,
  newer schema stays read-only and failed writes leave the previous file intact.
- [ ] Remove a WAV, then offer a wrong and correct replacement via Locate;
  test Leave offline. Verify relative/absolute fallback, silent placeholder,
  restored waveform and sound, and no collection of changed bytes.
- [ ] Interrupt a dirty autosave/save. Relaunch; test Restore, Discard, Open
  folder and deferred recovery. Try a corrupt newest generation, never-saved
  project, changed original and concurrent editor. No unrelated cleanup or
  silent overwrite. Compare `tests/recovery_safety.rs` and `tests/journeys.rs`
  under `apps/rizzdaw`.
- [ ] Make ten distinct edits including a continuous drag; undo ten, redo five,
  compare snapshots and Edit menu labels. Cancel a drag or submit an equal
  value without losing redo; a real new edit clears it. Failed plan submission
  must leave the document and history in sync with the engine.

### 2. Find commands, navigate the workspace and import · J-1

**Partial:** Rune has focused arrangement selection, Escape to refocus,
three appearances and a bottom detail resize grip. It lacks the shell and
library. See `app/workspace.rs`, `app/workspace/shortcuts.rs`, `app/library*`,
`app/sample_drop.rs`, `app_shell/docks*` and [browser guide](../inspire-browser.md).

- [ ] Search Ctrl+K by label/keyword; run commands, reopen recent and insert
  an available device at the intended destination. Match Help shortcuts and
  About. Check disabled actions, status, progress, actionable errors and toasts.
- [ ] Toggle and resize browser, inspector and dock; switch Mixer/Devices and
  full mixer. Dock, float, compact, expand and close Studio; reopen and check
  saved layout. Test Reduce motion and developer-only overlay/gallery gating.
- [ ] Try the table keys in Arrange and with search, exact-value edit, popup,
  modal, floating tool and active take focused. Text owns Ctrl+A/Z/Y; Escape
  closes the innermost popup first. Closing the palette returns editor keys;
  Alt+1–6 and the palette cannot interrupt a take.
- [ ] Choose/refresh a folder; filter factory/user, favorites, recent and type.
  Search tags, inspect waveform, audition/stop and sync loops. Null output must
  disclose silent preview. Favorite and reopen. Open a template/song with the
  dirty guard, load a kit, add MIDI and send one sample to Sampler without
  creating a timeline clip.
- [ ] Add an audio track and verify selection. Compare Import Audio (tick 0),
  browser Add (playhead), browser drag and OS drop (drop tick/track). Drop two
  WAVs onto empty space; check track placement, progress, peaks, resampling and
  sound. Try FLAC, OGG, MP3 and corrupt input; report failure without a bad clip.

### 3. Play, loop and choose audio · J-1, J-2

**Partial:** Rune defaults to timed null; `RIZZ_AUDIO=1` requests default CPAL.
It has bar seeks, live cursor, bar/beat and stereo master peaks. The footer
rate is the document hint. Loss stops telemetry and requires save-copy/reopen.
See `app_shell/{transport,studio}.rs`, `audio.rs`, `windows.rs`, `tests/studio_loop.rs`.

- [ ] Start mid-song, Space twice: egui Stop returns to the play start, unlike
  Rune pause. Enter/Home seek zero, End seeks project end. Seek while playing;
  edit tempo and verify ruler, bar.beat.tick, playhead and audible timing agree.
- [ ] Drag a ruler loop, loop a multi-clip span, set 1/2/4/8 bars from the
  playhead's bar, toggle L independently, undo each and reopen. Test empty
  selection and wrapping a transient across a block boundary.
- [ ] Switch scope/spectrum, inspect actual rate/buffer, CPU, xruns and master
  clip count during playback and after stop. Compare null and real outputs.
- [ ] Settings → Audio: select system default or named device, rate and buffer,
  apply and relaunch. Change rate, unplug/change default, then Reconnect or
  Choose device. Check stopped transport, loss banner, no stale meters or
  stale plan edits, rebuilt media/plugin graph and correct musical position.

### 4. Arrange and inspect a song · J-1, J-4

**Partial:** Rune shows verified peaks, MIDI and a limited drum projection,
wheel pan/zoom and a zoomed occupancy slider. Its inspector steps clip gain
and track volume by 1 dB or Shift+arrow 0.1 dB. `studio/score.rs` builds
the clip index, song extent, 96-bin overview, peaks and patterns on load.
Structural edits and undo must refresh these together and resolve selection
by stable IDs rather than stale row numbers. See `views/arrange/*`,
`app/inspector*`, `session/arrange/*` and [Arrange](../flow-arrange.md).

- [ ] Use all eight Alt navigation commands with empty tracks, folded folders,
  overlapping and identically named clips. Reveal and announce selection.
  Toggle musical/waveform previews; resize rows, Ctrl+wheel zoom at cursor,
  pan, Fit, Follow, seek and resize the overview viewport. Recheck a short hit
  after moving the last clip beyond the old song end and undoing.
- [ ] Click, Shift-click, marquee and select all. Move a group by one bar
  (3,840 ticks), bypass snap with Alt, nudge time/track and reject invalid
  edges. Check snap ghost, one drag/undo, both trims, Shift-repeat, corner
  fades, gain handle, S split and Ctrl+click split.
- [ ] Copy/cut/paste at playhead, duplicate, delete and consolidate. Check
  relative placement, new IDs, same-track gaps in rendered audio and retained
  editability of compatible MIDI. Try an invalid mixed selection.
- [ ] Inspector: rename track, edit volume/pan/mute/solo; enter start, duration,
  signed left trim, gain, fade lengths and shape on one or multiple clips.
  Check mixed values and source offset. Verify **−120…+24 dB or `-inf`** in
  Inspector and Production tools → Arrange (`rizzdaw-cli/src/clip_gain.rs`
  under `apps`); reject a frozen member atomically, including equal-value edits.
- [ ] Open a specific overlapping layer. Link/repeat, update the shared source,
  keep trims/levels independent, unlink and edit again. Toggle automatic and
  selected crossfades; isolated partial overlaps blend, stacked takes do not.
- [ ] Production tools → Arrange: test snap strength and reverse offset, ripple
  move/delete, slip within native audio, batch gain/silence/fades/crossfades,
  select track clips and duplicate track. Verify gaps, unaffected lanes,
  fresh device IDs, preserved routing and cleared solo.
- [ ] Create, rename, recolor, jump to, loop and delete markers/sections as
  applicable. Reject overlapping sections. Create a visual folder, change
  membership, fold/expand and ungroup without changing audio routing.

### 5. Compose, audition and commit Studio drafts

**Missing:** the score is a projection, not a draft editor. Its drum reader
looks at at most 16 steps per pad. The standalone [device lab](device.md)
does not apply a patch to a song. See `studio/{panel,follow,track_tone}*`,
`midi/*`, `studio/drums/*`, `sampler/*` and `apps/rizzdaw/tests/workspace.rs`.

- [ ] Click a clip or use Ctrl+E to open its correct source editor by clip ID
  even in waveform mode. Shift-select/drag must not open it. Test protected
  draft replacement/cancel, Return to draft, Ctrl+Space preview, repeat/stop,
  target track/playhead, update in place vs add/print and undo after reopening
  the editor. Preview or browsing alone must not commit an arrangement change.
- [ ] Piano roll: create, move, resize, copy and erase notes, paint velocity,
  page/zoom, change bars/grid, quantize, transpose, fit scale and undo locally.
  Import/export MIDI. Generate chords, bass and arpeggio with swing; cancel
  then commit. Preview [Groove](../groove.md) by scope, seed/reroll, timing,
  velocity, probability, repeats, ghosts, scale, chord, inversion and strum.
- [ ] Play computer keys and MIDI input, rescan/disconnect, Panic, loop overdub
  a draft and separately record into a new arrangement MIDI clip. Check sustain,
  stop, held-note release and local vs song history. Select Synth/Use sampler.
- [ ] [Track tone](../inspire-synth.md): browse/reset a sound, edit oscillators,
  filter, envelope, matrix, macros, arp and FX. Compare Use in piano roll with
  Apply track tone, add another MIDI clip to that track, unlink and freeze/thaw.
- [ ] Drums: start a preset or empty rack, edit 4–16 pads and 16/32/64 steps,
  banks, velocity, swing, cycle, chance, ratchets, pitch/pan, fills, variations
  and row actions. Load/drop slices, save a bank, import/export beat JSON,
  undo locally, update a beat, print audio and print active pads as separate
  tracks with one project undo. This is not a general stems export dialog.
- [ ] [Sampler](../inspire-sampler.md): load file, trimmed clip, last take and
  Ctrl-drag a range as a layer. Compare whole-source load. Detect/adjust cuts,
  pitch and BPM, fit/stretch, map slices or keys, edit envelope, reverse,
  zones, round robin and loop/ping-pong. Audition by key/velocity, print region
  or beat grid, Slice to Drums, undo and retry an offline saved source.

### 6. Record, align and comp takes

**Missing; hardware blocked** for real capture, monitoring and timing. Use
`capture/*`, `studio/{arm,takes}.rs`, `app/comp.rs` and [Performance](../performance.md).

- [ ] Open Record, arm/disarm one header, choose Overdub here or record on a
  new track. Verify destination and tick without opening input or changing
  history. Null audio must keep capture disabled. Choose channel, mono/stereo,
  preferences, meter and monitor; check peaks on the armed track.
- [ ] Set offset manually, compare WAV timing and exercise confirmed loopback
  calibration. Reject an ambiguous reading. Punch four bars at 120 BPM/48 kHz
  (384,000 frames per pass), with loop playback off, count-in, click and Play
  along. Check backing bypasses external plugins. Test multiple passes, Space
  stop, cancel, input loss and unfinished-file recovery to a separate copy.
- [ ] Review/import session takes, send last take to Sampler, expand take lanes,
  Listen, drag two different phrases with/without snap, Use all, Revert, undo,
  collect and reopen. Verify chosen phrases and latest-pass fallback by ear.

### 7. Mix, route and process · J-2

**Partial outside Studio:** the [mixer binary](mixer.md) owns a separate
controller, track fader/pan and stereo meters; the master is for inspection.
Studio's selected clip detail cannot replace this bank. See `app/mixer.rs`,
`views/{mixer,devices}/*`, `session/fx.rs`, `canvas/*` and `session/mix.rs`.

- [ ] Follow selection between header, inspector, mixer and devices. Scroll,
  switch narrow/expanded/full, resize/reset a strip. Adjust track/master while
  playing, type/fine/reset, pan, mute and solo; compare live output, RMS,
  peak hold, latch and Clear peaks vs cumulative master clipping. Production
  does not supply live compressor GR or paired scope samples ([limits](../inspire-mixer.md)).
- [ ] Create room/echo returns, send, adjust and disconnect. In Mix Map add a
  group, move/name cards, fit/auto-layout, change output, post-fader copy and
  duck source/depth. Reject feedback; confirm removal and undo. Verify the
  same routes and audible solo isolation in the channel bank.
- [ ] In Mix Map create and edit volume, pan and cutoff curves by point, tick,
  playhead and preset; navigate/delete/clear one curve and compare playback.
  Keep these distinct from effect lanes and instrument steps.
- [ ] Target track and master via browser and chain picker. Exercise all 16
  `BuiltinKind::ALL` entries: GainPan, Filter, Compressor, Equalizer, Reverb,
  Delay, Chorus, Flanger, Phaser, Saturation, Distortion, Multiband, Gate,
  DeEsser, Limiter, Imager. Check continuous/discrete controls, filter handle,
  EQ response, compressor curve, presets/reset where offered, bypass, move,
  copy/remove, latency and invalid-sample indications. Append factory FX,
  copy/paste and save/load portable native chain JSON.

### 8. Host effects and instruments · J-5

**Blocked:** Rune uses `NoPlugins`. An [editor ownership probe](editors.md)
does not provide scan, runtime, Win32 parenting or state capture. Compare
`windows.rs`, `plugins.rs`, `session/library*`, `studio/{live_clap,print,automation}.rs`,
`apps/rizzdaw/tests/{plugin_state,instrument_print}.rs` and [plugin library](../flow-plugins.md).

- [ ] Settings: add/remove CLAP and VST3 folders, scan with the companion CLI,
  cancel/rescan, quarantine a failed probe, retry one/all. Production tools →
  Plugin library: filter/sort by vendor, category, format, favorites and stereo
  support. Show unsupported reasons. Review target, module and ID, cancel then
  trust a known fixture. Reject a changed module between review and confirmation.
- [ ] Adjust generic and native controls, open/resize/close a real editor,
  service callbacks, restart/latency and remove during playback. Save immediately
  after edits, including bypass and retirement. Check undo and exact state on
  reopen; missing/rejected effects pass through, retain bytes and allow Retry
  restore. Capture/recall A/B, transfer matching `.rizzpreset` and append a
  copied chain with independent IDs. Clear copies on project replacement.
- [ ] Load a supported live instrument on a MIDI track, release keys, write,
  replace and remove parameter steps. Reopen: require fresh session approval.
  Separately print a draft in a child process, remember/clear a patch, discover
  continuous parameters, print stepped automation and reject stale results.

### 9. Finish production edits and deliver audio · J-6

**Missing:** no workbench or export in this Studio snapshot. Compare
`windows/workbench.rs`, `session/{lanes,stretch,rack,freeze}*`, `media/*`,
`export.rs`, `export/mastering/*` and `apps/rizzdaw/tests/export.rs`.

- [ ] **[Automation](../flow-automation.md):** create track/master continuous
  effect lanes, including eligible last-touched plugin controls. Drag, duplicate,
  delete, edit Step/Linear/Curved segments. Compare Read/Touch/Latch/Write,
  discard vs commit on stop/loop, undo and reopen in Read. Native editor touch
  may identify a target; it is not the pass-recording source.
- [ ] **[Stretch](../stretch.md):** compare simple clip-menu duration/pitch
  render with BPM/key estimation, Match project (96→120 BPM gives 80% duration),
  cents, reverse, Beats/Balanced/Tonal, ordered warp markers and dry preview.
  Cancel, reject stale clip/tempo, print and undo; preserve source, clip ID and
  scaled fades. Test linked/frozen restrictions.
- [ ] **[Rizz Rack](../rizz-rack.md):** stage factory and JSON presets; compare
  Clip FX with Synth layers. Edit parallel chains, key/velocity zones, serial
  stages, macro mappings and auto-pan. Revert, apply once, bypass, remove,
  reopen and compare rendered output. Check incompatible tracks stay guarded.
- [ ] **[Print](../flow-print.md):** freeze a chain, save/reopen then restore
  originals including plugin state. Compare Bounce in place and undo. Inserts
  print; fader, sends and master stay live. Reject changed sources mid-job.
- [ ] **Export WAV:** render unsaved stereo master from origin through last
  clip. Compare engine/custom rate, block sizes, Float32 and PCM24 dither,
  progress, cancel, collision, missing CLI/plugin and unapproved instrument.
  Check no partial publication, skip vs complete level check (peak, RMS,
  integrated loudness, correlation, clipped samples). Compare deterministic
  fixture samples with desktop/CLI separately from plugin variance.
- [ ] **[Mastering](../mastering.md):** render private A, load/remove reference
  B, compare plots and loudness-matched listening, position and stop. Check
  null visual-only path, normalization Off/Loudness/True peak, ceiling priority,
  export master and cancellation without replacing an existing output.

### 10. Ideas, Agent Link and 0.9 production boundaries

**Missing:** `coach*` and `link*` have no Rune Studio counterpart. The
[Rune review fixture](review-fixture.md) is offline. Use the pinned
[Windows 0.9 evidence](https://github.com/mojomast/rizzdaw/blob/745e4ab/docs/evidence/windows-core-090.md)
alongside `git show 745e4ab:docs/STATUS.md`; the Rune branch status starts at 0.8.3.

- [ ] Ideas: select a track, preview fade/pan/filter/level/send/duck phrases,
  compare F1–F3 variations, save/load recipe, reject ambiguous or conflicting
  targets. Preview is clean; Apply is one undoable edit.
- [ ] Agent Link v1: pair status-only, then separately allow transport. Check
  private pairing file, visible permission, pause while busy, expiry and
  Ctrl+Alt+D disconnect. Deny proposal/edit/record requests. Authenticated v2
  is draft; do not expose proposal approval as a shipping command.
- [ ] **Plugin policy:** with `RIZZ_MAIN_ONLY` unset keep CR-006 main-stereo
  VST3 with auxiliaries deactivated and strict multi-port CLAP. With both
  Surge XT variants scanned choose a supported entry, not the first name match
  (the production acceptance change). Separately check `0` strict, `1`
  experimental projection and rollback with fresh probe results.
- [ ] **Media policy:** keep serial DSP and resident media by default. Test
  `RIZZ_PAGED_PLAYBACK=1` and `RIZZ_PAGED_EXPORT=1` separately with eligible
  WAVs and changed bytes. Check the playback notice, retry and limitations
  on consolidation, backing capture and resident previews. These are opt-ins,
  not desktop preferences. Saved-project range `review` and revision-checked
  gain `plan`/`apply` are CLI operations, not missing egui menu commands.

## Evidence required before switching desktops

- [ ] Repeat J-1 through J-7 from [SPEC §1.2](../SPEC.md) and the workflows
  above against the same fixtures. Extend the [Night Market journey](../../experimental/rune/src/studio/journey.rs)
  beyond click → gain → copy → reopen. Replay `nightdrive_production_acceptance`
  (`acceptance_tests.rs`) through actual UI actions: compose → stretch → rack
  → trusted instrument/effect → freeze/thaw → bounce → save/reopen → export.
  Session or CLI tests alone cannot verify discovery, focus or handoffs.
- [ ] Compare keyboard-only navigation, accessible names/values, disabled and
  focus states, contrast, scaling and occlusion at 1280×720 and 2560×1440,
  100% and 150%. Verify with native assistive technology. Run the paired
  [performance protocol](performance.md), including stopped idle, playback,
  zoomed and dense navigation. Record input and settled frames separately.
- [ ] **Native evidence blocked in this audit:** Windows real output/input,
  device loss, plugin windows, GPU timings, listening and owner visual review.
  Follow the [Windows handoff](windows-handoff.md); keep failures and unrun
  cases visible. Linux null playback and screenshots cannot close these gates.
