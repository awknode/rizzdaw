# Foundation · next native Windows pass

## Verify ancestry first

Use the local MSVC reference machine and a clean worktree. Fetch `origin`.
Inspire landed on `main` at `bd82e67ed7f9c95be422caf4b76b87889e945e6f`.
Check `git merge-base --is-ancestor bd82e67 origin/main` and verify that
the same commit is an ancestor of `origin/preview/foundation`. Start from
the current verified main and integrate **one** `origin/preview/foundation`
candidate. If you already merged `cc137bb`, compare your working tree to
the new candidate before proceeding. `1758a78` is tree-identical to merging
`cc137bb` into `bd82e67`. Preserve subsequent Windows changes and native
references. Never merge the specialist branches again.
Do not include `task/T-164-typed`: owner acceptance of CR-draft-T-164 is pending.

Source checkpoint: `origin/preview/foundation` at
`1758a78217a72fbd3da8efc7a0422d908ce9f823`. Verify any later corrections
with `git log --oneline 1758a78..origin/preview/foundation` before merging.
Integration map (in order):

1. `16e4eb8` T-158 review and register, then `bb9b1a8` T-159. Vendor source
   commits: `7853bcf` (RT discontinuity handling) and `bb9b1a8` (command event
   ownership). `98363cd` adds the register only.
2. `7299f93` T-160 capture callback/worker changes and recording UI. New gap
   metadata accompanies recordings. See [recording evidence](../evidence/T-160-linux.md).
3. `02ebfea` T-161. `0ca37b1` adds opt-in timing to both bridge paths;
   `5047186` drives the live engine from a control thread. Matrix runs in
   `tools/` pending [CR-draft-T-161](../changes/CR-draft-T-161.md).
4. `7b4a06d` T-162. `fb1d2bd` orders transport commands across plan swaps;
   `1297b46` changes path handling. Rapidly alternate loop edits and plan
   changes, edit a CLAP parameter then remove the slot, undo, save and reopen.
   Verify loop state, plugin state and recovery after injected faults.
5. `06eb2748819ed952065379924e9d39944a3315df` T-163 hygiene merge. No project
   schema bump in this stack. T-164's migration experiments belong solely to
   the proposed data-model branch.
6. `3085497` incorporates `ddbb069` (abort mixed-endpoint measurements even
   at an unchanged rate); `295fd7c` incorporates the initial null matrix report.
7. `c0d79fc` updates integrated Linux-only references. `ce45023` incorporates
   `05f79de` (prevent unwanted wrapping of the input selector) and `085c651`
   incorporates `7b9d65e` (put the WASAPI counter in the input header). Verify
   the headphone warning stays visible at 1260 × 220 drawer size on Windows.
8. `a949f8d` adds the hour-long soak evidence. `b95c754` brings in `92db007`
   (return acquired WASAPI packets on errors; handle empty and silent input).
   `26378a5` adds `b647348` (reuse title layouts during zoom). `14927f9` adds
   `f129ab0` (signal device changes without COM inside notification callbacks).
9. `36353f2` adds `a558e95` to resolve a rounding case in the cached clip
   title layout. Verify fully visible `Drums 12` remains readable at the
   boundary between an abbreviated and a complete label.
10. `7e2a342` adds the `ed57e33` test correction: click the export button
    after the summary has recentered. All 16 Linux opt-in tests passed
    separately, and the full Linux gate passed again at `7e2a342`.
    Repeat `cargo test --locked -p rizzdaw --test export -- --ignored`
    with the native debug CLI and test plugin present. Verify that a second
    export to the same destination warns and preserves the first WAV.
11. `1758a78` incorporates Windows Inspire. In `apps/rizzdaw/src/app.rs`
    the sole diff from `bd82e67` is the line setting `skip_welcome`. The
    save-path helpers and tests, Windows images, evidence, packaging and
    status all come from `bd82e67`.

### Linux measurements to compare

- [Confirmed Linux run at `1758a78`](../evidence/foundation-linux.md):
  full gate passed, 1,089 workspace tests passed including both Windows
  save-path regressions. The 16 opt-in tests passed separately at `160a332`.
  All 76 persistence tests with fault injection, 16 GUI journeys and
  eight probes passed. Factory comparison and renders passed; all six
  showcase WAVs matched the hashes linked above with zero clipped samples.
- The initial preview passed all 16 journeys, eight probes, factory byte
  comparison and rendering, and six showcase hashes with zero clipping. Its
  workspace run exposed the shallow drawer, Linux image differences and slow
  zoom. The drawer now chooses an explicit layout at narrow widths. Linux
  shell/spike references are separate from the native ones. Repeated loaded
  debug runs exceeded the 100 ms p95 ceiling. With lower contention, running
  the 32-track test back-to-back gave 51.76 ms on T-158 and 120.55 ms before
  the layout fix. After the fix, `cargo test --locked -p rizz-ui --test
  arrange_perf -- --nocapture` measured 57.41 ms p95. The 2560×1440 demo
  still differed by 220 pixels. After the rounding correction the same image
  passed against its existing reference and p95 was **60.84 ms**. Check release
  performance on the reference machine; this debug check only catches gross
  regressions.
- [Null soak](../evidence/T-161-linux.md): 3,600.002 s wall time, only
  3,209.25 s of audio; 601,735 callbacks at 48 kHz/256. Mean bridge load
  6.535%, p50/95/99/max 177/558/3,924/139,751.677 µs. **44,027 xrun
  increments; failed stability budget.** RSS start/peak/end 34,041,856 /
  35,123,200 / 11,067,392 bytes, 361 readings. Heavy swapping and concurrent
  builds preclude a leak or hardware conclusion. Use the real fixture below.
- [Vendor follow-ups](../evidence/T-159-linux.md): Linux mock release and
  startup policy tests, `x86_64-pc-windows-msvc` CPAL check and Clippy, and
  archive and offline guards (74 pristine, nine pinned files). T-158 is the
  independent audit of the earlier source. Its upstream drafts are separate
  from these local fixes. The worker now owns notification classification;
  endpoint activation across apartments, discovery cache, error callback
  behavior and unbounded teardown still require review before sign-off.

## Build, gate and compare

Run in PowerShell in the repository root. Check `$LASTEXITCODE` after **each**
external command; stop on errors and keep logs. Use Git, Rust/MSVC, cargo-deny,
Python 3 with the `py` launcher, and a fresh target dir. Avoid a shared target.

```powershell
$env:CARGO_BUILD_JOBS = '8'
$env:CARGO_TARGET_DIR = Join-Path (Get-Location) 'target'
Remove-Item Env:UPDATE_SNAPSHOTS -ErrorAction SilentlyContinue
cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
cargo build --release --locked -p rizzdaw -p rizzdaw-cli
py -3 tools/check-cpal.py
py -3 tools/check-assets.py --base origin/main
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
cargo test --locked -p rizz-persist --features fault-injection
Copy-Item Cargo.lock tests/journeys/Cargo.lock
cargo test --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui --no-run
cargo test --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui --locked -- --nocapture
$cli = '.\target\release\rizzdaw-cli.exe'
foreach ($p in 'link','mcp','create','pulse','mix-map','live-midi','afterglow','sound') {
    py -3 -B "scripts/check-$p.py" --cli $cli
    if ($LASTEXITCODE) { throw "Failed: $p" }
}
py -3 -B examples/factory/generate.py $cli --check --render
py -3 tools/check-renders.py $cli
```

Expect zero exits, no snapshot updates, all 16 journeys and all eight probes.
The Afterglow WAV reference is `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`.
The showcase checker reports full PCM24 WAV SHA-256 at 512 and 4096, 48 kHz;
expect identical pairs, zero clipping and Gravity −16.06 LUFS / −1.60 dBFS,
Neon Cathedral −15.77 / −1.63 and Paper Lanterns −16.98 / −1.60. Investigate
any cross-target difference; inspect PCM before attributing it to floating point.

## Unattended measurement

Use a quiet, powered machine with power-saving sleep disabled and low speaker
volume. Log hardware, endpoint, driver, exclusive/shared mode, power plan and
background processes. Choose **fresh output names** for every run.

```powershell
Copy-Item Cargo.lock benches/perf/Cargo.lock
cargo build --release --manifest-path benches/perf/Cargo.toml --target-dir target
.\target\release\rizz-perf.exe generate target/perf-v1
$song = 'target/perf-v1/perf.rizz'
& $cli validate $song
& $cli info $song
$app = '.\target\release\rizzdaw.exe'
& $app --soak $song --minutes 10 --rate 48000 --buffer 256 --device default --report target/quiet.json
& $app --soak $song --minutes 60 --rate 48000 --buffer 256 --device default --report target/hour.json
py -3 tools/audio-matrix.py $song --app $app --minutes 10 --out target/matrix --device default
```

1. Confirm the R-PERF-01 fixture has 32 tracks, 256 clips, 97 devices. A
   ten-minute R-PERF-04 pass needs actual 48 kHz / 256 frames, **zero** xruns
   and mean callback load ≤40%. A forced 480-frame endpoint is useful evidence
   at 480; repeat with a 256-capable endpoint to sign off the stated budget.
2. Check actual playback, automatic loop and clean exit. Inspect p50/95/99/max,
   frames vs elapsed time, `xruns_ms_delta` (elapsed ms, increment observed at
   control poll) and `memory_ms_rss_bytes` (elapsed ms, Windows working set).
   Compare start, warm minute 5, end, high-water and per-minute trend. Profile
   sustained growth with WPR; working set alone cannot prove leak freedom.
3. `target/matrix/summary.csv` must have eight rows for 128/256/512/1024 at
   44100/48000. Match per-cell JSON, compare actual periods to driver settings;
   report unsupported cells and forced formats distinctly. A measured cell is
   not automatically a stability pass. Run the matrix on an exact named endpoint
   too. A bogus device name must fail rather than quietly using null audio.

## Startup and real device checks

- In a disposable Windows account leave an edited autosave by terminating a
  scratch session after autosave completes. Run `& $app --recovery=defer $song`:
  direct lanes, no prompt, old autosave still on disk. Relaunch with `--recovery=ask`
  and verify a prompt. Restore the newest offer with `--recovery=restore` and
  save to a different path. Use `--recovery=discard` **only** on another scratch
  offer: just the newest offer is deleted, others deferred. Verify
  `& $app --no-start-dialog` opens blank lanes; a supplied empty project also
  skips the welcome panel. Recovery policy is separate from the welcome panel.
- Read [T-158 review](../evidence/T-158-cpal-review.md) before hardware work.
  Enable `CPAL_WASAPI_COM_TRACE=1` only for diagnostics. Compare actual OS thread
  IDs for acquire/use/release of each client, service and clock with symbols.
  Repeat for default and pinned devices, both directions, microphone permission
  granted and denied. Alternate valid and rejected configurations 100 times;
  compare `(Get-Process rizzdaw).HandleCount` before and after warmup and after
  closing each stream. Expect bounded handles, no late callbacks, crash or hang.
  The command-event fix doesn't prove COM apartment safety. Clear the trace
  variable before measuring performance.
- Inject empty-success and SILENT capture packets, including 24-bit input.
  Check that only nonempty acquisitions get one matching release, on the
  acquiring thread, including clock errors. Verify silence on incomplete
  output and no retry of failed ReleaseBuffer. Check unrelated device removal,
  rapid default changes and teardown during notification. Trace the worker's
  endpoint lookup cost. A failed unregister intentionally retains the callback
  and event to prevent a late call through a dangling pointer. Distinguish
  this failure from normal shutdown, verify successful unregister quiesces
  callbacks, and investigate any handle growth on the normal path.
- Start playback through an external USB interface and unplug that endpoint.
  Verify a loss indication, responsive controls, stopped playback or safe
  fallback and no crash. Reconnect, reselect the device and restart explicitly.
  Repeat during a disposable recording. Inspect retained files and recovery
  options; don't accept silent input substitution or an overwritten original.
  Repeat with an alternate default endpoint, then no replacement endpoint.
- With speakers muted and monitoring off, connect line out to **line in** at
  low level. Use the loopback measurement, save the measured offset and record
  a known pulse at a fixed bar. Measure onset against the backing WAV in samples
  across ten starts and two actual periods. Log raw/compensated offset and
  spread, endpoint, rate, loopback path, and the session startup flag counter
  before/after. A first packet flag alone cannot establish missing data. Do not
  use an unrelated Stereo Mix endpoint or infer drift correction.
- At 120 BPM, 4/4, 48 kHz set bars 3–7, four punch passes. Repeat with count-in
  Off, 1 and 2 bars (0/2/4 s). Verify moving transport, wrap at the boundary,
  pass counter, exactly 384,000 captured frames per pass and identical destinations
  at frame 192,000. Count-in must not be present in the takes. Undo/redo, reopen,
  comp and compare export. Right-click another track at bar 5 → **Overdub here**,
  record and stop: new clip on that track at frame 384,000, old source intact.
  Next ordinary Record must again create a new track. Opening controls and arming
  alone must not activate input.
- Exercise controlled loss first with `cargo test --locked -p rizzdaw --lib
  capture::worker::tests -- --nocapture`. For a live disposable take, lower
  monitoring, disable feedback, feed an impulse train and briefly pause just
  the WAV writer thread with a thread-specific debugger freeze while resuming
  the remaining process. Resume it after the queue fills. Do not suspend the
  whole process or unplug storage. Verify a nonmodal position warning, silent
  frames exactly matching the gap record, later impulses aligned, and original
  files retained. For an unknown Xrun verify a separate timestamped segment
  for review, never a splice masquerading as uninterrupted audio. Repeat with
  Timing → Stop on input loss, save preferences, restart; the prefix survives
  and recording stops. Record any driver-specific differences.
- Long take: `cargo test --locked -p rizzdaw --lib manual_limit_rotates_and_timestamp_gap_splits_without_splicing`
  exercises the small-cap path. With sufficient NTFS space run a stereo take
  until the remaining-file timer rolls over; confirm consecutive source frames
  across parts, sizes, duration, playback, import and undo. Sample at the
  boundary against a known input; compare sidecar and actual offsets.

## Files, display and sign-off

- Copy a relative-media example under `C:\Temp\音楽 café\Song`. In a developer
  shell create a junction (`cmd /c mklink /J C:\Temp\RDJ "C:\Temp\音楽 café\Song"`)
  and a directory symlink (`cmd /c mklink /D C:\Temp\RDS "C:\Temp\音楽 café\Song"`).
  Open via each alias, save, export debug JSON, Save As and Collect. Reopen via
  the other alias and the real directory. Check media hashes, relative paths,
  no `\\?\` strings in saved paths, no missing media or unexpected dirty state.
  Repeat with a file symlink. Open a `.rizz.json` source and press Ctrl+S:
  expect a project-save prompt suggesting the stem with `.rizz`. Confirm
  the source JSON stays intact, a typed `.rizz.json` or `.json` project
  name normalizes to `.rizz`, and subsequent Ctrl+S uses the adopted
  container. Explicit Export JSON must still produce readable JSON.
- Inspect 1280×720 at 100%, then repeat at 125% and 150%, including a larger
  screen at the same logical dimensions. Resize through tight widths, enable
  F12, open Record at minimum drawer height, browse a long endpoint list,
  inspect Filter and narrow numbered clips. Expect readable CPU numbers,
  reachable last input and Stop, correct dB/oct, distinct clip numbers and
  concise notices. Verify keyboard traversal and no lost bottom rows.
- Potential Windows reference changes due to CPU/transport spacing, filter
  units and numbered labels: `t15_empty_main_1280x720`, `t15_empty_main_2560x1440`,
  `t15_demo_main_1280x720`, `t15_demo_main_2560x1440`, `t15_palette_1280x720`,
  `t15_shortcuts_1280x720`, `t15_unsaved_dialog_1280x720`, `t21_devices_dock_1280x720`.
  The shared CPU indicator also affects `t15a_spike_mid_zoom_1280x720`,
  `t15a_spike_zoomed_in_2560x1440` and `t15a_spike_zoomed_out_2560x1440`.
  All eleven changed on Linux. Compare each visually before any native
  rebaseline. No gallery change expected.
- Record commands, actual formats, device IDs, screenshots, irregularities and
  untested items locally. Re-run the full gate after fixes. Hold integration for
  failed checks, lost data, deadlocks, stream lifetime violations or unexplained
  render differences.

### Version proposal for owner review

Keep `v0.1.0` immutable. Treat Compose through Inspire as milestone names. Pick
the next release version based on compatibility, e.g. `0.2.0-rc.1` then `0.2.0`
for the accumulated pre-1.0 work. Reserve `0.1.x` for backward-compatible fixes
on the 0.1 line. Bump workspace version and lockfile together only when cutting
a release; report the commit SHA for development builds. Version the project
schema independently and require an accepted CR and tested migration for bumps.
