# Windows: compare egui and Rune startup and idle cost

Use `experimental/rune/tools/bench.py` on the RTX 4070 laptop with 64-bit
CPython 3.10+ and an unlocked local desktop. No packages, administrator rights
or build step are needed. This covers part of the [measurement protocol](performance.md).

## Prepare two comparable runs

1. Use separate, trusted release builds from isolated target directories. Select
   the actual GUI executables, not launchers that forward to another process.
   Close existing instances yourself. Use a test profile and disposable project
   copies: apps may persist preferences or write caches. Keep production work closed.
2. Plug in AC power. In Windows **Settings → System → Display → Graphics**, set
   both executables to the same high-performance GPU. Verify the RTX 4070 is
   actually used (app logs or Task Manager's GPU engine during a trial). Record
   Windows build, CPU, GPU/driver, power mode, build revisions/toolchain, display
   resolution, window size, refresh, DPI, project and audio configuration.
3. Launch each once by hand. Check both open the intended view, stopped, without
   a splash, startup prompt, recovery dialog or background import. Match audio
   device, rate and buffer, or use null audio on **both** if supported. A Rune
   shell without the same workload can only give a smoke baseline. Keep the app
   unobscured on the same monitor and leave all input alone during collection.

## Run from the checkout root in PowerShell

Replace both paths and the note. The example suppresses the egui start dialog
and defers recovery. Rune receives no arguments by default. Add flags only if
the selected builds support them, one token per option (e.g. `--egui-arg=--null-audio`,
`--rune-arg=--null-audio` or `"--egui-arg=$projectCopy"`).

```powershell
$tool = '.\experimental\rune\tools\bench.py'
$builds = @(
    '--egui', 'C:\Bench\egui release\rizzdaw.exe',
    '--rune', 'C:\Bench\rune release\rune.exe',
    '--egui-arg=--no-start-dialog', '--egui-arg=--recovery=defer'
)
py -3 -B $tool @builds --pairs 1 --seconds 2 --out "$env:TEMP\rune-smoke.jsonl"
```

Confirm both apps launched and exited normally. Then collect the warm series:

```powershell
$out = Join-Path $env:TEMP ('rune-warm-' + (Get-Date -Format yyyyMMdd-HHmmss) + '.jsonl')
py -3 -B $tool @builds --pairs 6 --settle 5 --seconds 10 --timeout 30 `
    --note 'warm; egui REV; Rune REV; RTX 4070; driver VERSION; workload DETAILS' --out $out
$LASTEXITCODE
Get-Content $out -Tail 1 | ConvertFrom-Json | Format-List
```

Pairs run sequentially egui→Rune, Rune→egui, repeating. Use `--first rune`
to reverse the order. Increase `--settle` for slower loading. Run cold trials
separately: reboot between single-pair sessions, alternate `--first` manually,
and label the first launch after each reboot. The second app may benefit from
shared caches. The harness never flushes caches or infers a cold start.

## Read the evidence

The new UTF-8 JSON Lines file contains the configuration (including paths and
arguments), one record per attempted run, then a summary. Keep the raw files,
including failures; redact local paths before sharing. Medians use only complete
successful pairs. `paired_delta_median` is the median of **Rune minus egui**
within each pair; CPU differences are percentage points.

- `visible_ms`: monotonic time from just before process creation to detection of
  a visible, unowned, non-minimized top-level window with a nonempty client area
  belonging to the child PID. Polls about every 10 ms, subject to scheduling.
  A dialog can qualify. This does not prove first paint, usability or R-PERF-05.
- `idle_cpu_pct`: after settling, change in process kernel + user CPU time divided
  by measured elapsed time and logical CPU count, times 100. The default is ten
  one-second intervals (11 counter samples), matching the stopped, no-input
  duration in R-PERF-03 (proposed target ≤2% of total CPU). Raw samples include
  elapsed seconds since launch, cumulative CPU in 100 ns units, interval CPU %
  after the baseline, and working-set bytes.
- `working_set_mib`: mean sampled resident working set including shared pages;
  `growth_mib`: final minus initial. Only the launched process is counted. GPU
  usage, frame times, input latency, helper processes and xruns need separate probes.

Exit 0 means collection finished. The script requires two distinct absolute
`.exe` paths, starts them directly without a shell, and refuses to overwrite a
report. After sampling it rechecks the child and window PID, sends `WM_CLOSE`
to that window and waits up to 10 seconds for exit. It never force-kills an app.
On failure (including a missing window after `--timeout` seconds), the series
stops with a nonzero exit. Inspect the last run's `error`, close any leftover
test instance manually and retry with a fresh output path.

Portable checks (synthetic counters and mocked launches only):

```powershell
py -3 -B .\experimental\rune\tools\bench_test.py -v
```
