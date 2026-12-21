# NL1 · native verification worksheet (T-224, draft)

The integrated SHA, final task list, [Linux evidence](../evidence/next-level-nl1-linux.md)
and completed acceptance runs must accompany the eventual handoff. This
worksheet collects native checks while the preview is still being built.

For a later candidate, use the exact SHA in its handoff, and record the
last verified baseline separately. The [frontend consumption matrix](../next-level/frontend-consumption.md)
lists shared entry points and the capture and score-wire constraints for Rune.
Run the standalone preview before combining histories in the Windows worktree.

## Published Linux checkpoint · `800e9fbf` · 58/64

Use [this exact preview](https://github.com/mojomast/rizzdaw/commit/800e9fbf20a73d8aadee2c6e47810e0ecf88c982)
when comparing with the [33-stage run](../next-level/ledger.md#published-800e9fbf--5864-nl1--2026-12-15).
This checkpoint adds A9, V10 and U2 and includes the Pressure Lock starter.
Record Windows outcomes separately, including native device and DPI evidence.

- Run `cargo test --locked --release -p rizzdaw-cli --test forge_presets -- --include-ignored --nocapture --test-threads=1`.
  Check all 128 presets at C1, C3 and C5. Compare 384 audible, unclipped bars
  with the [bank measurements](../evidence/T-282-review-linux.md). Check the
  48 mapped presets in `actions`. On Crosswalk verify that setting M1 to
  0.75 removes the rate pattern and selects 1/16 after save/reopen.
- On a copy of the trusted rate-pattern project below, add a Flow curve for
  `forge.filter1.cutoff`. Edit a point, play through a wrap, undo, redo and
  save. Reopen via trusted open and ordinary Open. Compare both stereo
  renders; retain the saved file and its relative backing directory together.
  Compare [the M4 evidence](../evidence/T-283-review-linux.md).
- Run the [A7 fixtures](../evidence/T-285-review-linux.md) at both tempi.
  Record the first activation beat separately from complete interior bars.
  Check the riser ending and the first clean sample after a bounded effect.

Use this same SHA for the V10 editor, U2 Forge audition and G1 Pressure
Lock checks below. For device sign-off retain both Q2 slopes, the
Q5 hardware soak, and J8 captures at each display scale. The real plugin
sidechain matrix is tracked under NL2 in Routing below.

## Editor, browser and review checks at `800e9fbf`

Use the published preview containing each indicated change. Record `git rev-parse HEAD`
and verify ancestry before each group. Stop on a failed check. Keep the
desktop executable and its release CLI together. Use a disposable folder
and a new profile for Welcome.

```powershell
cargo build --locked --release -p rizzdaw -p rizzdaw-cli
if ($LASTEXITCODE) { throw 'Build failed' }
$cli = (Resolve-Path 'target/release/rizzdaw-cli.exe').Path
$run = Join-Path $env:TEMP ('nl1-' + [guid]::NewGuid())
New-Item -ItemType Directory -Path $run -ErrorAction Stop | Out-Null
git rev-parse HEAD
Get-FileHash -Algorithm SHA256 -LiteralPath $cli
```

**V10 `e4c97ece`.** Open a trusted project with a saved synth. Compare
[all four pages](../evidence/T-284-review-linux.md) at 1280×720 and again
after moving to a higher-DPI monitor. In Simple, try Crosswalk, change the
rate, cancel and check that the original sound remains. Apply one change,
undo, redo and reopen. On Filter, use unlike filters and check each curve.
Leave a new edit unapplied. Try a second preset, switching projects and
closing the app. Resolve the draft, make another change and verify a fresh
close prompt. Record focus, narration, keyboard traversal and live audio.

**U2 `159aa785`.** Use Files to audition a tagged tonal loop with a changed
tonic and **Sync loops**. Compare its duration and pitch with the original
import. On a regular track, check MIDI Enter at the playhead, lane drop at
the snapped tick and **+** on a new track. Press Escape during import and
verify no new clip or Recent entry. Load a Forge preset with Enter and then
by lane drop. Check that each reaches the intended draft before Apply.

On previews containing `159aa785`, run `cargo test --locked -p rizz-media --test decode`.
Try a complete loop and a truncated copy with a declared WAV or FLAC frame
count. Only the complete loop should start and enter Recent. For a long
one-shot, compare the six-second audition with a full original import.
Test a nonfinite float WAV in a disposable folder with null audio. Confirm
it does not produce a waveform or a successful-use receipt. See [audio
preview limits](../inspire-browser.md#audio-preview-limits) and the
[Linux browser results](../evidence/T-269-review-linux.md).

**D1 `0f2b4f39`.** Follow the [Forge](../forge.md) and [bass](../sound-bass.md)
guides. Capture the Simple and Mod pages, Files with the Wobble bank, and
the Pressure Lock arrangement at the drop on the same preview. Include the
commit, monitor scale and pixel dimensions. Verify Space auditions a focused
chain and Enter inserts it in one undo step. These captures are for the
development tour. The G7 showcase remains separate.

**A9 `a39a63ca`.** Run with the matching CLI. Confirm `rizz_listen` and
`rizz_critique` require `--allow-review` independently of write permission.
Record NTFS junction, reparse-point and same-path replacement results,
including any skipped checks. Verify the saved project bytes after review.

```powershell
git merge-base --is-ancestor a39a63ca HEAD
if ($LASTEXITCODE) { throw 'A9 required' }
$priorCli = $env:RIZZ_TEST_CLI
try {
    $env:RIZZ_TEST_CLI = $cli
    python -B tools/test_workshop_review.py
    if ($LASTEXITCODE) { throw 'Workshop review failed' }
    python -B scripts/check-mcp.py --cli $cli
    if ($LASTEXITCODE) { throw 'MCP checks failed' }
    cargo test --locked --release -p rizzdaw-cli --test workshop_report
    if ($LASTEXITCODE) { throw 'Workshop admission failed' }
} finally { $env:RIZZ_TEST_CLI = $priorCli }
```

**G1 `ba57369b`.** Choose **Welcome → Start from a style → Dubstep**.
Check the ten-second preview starts at the first drop (bar 25). Switch to
Glass Orchard while preparing; verify no late audio. Hold **Cancel preparation**
during generation and release it after completion. Verify the project hasn't
changed. Then create and reopen Pressure Lock. Listen to both builds, the
one-beat handoff into each drop, kick/sub separation and bass movement on
speakers. Retain the 64-bar projects, drop excerpts, reports and a listening
verdict. Compare [the nine J2 measurements](../evidence/T-286-pressure-linux.md)
per drop and confirm both local master hashes agree.

The [automated edit check](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7770343871)
first appears on `task/T-286-nl-g1` at `adcffbc0`, after `7607e14c`. Run it
with a matching absolute release `RIZZ_TEST_CLI` and record one named pass.
It uses null audio and removes its temporary song. Retain a separate project
for the playback checks below.

For the editability check, use a fresh F minor, seed 7 project. Keep the
original and work on a copy. Reopen it via **Project → Open trusted Forge
project…** before editing the instruments. Record a before/after for each:

1. At bar 17 select the first `perc` roll. Change its first snare velocity
   and use **Update drum clip**. Check the second four-bar roll still plays.
2. At bar 1 select the first `lead` clip, change the first note's velocity
   and use **Update MIDI clip**. Check that the phrase still lasts 16 bars.
3. On `bass`, edit the Crosswalk wavetable position, matrix slot 1 depth
   and a step of the six-bar `lfo1.pattern`. Apply once. Undo and redo should
   restore the whole edit with the same notes and inserts. Using M1 selects
   a single division and removes the pattern, so use the pattern editor.
4. Move the bass fader, Save As, then reopen normally and listen to the
   printed audio. Reopen the saved copy as trusted and check each edit,
   both `fx` cutoff sweeps and the kick ducking. Retain the file hashes,
   the modified project with its backing media and a screenshot at bar 25.

The seed 7 arrangement is 64 bars. `inspect` can report `overview.bars = 82`:
the two longest Forge prints include a 30-second tail allowance after the
last note-off. Use the explicit 64-bar export in `check_j2.py` for comparison.

```powershell
git merge-base --is-ancestor ba57369b HEAD
if ($LASTEXITCODE) { throw 'G1 required' }
python -B examples/styles/dubstep/check_j2.py $cli (Join-Path $run 'j2')
if ($LASTEXITCODE) { throw 'Check j2/metrics.json' }
```

**Offline J3 and J7 controls `d16fb0d8` with G1.** Keep `bootstrap.json`,
`record.json` and `j7/steady/receipts.json`. Compare the seven-call Drop
and the [four-call routing controls](../evidence/T-287-routing-linux.md),
including release after each Ghost burst. `model_gate` must be null. Live
model trials need owner authorization.

```powershell
git merge-base --is-ancestor d16fb0d8 HEAD
if ($LASTEXITCODE) { throw 'A6 offline controls required' }
python -B -m unittest discover -s tools/agent-eval
if ($LASTEXITCODE) { throw 'Offline grading failed' }
python -B tools/agent-eval/check_j3.py $cli (Join-Path $run 'j3')
if ($LASTEXITCODE) { throw 'J3 bootstrap failed' }
python -B tools/agent-eval/check_j7.py $cli (Join-Path $run 'j7')
if ($LASTEXITCODE) { throw 'J7 controls failed' }
```

## Rune compatibility checkpoint for the Windows owner

Static comparison: [Rune `a7c2bc47`](https://github.com/mojomast/rizzdaw/commit/a7c2bc47f977505c674e70aefbac37e58607f305)
already includes the upstream Windows process probes, score-wire, routing
v2 strips and the new pedal artwork. The earlier Windows verification used
`068d7811` with a local process fix. Record the SHA, toolchain and results
for standalone NL1, the current Windows baseline and the joined build in
separate checkouts with separate Cargo targets. Windows owns the merge,
its lockfile and the native evidence. Preserve local edits and unpublished
commits. Use the [frontend migration guide](../next-level/frontend-consumption.md)
once the matching shared model and engine commits are available. Track the
owner's R5 decision separately for [U9](../next-level/u-ux.md#u9--rune-adapters-astra-conditional).

1. **Decoder conflict.** `git merge-tree` against `a7c2bc47` found just
   `crates/rizz-media/src/decode.rs` at both `a505d58a` and `3447e6de`.
   The former has the desktop preview API only. The latter includes
   `22f82272`, whose decoder blob `05787ef8ab571b03c7d290c39da94210f379b8a2`
   implements **both** preview APIs. Review any newer changes before resolving.
   Retain the shared exports and tests. Keep the desktop six-second one-shot
   and complete-loop checks, plus Rune's 1,411,200-frame / 2,048-packet cap.
   Run `cargo test --locked -p rizz-media` and Rune's `browser_preview` tests.
   Check cancellation at the final progress callback, corrupt packets and
   ordinary full imports. Never import a preview prefix.
2. **Peak cache.** [Rune's preview worker](https://github.com/mojomast/rizzdaw/blob/a7c2bc47f977505c674e70aefbac37e58607f305/experimental/rune/src/controller/browser_preview.rs#L414-L432)
   reads the path again for a hash after decoding. Replace A with B between
   those steps and verify B never receives A's peaks. Keep peaks transient
   unless hash and decode share one immutable complete input. A `false`
   truncation flag alone cannot establish that identity.
3. **Shared model.** Resolve `rizz-vm` with `engine` in the separate Rune
   workspace, retaining its patches. Replace the copied mixer and route
   projection with `rizz_vm::mixer` and `mixer::routing`. Test pre-fader and
   extra sends, dry Return with wet insert, duck timing and keyed devices
   through Undo and Save As/reopen. Keep v1 and opaque scores readable.
   Test Forge edits on a trusted copy and ordinary Open on its backing WAV.
4. **Pedals.** The menu enumerates `available_builtins()`. Add the same
   availability guard to `controller/fx.rs::insert_builtin` before editing.
   In the standard 21-device build, retain the three reserved slots read-only.
   With T-297, enable `rizz-dsp/nl2-effects` and check all 24 devices. Adapt
   `nl1_reserved_effects_stay_project_placeholders_until_dsp_registration`
   for each configuration. Verify parameter keys, live edits and compressed
   recall. Test an external Squash key in both configurations.
5. **Recording and metering.** Rune declares `journey-capture` for the
   [six desktop capture imports](https://github.com/mojomast/rizzdaw/blob/a7c2bc47f977505c674e70aefbac37e58607f305/experimental/rune/src/controller/record/native.rs#L14-L25).
   Use native input in Studio. Verify cancellation, device loss, heard macro
   monitoring and a single Undo after a pass. Invalidate stale macro passes
   on plugin checkpoint changes. Drive rings from acknowledged installations;
   test pending and replaced graphs and hide old readings after seeks.

Run `cargo fmt`, strict Clippy, tests and a release `studio` build against
`--manifest-path experimental/rune/Cargo.toml` (`--check` for formatting,
`--locked` for builds and tests). Pass the actual release executable to
`python -B experimental/rune/tools/acceptance.py --studio PATH`. Exercise
both compact and full pedal layouts, drag/reorder/undo, menu navigation,
edge trimming and the cross-display cases in J8. Log the selected GPU and
physical device period alongside each capture.

## Reproduce the gate

Record the exact preview SHA, MSVC toolchain, OS build, active endpoints,
driver versions, buffer periods, sample rates and display scales. Use the
same SHA for the app, scanner, CLI, test plugin and fixture generator.

```powershell
git rev-parse HEAD
rustc -vV
$env:CARGO_TARGET_DIR = Join-Path (Get-Location).Path 'target'
cargo check --locked --workspace --all-targets
if ($LASTEXITCODE -ne 0) { throw 'Native production/test compilation failed' }
cargo test --locked -p rizz-audio-io --lib windows_process:: -- --nocapture
if ($LASTEXITCODE -ne 0) { throw 'Win32 diagnostics failed' }
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
cargo test --locked -p rizz-persist --features fault-injection
cargo test --locked --manifest-path benches/perf/Cargo.toml
cargo build --locked -p rizzdaw-cli -p rizz-test-plugin
if ($LASTEXITCODE -ne 0) { throw 'Build the debug scanner and test plugin before journeys' }
cargo test --locked --manifest-path tests/journeys/Cargo.toml --features gui -- --nocapture
if ($LASTEXITCODE -ne 0) { throw 'Inspect the journey fixture, registry and scan cache' }
cargo build --release --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
python -B examples/styles/check.py target/release/rizzdaw-cli.exe
python tools/check-cpal.py
```

Stop on any failed command and retain its logs. Follow the [journeys README](../../tests/journeys/README.md):
the runner loads **debug** artifacts, including `rizzdaw-cli.exe` and
`rizz_test_plugin.dll`. Use a dedicated checkout and a single absolute target
directory for the entire run. On builds containing `a5f84cdf`, confirm the
process probe actually ran one test. If an ICE recurs, retain the full
compiler output, `rustc-ice-*.txt`, flags, toolchain, failing crate and exact
command. Repeat only that command in a fresh target with `CARGO_INCREMENTAL=0`
and `-j 1` to investigate the ICE independently of the extern fix.

The standalone regression
suite does not substitute for [NL1 journeys](../next-level/acceptance.md)
J1, J2, J3, J7 (built-ins) and J8. Listen to J1/J2 on real speakers. Measure
Forge CPU at the actual device period; record callback time, overruns and
dropouts. Exercise available MIDI hardware and hosted plugins alongside the
new effects. Include the 60-minute soak report and the two perf fixtures
separately. Identify every intentional reference change before updating a
snapshot.

## Reproduce a silent JSON launch · builds containing `f753334c`

First capture the failing invocation, including executable and input SHA-256,
working directory, exact quoting, flags, stderr, exit code and relevant Windows
Application events. Use a copy with its original media. A marker followed by
CRLF is a known regression fixture; the original Windows cause is still open.

After building the release binaries above, run this from the checkout root.
Close the valid editor without saving after checking the title and tracks.

```powershell
$exe = (Resolve-Path 'target/release/rizzdaw.exe').Path
$root = (Get-Location).Path
$case = Join-Path $env:TEMP ('rizz-launch-' + [guid]::NewGuid().ToString('N'))
Copy-Item -LiteralPath 'examples/afterglow' -Destination $case -Recurse -ErrorAction Stop
$src = Join-Path $case 'Afterglow-Mix.rizz.json'
$marked = Join-Path $case 'Afterglow Mix.rizz.json'
$broken = Join-Path $case 'Broken Mix.rizz.json'
$utf8 = [Text.UTF8Encoding]::new($true)
[IO.File]::WriteAllText($marked, "`r`n" + [IO.File]::ReadAllText($src), $utf8)
[IO.File]::WriteAllText($broken, "`r`n{broken", $utf8)
Get-FileHash -LiteralPath $exe, $marked, $broken -Algorithm SHA256
foreach ($file in @($marked, $broken)) {
    $before = (Get-FileHash -LiteralPath $file).Hash
    $argv = '--null-audio --recovery=defer "' + $file + '"'
    $log = $file + '.stderr.txt'
    Write-Host $root $exe $argv
    $p = Start-Process -FilePath $exe -ArgumentList $argv -WorkingDirectory $root -PassThru -Wait -RedirectStandardError $log
    Write-Host 'Exit:' $p.ExitCode 'stderr:' $log
    if ($before -ne (Get-FileHash -LiteralPath $file).Hash) { throw 'Startup changed input' }
    if ($file -eq $marked -and $p.ExitCode -ne 0) { throw 'Valid marked JSON failed' }
    if ($file -eq $broken -and ($p.ExitCode -eq 0 -or !(Select-String -LiteralPath $log -SimpleMatch 'Broken Mix.rizz.json' -Quiet))) {
        throw 'Expected a nonzero exit and the broken project path on stderr'
    }
}
```

Neither automated launch should show an error dialog. On a clean test profile
open the broken file interactively without automation flags and confirm the
native error message is visible. Repeat the valid case with physical audio.

## Regression checks for the first expanded preview

Run these on the published preview SHA that includes `3c0ff06`. Keep the
command output with the SHA. If a check fails, record the first failing
fixture, audio device and buffer period before changing settings.

```powershell
cargo test --locked -p rizz-ui --lib palette::
cargo test --locked -p rizzdaw --lib app::previews::
cargo test --locked -p rizzdaw-cli --test new_song --test agent --test route_v2 --test listen
cargo test --locked -p rizz-engine --test synth --test bass_effects --test wobble_inserts --test clocked_effects --test rt_safety
```

- Open the palette with Ctrl+K. `rewind` must select Return to Start;
  `detach` must find the mixer. With Night Market playing, use Ctrl+Shift+M
  to detach, resize, and return it. Compare with the [Linux gallery](../evidence/nl1-visuals/).
- Create a 64-bar song in an unused folder. Place a short note ending on
  tick 245760, check the last bar in the arrangement and piano roll, save,
  reopen and listen across the boundary. Verify a 65-bar request leaves no
  output folder. Live capture has its own 16-bar limit.
- Verify Shaper's 120-sample delay through wet and bypass modes. Compare
  Crush jitter after reopening the same track. Check the Squash mid-solo
  curves at 600 Hz (−40 → −32 and −6 → −19.5 dBFS, tolerance 0.5 dB).
  The Auto Filter pink-noise fixture uses 1/8 at 140 BPM (4.667 Hz, ±3%);
  keep its result separate from J1's Forge 1/8T measurement.

## G8, G6, verified sources and routing · published preview `1d97a8c`

Run on a preview that contains this candidate. Capture the exact checkout
SHA and retained command output. Use a disposable, writable project folder.

```powershell
python -B examples/styles/test_sound.py -v
python -B scripts/check-mcp.py --cli target/release/rizzdaw-cli.exe
cargo test --locked -p rizzdaw-cli --test style --test forge_host --test j7_routing
cargo test --locked -p rizz-persist --test native_slot
cargo test --locked -p rizz-engine --test key_meter --test j7_routing --test modulation_inserts --test rate_pattern_listen --test forge_print
cargo test --locked -p rizzdaw --lib -- session::mix mixer --test-threads=1
```

- Generate one-shots into a new directory; rerunning with that same path
  must refuse the existing pack and leave every WAV intact. Report a skipped
  directory-link check if Windows policy disallows creating symlinks.
- Verify the bundled `minimal` song, named-section insertion, reopen and
  MCP discovery. Keep the Dubstep J2 result separate.
- The trusted worker test relocates a project with a verified print. The
  old-reader path sees one audio wrapper; corruption must prevent a live
  save and preserve the existing project bytes. Production readers remain
  on compatibility playback until their full input checks are integrated.
- In each mixer viewport, add a pre-fader send, enable **Use muted trigger**
  on a duck and set the Compressor **Key**. Undo each change once. Repeat
  with a long drag and check the release makes one history entry. Compare
  three and eight connected sends collapsed to two controls. Switch key
  sources during playback and confirm no stale peak, and no key in the mix.
  The scripted J7 fixture exercises four commands; record model trials and
  native listening results separately.

## Windows shell references: targeted integrator decision

Approve the intended detached mixer controls and Shortcuts layout **only**
after checking the actual Windows renders against the following scope. Keep
the two original failing runs. Capture the SHA, baseline, `.new.png` and
`.diff.png` files before updating; the palette assertion can stop the test
before it draws Shortcuts. Use a dedicated clean Windows checkout.

The visual review used the stored Windows references and Linux renders
before/after `ae3ff141` and `34fd1579`, as retained in `a505d58a`.
The seven affected T-15 Linux references show:

- Demo and empty, both sizes: **Pop out** before Full mixer and **Open mixer
  detached on launch** after Clear peaks. Existing size controls shift right.
  The strip fits at 1280 and 2560. Palette and unsaved dialog show the same
  strip dimmed and partly occluded. On Linux, RGB deltas above 8 in these
  six images are contained in x `[158,818)`, y `[414,442)` or `[1134,1162)`.
  Those coordinates describe this comparison, not new test tolerances.
- Shortcuts also adds **Mixer in separate window** (Ctrl+Shift+M) and grows
  the dialog so **Zoom to Fit** and **Developer Overlay** fit inside. Check
  the complete dialog even if the original failure only showed the palette.

In PowerShell, after reviewing the native differences, update only the six
named tests (seven images). Save the candidate PNGs for native review. A
different toolbar, changed strips, new return controls or any other delta
requires separate evidence. Do not stage unexpected changes.

```powershell
$cases = @('snapshot_demo_main_window_1280x720', 'snapshot_demo_main_window_2560x1440',
           'snapshot_empty_main_window_1280x720', 'snapshot_empty_main_window_2560x1440',
           'snapshot_palette_and_shortcuts', 'snapshot_unsaved_dialog')
try {
    $env:UPDATE_SNAPSHOTS = '1'
    cargo test --locked -p rizz-ui --test shell -- --exact @cases --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'Targeted shell update failed' }
} finally { Remove-Item Env:UPDATE_SNAPSHOTS -ErrorAction SilentlyContinue }
git diff --stat -- crates/rizz-ui/tests
cargo test --locked -p rizz-ui --test shell -- --test-threads=1
if ($LASTEXITCODE -ne 0) { throw 'Shell comparison failed' }
```

Confirm six tests ran during capture and rerun the ordinary Windows gate.
The T-21 devices dock, galleries, spikes and Linux references are outside
this authorization. Native images and a clean comparison remain required.

### Separate owner approval: T-21 Devices, Windows only

[Decision and native checks](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7769724634).
Capture `snapshot_devices_dock_1280x720` on `7607e14c` with updates disabled.
The owner approved replacing **only**
`crates/rizz-ui/tests/snapshots/t21_devices_dock_1280x720.png` if it matches
the [reviewed capture](https://github.com/mojomast/rizzdaw/blob/1155d67c/docs/evidence/nl1-windows/t21-devices-dock/t21_devices_dock_1280x720.new.png)
(`ddc236b623a7b140c1b57f74e0f907110b4f42f78c31f1fd8c4176e73c52b012`).
If only encoding differs, verify exact 1280×720 RGBA equality and retain both
hashes. The [reviewed RGBA8 digest](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7771717037)
is `97fc9683f930e1d9e08527b6bfb18ed9896691def9818b104aa85fdd4b702366`
(row-major from the top, no padding). Hold any pixel discrepancy. Commit
the matching Windows image alone. Rerun the exact test, then
`cargo test --locked -p rizz-ui --test t21_views -- --exact compressor_key_controls_fit_one_row_and_keep_accessible_titles --test-threads=1`,
all of `shell` and `scripts/check.ps1` with updates disabled. Report the native
SHA and results.

## Follow-up checks for the next preview

These commands require the later J1 test, B7 recipes and W2 mixer.
First check that the preview under test includes `a3f241a`. Record the
SHA and test output, including the names of ignored tests.

```powershell
git merge-base --is-ancestor a3f241a HEAD
if ($LASTEXITCODE -ne 0) { throw 'Use a preview containing the updated mixer' }
cargo test --release --locked -p rizzdaw-cli --test forge_j1 -- --include-ignored --nocapture --test-threads=1
cargo test --locked -p rizzdaw-cli --test routing_recipe -- --nocapture
cargo test --locked -p rizzdaw --lib -- audio::bass prepared_playback mixer --test-threads=1
cargo test --locked -p rizzdaw --test mixer_window -- --test-threads=1
$env:RIZZ_W2_CAPTURE = Join-Path $env:TEMP ("rizz-mixer-" + [guid]::NewGuid())
cargo test --locked -p rizz-ui --lib -- views::mixer --test-threads=1
Write-Output $env:RIZZ_W2_CAPTURE
Remove-Item Env:RIZZ_W2_CAPTURE
```

- J1's explicit patch should measure 7.00 and 7.50 Hz (±2% at 140 and
  150 BPM), at least 12 dB peak-to-trough in 200–2000 Hz. Compare all
  partitions and the range against the full render. Report the audible
  factory-preset and macro journey separately.
- Select a dedicated arranged kick. Review the numbered **Ghost kick pump**
  list with Bass, Sub, Pad and an unrelated track. Verify the mute warning,
  cancel without an edit, apply, then undo once. **Kick / bass duck** must
  leave the kick audible and exclude Pad. Both CLI dips must reach 3 dB.
- In **L**, inspect all eight send rows and the duck and insert controls.
  Test **Less**, **+6**, inline naming, undo, folding, clip hold and both
  overviews. Keep Master visible. Compare the [Linux fixture](../evidence/nl1-visuals/mixer-large-a3f241a.png).
  Save the 1920×1080 fixture beside the
  native mixed-DPI captures in J8.
- Compare two Auto Filters with different cutoffs before and after follower
  scheduling, undo, seek and stop. Check each card shows its own reading.
  On a modulated resident built-in project seek while playing, then stop or
  edit before the seek completes. Check for stale playback and stale meters.

## Verified prints and stream changes · after `19963bd`

Use the preview containing the worker and bridge changes. Run with an
unused temporary folder and no global export overrides. The first test
sets `RIZZ_FORGE_EXPORT=1` only in its child process and compares that
output with the default compatibility export.

```powershell
git merge-base --is-ancestor 19963bd HEAD
if ($LASTEXITCODE -ne 0) { throw 'Use a preview containing Forge export and driver changes' }
cargo test --locked -p rizzdaw-cli --test forge_export --test forge_host -- --test-threads=1
cargo test --locked -p rizzdaw --lib -- freeze::forge prepared_playback --test-threads=1
cargo test --release --locked -p rizz-engine --test modulation_inserts profile_live_modulation_against_identical_unrouted_inserts -- --ignored --nocapture --test-threads=1
cargo test --locked -p rizz-ui --lib -- views::devices::equalizer views::devices::param_knob --test-threads=1
$previousCli = $env:RIZZ_TEST_CLI
try {
    $env:RIZZ_TEST_CLI = (Resolve-Path -ErrorAction Stop 'target/release/rizzdaw-cli.exe').Path
    cargo test --locked -p rizzdaw --bin rizzdaw -- welcome::tests --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'First-run companion tests failed' }
} finally {
    $env:RIZZ_TEST_CLI = $previousCli
}
cargo test --locked -p rizz-ui --lib browser_narrow_results_keep_second_button_clickable_and_ignore_stale_enter -- --test-threads=1
cargo test --locked -p rizzdaw --lib -- app::library --test-threads=1
```

- The verified export renders native synthesis at 44.1 kHz from a project
  printed at 48 kHz. It must match the independent live render sample for
  sample. A copy saved by an older reader after a tempo edit must use the
  backing alone. Check that the original file is byte-identical afterward.
- During a pending resident seek, switch to another endpoint at the same
  sample rate and buffer size. Try automatic recovery and explicit reopen.
  Check the first callback for an obsolete seek, then seek again with a
  loop override and verify that the range and meters stay on the new graph.
- Keep both Filter and 512-route profile results at 64, 256 and 480 frames.
  Report unrouted and active times, mean share of block period and peak
  audio difference. Measure physical-device peaks and dropouts separately.
- With EQ frequency, gain or Q modulated, compare each ring with the base
  and possible range. Release Shift while holding a graph handle still;
  it should stay put. Check Ctrl-click `1.2k`, `-6dB`, double-click reset,
  wheel, undo and focused Enter at 100%, 125% and 150% scale.
- In a fresh profile with the companion CLI installed, preview Glass
  Orchard, cancel preparation, reopen and create a song. Replay the tour
  from Help. Import a MIDI file, choose a different project in the browser,
  then cancel the unsaved-work prompt. Verify the imported edit remains
  available and undoable. Repeat using the keyboard. Confirm that at
  200 points wide the second result's Open button is still clickable when
  the scrollbar expands. Change the filter with a row focused and press
  Enter; the newly substituted row must not activate from stale input.
- On builds including `6409db5`, check the companion test actually ran with
  `RIZZ_TEST_CLI` set. Keep the Signal Hill full mix and the 480,000-frame
  preview results. For `69c0714` the release J1 test also measures each beat
  on the C1 square after reopening. Require `1/4, 1/8, 1/8T, 1/16` at 140
  and 150 BPM within ±3%. Record the wide saw hold separately: its one-beat
  detection is unreliable. Compare the square's individual beat labels and
  measured rates with [Linux evidence](../evidence/next-level-nl1-linux.md).

## Shared rack controls and resident seek · `5b3f25d` or later

```powershell
git merge-base --is-ancestor 5b3f25d HEAD
if ($LASTEXITCODE -ne 0) { throw 'Use the preview with the rack controls and verified seek' }
cargo test --locked -p rizzdaw --lib -- session::rack app::library prepared_playback audio::forge project::forge --test-threads=1
```

- Load a factory rack from the browser. Drag a second rack to the occupied
  lane and confirm the old assignment survives. On a fresh lane, assign
  with Enter and undo once. Open a different project and check favourites,
  recents, the filter and that a drag cannot target the previous session.
- Use Ctrl-click on the first macro and type `37.5%`. Check that Home resets
  it to zero and Shift-drag changes it at one tenth speed. A draft moves the
  pointer; the applied modulation range stays put until **Apply rack**. For
  a base of 75%, bipolar depth 0.375 and unipolar depth −0.125, the expected
  range is 25–100%. Multiple mapped stages must not enlarge that range.
- Keep the test output showing native seek versus continuous playback,
  rejection of changed media and invalidation on project-path changes.
  Capture any device reset or discontinuity with its audio settings.

## Trusted local projects and generated automation · later candidates

Use a preview with both integrations and the J1 capture helper. The release
probe can retain the projects it actually verifies. Choose a new absolute
folder for each run. Keep the project and its generated media together.

```powershell
foreach ($required in @('406e2ba', '46ece8d', '9d52486')) {
    git merge-base --is-ancestor $required HEAD
    if ($LASTEXITCODE -ne 0) { throw "This preview predates $required" }
}
cargo test --locked -p rizzdaw --lib -- app::trusted app::mix_tests::project_menu project::forge --test-threads=1
if ($LASTEXITCODE -ne 0) { throw 'Trusted open checks failed' }
cargo test --locked -p rizzdaw-cli --test modulation --test agent --test route_v2 --test forge_host --test forge_export -- --test-threads=1
if ($LASTEXITCODE -ne 0) { throw 'CLI and verified export checks failed' }
$previousCapture = $env:RIZZ_J1_CAPTURE
try {
    $capture = Join-Path $env:TEMP ("rizz-j1-" + [guid]::NewGuid())
    $env:RIZZ_J1_CAPTURE = $capture
    cargo test --release --locked -p rizzdaw-cli --test forge_j1 -- --include-ignored --nocapture --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'J1 capture failed' }
    foreach ($tempo in 140,150) {
        foreach ($project in 'C1-1.rizz','C1-16.rizz','C1-square.rizz','Rate-pattern.rizz') {
            $file = Get-Item -ErrorAction Stop (Join-Path $capture "J1-$tempo/$project")
            if ($file.PSIsContainer -or $file.Length -eq 0) { throw "Invalid project $file" }
            Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256
        }
    }
} finally {
    $env:RIZZ_J1_CAPTURE = $previousCapture
}
```

- In an isolated profile open the captured `J1-140/Rate-pattern.rizz` via **Project
  → Open trusted Forge project…**. Cancel an in-progress verification, and
  repeat with an unsaved edit. The existing document and undo history must
  survive both attempts. Then open successfully. Ordinary Open and Recents
  must still use the backing WAV. A damaged copy must fail trusted open.
- Compare `actions` with the accepted modulation recipe forms. On a copy
  with a Filter insert on Bass, try the triangle example in
  `docs/agent-modulation.md`. The planned 200/800/200 Hz points are at
  ticks 0/480/960. Reopen the applied sibling and check the existing
  volume, pan and cutoff lanes. Keep the input hash before and after a
  rejected cycle and an over-limit generator; neither may create an output.
- Keep the CLI regression showing 63 lanes on later tracks. The first new
  device lane fits. The second must fail in both `plan` and `apply`. At 64,
  try replacement, then clear one before adding the other. Reopen and count
  all lanes, including those on the later tracks.

## Rack recording and style preview · after `7cf8af5`

```powershell
git merge-base --is-ancestor 7cf8af5 HEAD
if ($LASTEXITCODE -ne 0) { throw 'Use a preview with the rack recording and style preview changes' }
cargo test --locked -p rizz-engine --test macro_lanes --test modulation_inserts --test rt_safety --test routing_time --test transport --no-fail-fast
if ($LASTEXITCODE -ne 0) { throw 'Rack playback checks failed' }
cargo test --locked -p rizzdaw --lib -- session::rack app::library --test-threads=1
if ($LASTEXITCODE -ne 0) { throw 'Rack or browser checks failed' }
```

- Start with two parallel rack chains. Map a continuous control on each to
  M1, reversing one mapping. In **Macro lanes**, create the M1 lane. In
  Read, listen for opposite movement. In Touch, move **Write value** and
  release. In Latch, verify that releasing keeps the last value until stop.
  Write should begin recording even before moving the slider. Keep the
  panel visible; check each committed pass takes one undo step. Discard a
  pass and check that neither the lane nor the undo count changed.
- Save and reopen with just one lane. Delete it, undo, redo, save and reopen
  again. The rack must still be present and the lane absent. Keep the engine
  test output for the 48 kHz, 64-frame compensated case: the 250 ms monitor
  expires at frame 12,064, including the compensation.
- With unsaved changes, focus **Glass Orchard** in the browser. Space should
  audition the ten-second preview without starting the song transport or
  replacing the project. Check the dirty indicator and undo history. With a
  clean session, try Enter and click separately to start a new song. Include
  one run at 1024 pixels wide and repeat with the mixer detached.

## Forge editing and live cost · V9 and V13 candidates

Run the first block once the preview includes `6bfc35a`. Use `$capture`
from the trusted-project checks above and the release CLI built from the
same revision. This exercises a saved instrument, an inverted macro range,
and an automation edit without replacing the original project.

```powershell
git merge-base --is-ancestor 6bfc35a HEAD
if ($LASTEXITCODE -ne 0) { throw 'V9 recipe integration required' }
cargo test --locked -p rizzdaw-cli --test forge --test agent --test modulation -- --test-threads=1
if ($LASTEXITCODE -ne 0) { throw 'Forge recipe tests failed' }
$cli = (Get-Item -ErrorAction Stop target/release/rizzdaw-cli.exe).FullName
$folder = Join-Path $capture 'J1-140'
$source = Join-Path $folder 'C1-1.rizz'
$edited = Join-Path $folder ('Mapped-' + [guid]::NewGuid() + '.rizz')
$original = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
$before = & $cli inspect $source | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or !$before.ok -or !$before.revision) { throw 'Inspect failed' }
$recipe = @{
    version = 1; revision = $before.revision
    actions = @(
        @{op='forge_rack';track='Bass';mappings=@(
            @{macro=1;target='forge.filter1.cutoff';start=8000;end=200}
        )},
        @{op='automate';track='Bass';target='rack:macro.1';points=@(
            @{tick=0;value=0},@{tick=3840;value=1}
        )}
    )
} | ConvertTo-Json -Depth 8 -Compress
$names = @(Get-ChildItem -LiteralPath $folder -Force | Sort-Object Name | ForEach-Object Name)
$plan = $recipe | & $cli plan $source - | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or !$plan.ok -or !$plan.changed) { throw 'Plan failed' }
$now = @(Get-ChildItem -LiteralPath $folder -Force | Sort-Object Name | ForEach-Object Name)
if (Compare-Object $names $now) { throw 'Plan changed directory contents' }
$result = $recipe | & $cli apply $source - $edited | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or !$result.ok) { throw 'Apply failed' }
$after = & $cli inspect $edited | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or !$after.ok) { throw 'Reopen failed' }
$bass = $after.tracks[0]
if ($bass.forge_rack.bypass -ne $false -or $bass.forge_rack.mappings[0].start -ne 8000 -or
    $bass.forge_rack.mappings[0].end -ne 200 -or
    $bass.forge_rack.mappings[0].target -ne 'forge.filter1.cutoff') { throw 'Inverted mapping lost' }
if (!$bass.forge.id -or $bass.forge.id -ne $before.tracks[0].forge.id -or
    $bass.clips.Count -ne 1 -or $bass.clips[0].id -ne $before.tracks[0].clips[0].id -or
    $bass.forge_rack.automation.lanes[0].points[1].tick -ne 3840) { throw 'Mapped score changed identity or lost its lane' }
if ((Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash -ne $original) { throw 'Source changed' }
Get-FileHash -LiteralPath $edited -Algorithm SHA256
```

Open `$edited` normally, then via **Open trusted Forge project…**. Check
for one audible Bass and a downward sweep over bar one. Retain the generated
`Forge-…` directory and both project files. Move the complete capture tree
and repeat with the old absolute path unavailable.

Run the second block on a preview containing the V13 fixture. Keep the
machine plugged in, close other workloads and record CPU, power plan,
sample rate, compiler and commit. One release invocation measures all five
workloads three times. Retain all 15 rows, including maxima.

```powershell
git merge-base --is-ancestor 7bf7a39abef988e65567d14f7cb309b649037cb8 HEAD
if ($LASTEXITCODE -ne 0) { throw 'V13 live fixture with tail metrics required' }
cargo test --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf nearest_rank -- --test-threads=1
if ($LASTEXITCODE -ne 0) { throw 'Callback rank tests failed' }
$log = Join-Path $env:TEMP ('rizz-forge-' + [guid]::NewGuid() + '.txt')
cargo run --locked --release --manifest-path benches/perf/Cargo.toml -- forge | Tee-Object -FilePath $log
if ($LASTEXITCODE -ne 0) { throw 'Forge measurement failed' }
$rows = @(Get-Content -LiteralPath $log | Where-Object { $_ -match '^forge \S+ tracks=\d+ .*offline=.*mean=.*max=.*core=' })
$cases = @($rows | Group-Object { ($_ -split ' ')[1] })
if ($cases.Count -ne 5 -or @($cases | Where-Object Count -ne 3).Count -gt 0) {
    throw 'Expected three passes for each of five workloads'
}
Get-FileHash -LiteralPath $log -Algorithm SHA256
if (@($rows | Where-Object { $_ -notmatch 'p95=.*p99=.*p99\.9=.*ge10ms=\d+ samples=600 ' }).Count) {
    throw 'Missing per-window statistics'
}
$tail = "$log.tail.txt"
cargo test --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf forge_callback_tail -- --ignored --nocapture --test-threads=1 | Tee-Object -FilePath $tail
if ($LASTEXITCODE -ne 0) { throw 'Callback tail diagnostic failed' }
foreach ($fixture in 'J1','heavy','dry') {
    if (@(Select-String -LiteralPath $tail -Pattern "^forge-tail case=$fixture .*samples=12000 ").Count -ne 1) {
        throw "Missing pooled result: $fixture"
    }
}
Get-FileHash -LiteralPath $tail -Algorithm SHA256
```

The J1 workload holds four notes at 48 kHz / 480 frames. Compare offline
throughput with **≥40×** and mean callback time with **≤0.5 ms** (5% of
the 10 ms period). The command can exit successfully even when these
targets fail. Report the eight-track workload separately, including any
10 ms deadline misses. Also record real WASAPI callback and dropout evidence.

Report p95, p99, p99.9, maximum, number at or above 10 ms and worst pass,
block and frame. At 600 samples nearest-rank p99.9 equals the maximum.
The separate diagnostic pools 20 fresh windows per fixture (12,000 callback
times each). Compare Heavy against dry and inspect repeated worst-frame
locations. An offline speed or low mean alone cannot establish deadline safety.

## Q2 / Q3 · WASAPI stream ownership

Use a non-sensitive test input. These ignored tests open real hardware and
the Recorder writes temporary WAVs. Run the binaries separately, one test
thread per process, so stream work cannot contaminate other handle counts.

```powershell
cargo test --locked -p rizz-audio-io --test wasapi_cycles -- --ignored --nocapture --test-threads=1
cargo test --locked -p rizz-audio-io --test wasapi_cpal_raw -- --ignored --nocapture --test-threads=1
cargo test --locked -p rizzdaw --lib capture::tests::wasapi_recorder_cycles -- --exact --ignored --nocapture --test-threads=1
```

Check that each filter actually runs the expected tests. Retain raw handle
counts at cycles 50 and 150 (absolute difference ≤2), callback evidence,
worker-side Initialize rejection and subsequent successful open, immediate
stop after input acknowledgment and verified WAV delivery. Include normal
close and rapid drop cases.

On previews containing `b204ff3`, the recorder reports separate **after
play** and **after input** runs. Retain the two 50/150 slopes, plus the
number of stops before the first packet. A zero-frame cancellation is valid
only for the immediate stop after successful play. The second run requires
nonempty input and checks each finalized WAV against the captured frame count.

Record endpoint availability and permissions before each probe. An unavailable
device blocks that hardware check. After a successful open, distinguish no
callback (timeout) from a callback delivering silent PCM (frames present,
signal unverified). Use a known non-sensitive signal for the audible test.
Report stream faults, invalid WAVs, failed joins and slopes above ±2 as
failures. Retain the raw counts even on failure. Record alternate settling
times or longer runs as diagnostics; any proposed threshold change requires
separate approval.

For input and output independently, test MMCSS success, fallback success
and forced denial of both. Only the last should report one `RealtimeDenied`
per worker with both errors. Check sustained streaming, normal stop, restart
and stable handles in each case. Record any condition the host could not
exercise. The IAudioClient3 decision remains separate.

### Follow-up to the first Windows report

At `a2d29feb` the quiet, sequenced immediate-stop slope was −3 and the
isolated slope was 0. In the T-211 follow-up `ddb24a7c`, use the same raw
command above. Confirm four distinct child processes completed. Keep the
four sets of cycle 50/150 counts, including any declining slope. The new
test retains the 1–32 channel search and adds 33 and 64 channels plus
1,000 and 768,000 Hz at the default channel count. Only a real WASAPI
worker `Initialize` unsupported-format error qualifies. Save the selected
format, rejection diagnostic and same-device recovery result. If none
qualify, return the candidate log and keep the case open.

The T-212 priority follow-up `9e555638` uses a disposable Git export and a
private Cargo target. It checks the vendor register and pins the worker
source before wrapping the two priority calls in the exported copy. Use a
safe default WASAPI input, a short writable path, Python 3.11+ and an
unused evidence directory. The command requires a committed checkout.

```powershell
py -3 -B tools/wasapi_priority.py C:\Temp\q3-worker --live
if ($LASTEXITCODE -ne 0) { throw 'Q3 priority probe failed; retain all logs' }
```

Return `pin`, both build logs and the six direction/mode logs. Every worker
must deliver at least eight nonempty callbacks and join. Each case uses five
warmups plus 150 measured cycles with a fresh process per case. Verify:

| Mode | MMCSS attempts | Fallback attempts | `RealtimeDenied` per worker |
|---|---:|---:|---:|
| Normal | 155 real | 0 | 0 |
| Fallback | 155 injected failures | 155 real, priority 15 | 0 |
| Denied | 155 injected failures | 155 injected failures | 1 with both causes |

The priority histogram covers the 150 measured cycles. Input samples are
counted by packet and discarded; the output is silence. This exercises the
worker and its error callback. Keep the app-level lifecycle and recorder
checks above as separate evidence.

## Q7 · Punch and overdub

```powershell
cargo test --locked --manifest-path tests/journeys/Cargo.toml --features gui q7_ -- --nocapture --test-threads=1
```

Check both the capture and overdub cases ran. Then drive Record through the
real panel. At 120 BPM, 48 kHz, punch from bar 3 to bar 7 with count-in off,
one bar and two bars. Confirm each take starts at frame 192,000, contains
384,000 frames and excludes the count-in marker. Inspect the clean and
injected-loss sidecars in the fake-input cases. Reopen the saved project
and check that **Overdub here** at bar 5 starts at frame 384,000.

## Q5 · Runtime evidence

Use a fresh report path for each physical-device run. Capture the device and
period the driver actually chose, private memory and handles at 10-second
intervals, callback load and xruns. Keep the reported MB/hour slope with
the raw JSON, even if the measured period fails the 256-frame gate.

```powershell
target/release/rizzdaw.exe --soak "examples/afterglow/Afterglow-Mix.rizz.json" --minutes 60 --rate 48000 --buffer 256 --device default --report-to docs/evidence/soak/nl1-windows.json
python -B tools/check-soak.py docs/evidence/soak/nl1-windows.json
```

## J8 · window placement and input

Run at 1280×720, compact width 1024 and 125%/150% scaling. With one project,
move the mixer from a 100% primary display to a 150% second monitor, including
a negative origin. Verify sharp text, smooth meters, maximize, restore, close,
re-dock, relaunch and recovery after unplugging the monitor. Check launch
preference off and on. Exercise Alt+Tab, Space and the mixer shortcut from
both windows. Text fields, menus, recovery and unsaved-work dialogs must own
input. Interrupt a fader gesture by re-docking; undo that drag and a separate
edit independently. Check dirty-root cancellation and confirmed exit.

Compare docked/detached UI CPU at identical positions in the 32-track
fixture, rotating order across runs. Record the per-frame results, playback
load and relative increase against W0's 35% ceiling. A Linux viewport spike
does not establish Windows focus or DPI behavior.

## Routing

```powershell
cargo test --locked -p rizz-engine --test routing --test routing_time --test routing_compat --test routing_keys --test routing_sends
cargo test --locked -p rizzdaw --lib session::mix::
```

Retain the v1 bit comparisons and add J7's muted key, timing, solo, Return
and built-in sidechain cases. On Compressor and Gate, verify external key
selection, high-pass off by default and 20–500 Hz adjustment. Check all
three Compressor key controls fit the third row without overlapping labels
at 1280×720, then repeat at 125% and 150%. Inspect the Windows Devices dock
snapshot before accepting an intentional change. Rebind to silence after a
sustained key, bypass and re-enable during a delayed pulse, then move or
delete a keyed insert and undo/redo. Confirm no key leaks to the main mix
and the binding returns with the insert after undo.

In NL2, repeat with a real sidechain-capable
CLAP and a real VST3, verifying bus activation, keyed detection, main output,
latency and reopen. Record plugin versions and results; do not commit binaries.
