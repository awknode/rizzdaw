# Desktop command inventory: egui 0.9.0 → Rune Studio

**Shipping desktop:** `apps/rizzdaw` at `745e4ab`. **Integrated Rune:**
`experimental/rune` at `411d12e`, `studio` binary. Source audit only; no builds
or UI journeys run for this comparison. See the [Studio walkthrough](studio-parity.md)
for a session using the integrated tools. [R2 additions](#r2-additions)
are separate from this inventory.

Rune now shares a song and history across Arrange, Edit, Mixer, Devices,
MIDI, Drums, Browser, Sampler, Mix Map and Export. Keep the shipping desktop
available, especially for projects with external inserts or missing audio,
recording, production edits and device setup.

## What counts

Trace the shipping [keymap](../../crates/rizz-ui/src/keymap/mod.rs) through
[`AppShell`](../../crates/rizz-ui/src/app_shell/mod.rs), Arrange,
[`RizzApp::actions`](../../apps/rizzdaw/src/app.rs) and
[`Session`](../../apps/rizzdaw/src/session.rs). Compare the actual Rune
[root and key handler](../../experimental/rune/src/bin/studio.rs),
[palette](../../experimental/rune/src/studio/commands.rs),
[timeline](../../experimental/rune/src/studio/art.rs),
[edit shortcuts](../../experimental/rune/src/studio/edit.rs),
[session](../../experimental/rune/src/studio/session.rs) and
[controller](../../experimental/rune/src/controller.rs).
`git diff 411d12e 745e4ab -- apps/rizzdaw crates/rizz-ui` changes only
`apps/rizzdaw/src/acceptance_tests.rs`. Sharing production sources does
**not** wire the desktop UI into Rune.

Count a command only if the musician can invoke it in the same running Studio
on the current selection, document, engine and history. A controller method,
CLI operation, rendered mock, or second app opening its own document is not
that route. Use the [existing Rune evidence](integration-status.md) for the
narrower demonstrations. Keep the shipping app available for incomplete work.

### Command inventory

All **62** shipping `COMMANDS` entries, grouped by workflow: **42 direct,
8 alternative, 12 missing** at `411d12e`. **Direct** means
the action or tool launch is wired for supported data, with the shipping key
where assigned. **Alternative** means a different route, scope or outcome.
**Missing** means no in-session equivalent, including two developer-only
entries. These are entry points, not tested passes or full tool equivalence.
Keys are shipping defaults in command order; a dash means no registry key.
Use **Ctrl+1** for Arrange or **Ctrl+4** for Edit. Focus the timeline for
navigation and nudges; the palette and text fields have their own key handling.

| Shipping `CommandId` | Keys | Rune at `411d12e` |
|---|---|---|
| `NewProject`, `OpenProject` | Ctrl+N, Ctrl+O | Direct · New asks for a file and creates one track. Dirty replacement offers Discard or Cancel. |
| `Save` | Ctrl+S | Alternative · Save as on opened files and Windows; in-place only for eligible Unix targets created this session. |
| `SaveAs` | Ctrl+Shift+S | Direct · adopts a fresh `.rizz` sibling. Save copy leaves target and dirty state alone. |
| `ImportAudio` | — | Alternative · Ctrl+I imports PCM/float WAV at the playhead on the selected track, not tick zero. |
| `PlayStop` | Space | Alternative · Space plays/pauses; Stop seeks zero rather than the play start. |
| `ReturnToStart` | Enter | Alternative · use Home. Enter seeks the selected clip. |
| `GoToStart`, `GoToEnd` | Home, End | Direct · zero or last clip end with timeline focus. |
| `ToggleLoop`, `LoopSelection` | L, — | Direct · L in Arrange/Edit; Edit → Loop clip spans the selection, including groups. |
| `LoopOne`, `LoopTwo`, `LoopFour`, `LoopEight` | — | Direct · Edit or Ctrl+K, from the current bar. |
| `PreviousTrack`, `NextTrack`, `PreviousClip`, `NextClip` | Alt+↑/↓, Alt+←/→ | Direct · plain arrows also select in Arrange. |
| `FirstTrack`, `LastTrack`, `FirstClip`, `LastClip` | Alt+PgUp/PgDn, Alt+Home/End | Direct · first/last lane or clip within lane. |
| `Undo`, `Redo` | Ctrl+Z, Ctrl+Y | Direct · song history; Ctrl+Shift+Z also redoes. |
| `Copy`, `Cut`, `Paste`, `Duplicate`, `SelectAll`, `Delete` | Ctrl+C/X/V/D/A, Delete | Direct · Arrange/Edit; Shift-click for groups. Paste targets the selected lane at the playhead. |
| `Split` | S | Direct · one clip at the playhead in Arrange/Edit. |
| `Consolidate` | Ctrl+J | Missing · see incoming Bounce. |
| `EditSelectedClip` | Ctrl+E | Alternative · opens Edit, not the matching source editor. Choose MIDI, Drums or Sampler explicitly. |
| `NudgeLeft`, `NudgeRight`, `NudgeUp`, `NudgeDown` | ←/→/↑/↓ | Direct · Edit timeline only; move the current clip by Step or one lane. |
| `Crossfade`, `ToggleAutoCrossfade` | — | Missing · Edit changes individual fades, not paired overlaps. |
| `MidiStudio`, `Drums`, `Sampler` | Alt+1/2/3 | Direct · launch narrower editors (§5); Ctrl+5/6 also open MIDI/Drums. |
| `Record` | Alt+4 | Missing · see incoming Record. |
| `MixMap` | Alt+5 | Direct · also Ctrl+9 or Ctrl+K → Routing. Channel rows rather than movable cards. |
| `Ideas`, `AgentLink` | Alt+6, — | Missing · offline review is separate. |
| `CommandPalette` | Ctrl+K | Direct · search labels and displayed shortcuts, arrows then Enter or click. No dynamic recent-file or device list. |
| `ToggleBottomDock` | Tab | Missing · workspace switching does not toggle a dock. |
| `ToggleBrowser` | — | Alternative · Ctrl+7 opens a project-media page; Ctrl+1 returns to Arrange. |
| `ToggleInspector` | I | Alternative · Arrange/Edit toggles clip detail in Arrange, not a track/multi-edit inspector. |
| `ShowMixer`, `ShowDevices` | — | Direct · Ctrl+2/3 or workspace tabs. |
| `ZoomIn`, `ZoomOut`, `ZoomReset` | Ctrl+= or Ctrl++, Ctrl+−, Ctrl+0 | Direct · Arrange/Edit or Ctrl+K; reset fits the song. |
| `ToggleOverview`, `ToggleReduceMotion` | — | Missing · navigator appears automatically when zoomed; appearance cycling is separate. |
| `ShowShortcuts` | — | Alternative · Ctrl+K displays some bindings, not a complete Help table. |
| `About` | — | Missing |
| `ToggleDevOverlay`, `StyleGallery` | F12, — | Missing · developer-gated in egui; standalone gallery does not count. |

### Beyond the registry at `411d12e`

The shipping [Project menu](../../crates/rizz-ui/src/app_shell/transport.rs)
adds seven actions. **Add audio track** is direct via Edit or Ctrl+K.
**Export WAV** is direct via Ctrl+8 with a narrower output workflow (§9).
**Collect and Save**, **Export JSON (debug)**, **Plugin controls** and
**Settings** are missing. **Production tools** has alternatives for parts
of two of its six [tabs](../../apps/rizzdaw/src/windows/workbench.rs):
**Print** → Freeze/Thaw for supported synth tracks, **Arrange** → Edit
for basic moves, trims and fades. **Plugin library**, **Automation**,
**Stretch** and **Rizz Rack** are missing. Recent files, clip following,
drop targets, local editor keys and dialogs also need separate comparison.

### R2 additions

Use **Tools ›** or **Ctrl+K**. Against the inventory above, Consolidate
(Ctrl+J), Record (Alt+4), Ideas (Alt+6), ToggleOverview, ToggleReduceMotion
and About now have routes; Crossfade is available via Comp on isolated pairs.
That gives **48 direct, 9 alternative and 5 missing** registry entries by
source inspection. Missing: ToggleAutoCrossfade, AgentLink, ToggleBottomDock
and the two developer entries. Scope and validation still differ by workflow.
Collect, track management and hardware configuration are outside this count.

| Route | What to compare with desktop | Boundary |
|---|---|---|
| Ctrl+K → Automation | Track/master built-in effect envelopes: add, drag or delete points; Step, Linear and Curved segments. | Read mode for eligible continuous parameters; no Touch/Latch/Write pass or plugin lane claim. |
| Ctrl+K → Record | Choose input and channels, count-in and click. Arm, record, stop and commit a WAV or cancel. | No monitoring, punch or calibration; cancel can leave a WAV. Hardware unverified. |
| Ctrl+K → Comp | Pick phrases, loop intersections or whole takes; revert. Add/remove an equal-power crossfade on an isolated partial overlap. | Takes must share start and length. Manual transitions do not provide automatic crossfades. |
| Ctrl+K → Stretch | Estimate BPM/key, adjust duration, pitch, reverse and warp markers, then print to a new WAV. | Draft changes stay local until print; estimation alone is not Match project or audible preview. |
| Ctrl+K → Relink | Locate exact audio matches for an unavailable project, save and open a repaired sibling. | All missing references need verified matches. No Leave offline or substitution of changed audio. |
| Ctrl+K → Bounce | Print a muted track copy, bounce in place with built-in inserts, or consolidate a same-track selection dry. | Consolidation produces audio, not editable MIDI. This is separate from master export and synth Freeze/Thaw. |
| Ctrl+K → Plugins | Review scanned stereo effects, explicitly activate offline inserts or add an approved effect. | Session-local authorization; opening a song alone must not load native code. No instrument, native editor or Windows lifecycle sign-off. |
| Ctrl+K → Settings | Choose output, buffer, rate and display preferences. | Rate changes require clean history. No live plugin transfer. |
| Ctrl+K → Tracks | Rename, recolor, lock, reorder and create tracks. | Frozen and protected data restrict editing. |
| Ctrl+K → Ideas | Choose a phrase, compare alternatives and apply; open or save recipes. | Local planning only. |

## Acceptance checklist by workflow

The notes below describe `411d12e`; the boxes are desktop comparison targets,
including features still absent in Rune. All boxes are open. Run through the
UI with disposable copies and isolated profiles. For each box record
candidate commit, OS, fixture, input route,
expected vs observed state and evidence (tree/interaction trace plus project,
audio or file comparison where applicable). Compare against the pinned desktop.
For document edits check playback, undo/redo and reopen; for cancel, rejected
input and navigation check that history, dirty state and source files survive.
Mark hardware-dependent steps blocked until actually exercised. Paths below
are relative to `apps/rizzdaw/src` or `crates/rizz-ui/src` unless qualified.

### 1. Start, replace, save and recover · J-3, J-4, J-7

**Partial:** New/Open and close guard dirty edits with Discard or Cancel;
cancel first to save. Fresh siblings require hard links. Eligible Unix saves
check identity and keep a backup; concurrent writers are unsupported. Rune's
[recovery](recovery.md) offers newer sibling checkpoints, independent of
desktop recovery. `controller/project.rs` rejects newer read-only projects,
external track/master inserts even bypassed, and missing/unverified media.
The [resident budget](controller.md) is 512 MiB with a 256 MiB per-file
snapshot cap. Loading and saving can block the UI.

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

**Partial:** Ctrl+K searches actions. Browser searches resident media by
filename, shows a waveform, places audio at the playhead and opens bundled
examples. It is not the desktop folder library or audition system. Ctrl+I
accepts WAV up to 64 MiB subject to admission; single-file drop is separate
from multi-file placement. See `app/workspace.rs`,
`app/workspace/shortcuts.rs`, `app/library*`,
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

**Partial:** Drag a single clip across time or lanes; start with Shift for
tick precision. Group clipboard, delete and loop actions do not imply group
dragging. Edit steps trims and fades; Arrange detail steps clip gain and
track volume. Check `studio/score.rs` projections and stable selection after
structural edits and undo. See `views/arrange/*`,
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

**Partial:** MIDI adds one-bar patterns and edits notes and velocity. Drums
edits embedded rack steps and velocity by rendering new WAVs. Sampler uses
transient slice settings and prints a pad or bar at track end. These routes
do not cover the desktop draft lifecycle. See `studio/{panel,follow,track_tone}*`,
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

**Partial:** Studio has track faders, pan, mute, solo, a pinned master,
track/master built-in chains and a Mix Map for buses, outputs, sends and
ducking. Compare the integrated pages, not the [mixer binary](mixer.md).
See `app/mixer.rs`,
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

**Partial:** Ctrl+K offers synth Freeze/Thaw. [Export](export.md) renders
the master to a sibling WAV (Float32, PCM24 or PCM16). Song, loop and clip
span choose time, not isolation: other audible tracks remain in the mix.
Finish export before switching or closing. No mastering dialog. Compare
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
