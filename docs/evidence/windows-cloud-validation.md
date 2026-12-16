# Windows Cloud Environment Validation — RizzDAW

- **Date:** 2026-12-16
- **Session:** `devin-8586c001a9014d108028e349ae196b57` (https://app.devin.ai/sessions/8586c001a9014d108028e349ae196b57)
- **Repository / Commit:** `mojomast/rizzdaw` @ `745e4ab7b9a8dacdb54354b0b149d28aeaf4f8f8`
- **Branch:** `task/windows-cloud-validation`
- **Overall Outcome:** **PARTIAL PASS** — Build, `fmt`, `clippy`, `cargo-deny`, `cleanroom`, GUI smoke (`--null-audio`), and clean workspace build timing all **PASS**. `scripts/check.ps1` and `cargo test -p rizz-persist --features fault-injection` **FAIL** under the VM's default 8.3 short `%TEMP%` path (`C:\Users\ADMINI~1\AppData\Local\Temp` vs canonical `Administrator`, 11 tests); setting `TEMP`/`TMP` to the long path fixes all 11 (including 75/75 `rizz-persist --features fault-injection` tests). The remaining 6 workspace failures are 8–27 px `rizz-ui` GPU snapshot diffs caused by running without a hardware GPU (Microsoft WARP software renderer).

---

## 1. Machine Specifications & OS Confirmation

| Field | Value |
| --- | --- |
| `uname -a` | `MSYS_NT-10.0-20348 devinbox 3.5.4-395fda67.x86_64 2024-11-25 09:49 UTC x86_64 Msys` |
| OS | Microsoft Windows Server 2022 Standard `10.0.20348` (Build 20348) |
| `/c/Users/Administrator` | Exists (`C:\Users\Administrator`) |
| CPU | `Intel(R) Xeon(R) Platinum 8375C CPU @ 2.90GHz` — 8 physical cores / 8 logical processors |
| RAM | 32 GB |
| Disk (`C:`) | 91.15 GB free / 127.88 GB total (at session start) |
| GPU | None attached (software rendering / WARP) |
| Audio Hardware | None (cloud VM; `--null-audio` used everywhere) |

---

## 2. Toolchain Verification & Missing Installs

Note: The session started from an incomplete snapshot build (the `mojomast/rizzdaw` blueprint had not completed), so `cargo-deny` was missing while MSVC, Rust, Python, and ffmpeg were already present.

| Prerequisite | Pre-installed? | Version / Location | Action Taken |
| --- | --- | --- | --- |
| MSVC Build Tools | Yes | Visual Studio 2022 BuildTools (`14.44.35207`), `cl.exe 19.44.35230 for x64`, Windows Kits `10.0.26100.0` | None |
| Rust (`rust-toolchain.toml`) | Yes | `rustc 1.100.1 (20ddd0171 2026-11-25)`, `cargo 1.100.1 (3acc79c0c 2026-11-05)`, `rustup 1.29.3`, toolchain `1.100.1-x86_64-pc-windows-msvc` with `rustfmt` and `clippy` | None |
| `cargo-deny` | **No** | Missing (`cargo deny` failed with `no such command: deny`) | Checked `choco search cargo-deny --exact` (0 packages found); installed via `cargo install --locked cargo-deny` -> **`cargo-deny 0.22.3`** (`C:\Users\Administrator\.cargo\bin\cargo-deny.exe`, exit 0, 2m 30s) |
| Python | Yes | `Python 3.13.12` (`/c/Program Files/Python313/python` and `py -3`) | None |
| `ffmpeg` | Yes | `ffmpeg version 9.0.2-essentials_build-www.gyan.dev` (`/c/ProgramData/chocolatey/bin/ffmpeg`) | None |
| Chocolatey | Yes | `choco 2.7.5` | Used to check `cargo-deny` availability |

---

## 3. Validation Steps (In Order)

### Step 1: `cargo build --locked -p rizzdaw -p rizzdaw-cli`

- **Command:**
  ```bash
  export PATH="$HOME/.cargo/bin:$PATH"
  cargo build --locked -p rizzdaw -p rizzdaw-cli
  ```
- **Exit Code:** `0`
- **Outcome:** **PASS**
- **Duration:** `5m 00s` (cold crate download + initial compile; `target/` was absent)
- **Notes:** Produced 4 existing manifest warnings for unused workspace dependencies (`anyhow`, `clap-sys`, `raw-window-handle`, `realfft`). Zero errors, no memory-pressure (`os error 1455`) or incremental cache issues.

---

### Step 2: `scripts/check.ps1` (`CARGO_BUILD_JOBS=4`)

- **Command:**
  ```bash
  export PATH="$HOME/.cargo/bin:$PATH"
  export CARGO_BUILD_JOBS=4
  powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
  ```
- **Exit Code:** `1`
- **Outcome:** **FAIL** (4 of 6 sub-steps passed; `test` and `test-fault` failed on Windows 8.3 short `%TEMP%` path mismatch)
- **Sub-step Summary:**

| Step | Outcome | Exit Code | Details |
| --- | --- | --- | --- |
| `fmt` (`cargo fmt --all -- --check`) | **PASS** | `0` | Clean |
| `clippy` (`cargo clippy --workspace --all-targets -- -D warnings`) | **PASS** | `0` | Finished in `1m 24s` |
| `test` (`cargo test --workspace`) | **FAIL** | `101` | Aborted on first failing crate `rizz-persist --test collect_preset`: `moved_relative_media_wins_over_changed_absolute_on_save_and_save_as` (left `...\Administrator\...` vs right `...\ADMINI~1\...`) |
| `test-fault` (`cargo test -p rizz-persist --features fault-injection`) | **FAIL** | `101` | Same `collect_preset` 8.3 `%TEMP%` mismatch; all 9/9 `tests\atomic_save.rs` tests (including all 5 `faults::*` tests) passed |
| `deny` (`cargo deny check licenses bans advisories`) | **PASS** | `0` | `advisories ok, bans ok, licenses ok` |
| `cleanroom` (`scripts/cleanroom-check.ps1`) | **PASS** | `0` | `cleanroom-check: OK (1894 files scanned)` |

#### Diagnostic Follow-up: Full Workspace (`--no-fail-fast`) & Long `TEMP` Verification

Because `scripts/check.ps1` runs `cargo test --workspace` without `--no-fail-fast`, we ran the full workspace test suite to observe every crate on Windows:

- **Command:**
  ```bash
  export PATH="$HOME/.cargo/bin:$PATH"
  export CARGO_BUILD_JOBS=4
  cargo test --workspace --no-fail-fast
  ```
- **Exit Code:** `101`
- **Totals:** **127 test suites — 1,351 passed, 17 failed, 38 ignored**
- **Root-Cause Breakdown of All 17 Failures (only 2 distinct environment causes):**
  1. **Windows 8.3 short `%TEMP%` (`ADMINI~1` vs `Administrator`) — 11 tests across 5 targets:**
     - `rizz-persist --test collect_preset` (1): `moved_relative_media_wins_over_changed_absolute_on_save_and_save_as`
     - `rizzdaw --lib` (5): `project::tests::export_rebases_relative_and_located_media_and_keeps_extension_data`, `session::beat_import_is_guarded_atomic_and_scoped_to_one_print`, `session::paged_tests::paged_reject_changed_then_locate_original`, `session::paged_tests::paged_retry_all_nine_absolute_paths`, `studio::tests::starter_print_undo_and_project_draft`
     - `rizzdaw --test journeys` (1): `arrange_play_save_reopen`
     - `rizzdaw --test recovery_safety` (3): `canonical_project_and_media_paths_survive_save_and_collect`, `changed_original_after_restore_cannot_be_silently_overwritten`, `same_id_concurrent_editors_cannot_clean_or_discard_one_another`
     - `rizzdaw --test studio_loop` (1): `live_and_reopened_loop_wrap_only_when_enabled`
     - **Verification with non-8.3 `TEMP`/`TMP`:** Re-running all 5 targets with `$env:TEMP = 'C:\Users\Administrator\AppData\Local\Temp'; $env:TMP = 'C:\Users\Administrator\AppData\Local\Temp'` passed **100%** (exit code `0`: `rizz-persist` 75/75 + 1 doctest; `rizzdaw --lib` 335/335; `journeys` 4/4; `recovery_safety` 12/12; `studio_loop` 2/2).
  2. **Software Renderer (WARP) GPU Snapshot Pixel Diffs — 6 tests across 2 targets (no hardware GPU attached):**
     - `rizz-ui --test shell` (5 failed, 14 passed):
       - `snapshot_demo_main_window_1280x720` (22 px diff)
       - `snapshot_demo_main_window_2560x1440` (27 px diff)
       - `snapshot_devices_dock_1280x720` (17 px diff)
       - `snapshot_palette_and_shortcuts` (27 px diff on palette, 8 px diff on shortcuts)
       - `snapshot_unsaved_dialog` (19 px diff)
     - `rizz-ui --test spike_snapshots` (1 failed, 2 passed):
       - `spike_zoomed_out_2560x1440` (18 px diff)

---

### Step 3: `cargo test -p rizz-persist --features fault-injection`

- **Command (default VM environment):**
  ```bash
  export PATH="$HOME/.cargo/bin:$PATH"
  cargo test -p rizz-persist --features fault-injection
  ```
- **Exit Code:** `101` (**FAIL** on default 8.3 `%TEMP%`)
- **Result:**
  - `unittests src\lib.rs`: 18 passed, 0 failed
  - `tests\atomic_save.rs` (the fault-injection suite): **9 passed, 0 failed** (`faults::corrupted_json_temp_fails_verification`, `faults::first_save_with_fault_creates_nothing`, `faults::fault_after_sync_keeps_old_file`, `faults::fault_at_every_step_is_named_and_harmless`, `faults::corrupted_temp_fails_verification`, plus 4 baseline atomic-save tests)
  - `tests\collect_preset.rs`: 10 passed, 1 failed (`moved_relative_media_wins_over_changed_absolute_on_save_and_save_as` due to `ADMINI~1` vs `Administrator`)
- **With `--no-fail-fast`:** 74 passed, 1 failed (+ 1 doctest passed).
- **With long `TEMP`/`TMP` (`C:\Users\Administrator\AppData\Local\Temp`):**
  - **Exit Code:** `0` (**PASS** — 75/75 tests + 1 doctest passed).

---

### Step 4: GUI Smoke Test (`cargo run -p rizzdaw -- --null-audio`)

- **Command:**
  ```bash
  export PATH="$HOME/.cargo/bin:$PATH"
  cargo run -p rizzdaw -- --null-audio
  ```
- **Exit Code:** `0` (clean exit after closing window)
- **Outcome:** **PASS**
- **Observations:**
  - Launched and rendered crisply on Windows Server 2022 desktop (WARP/software wgpu).
  - Displayed the `--null-audio` banner: `Null audio device — no sound is output (--null-audio).`
  - Verified live UI interactivity: transport bar (`1.1.000`, `120.0 BPM`, `4/4`, `1/16`, `CPU 1%`), Studio tabs (`MIDI Studio`, `Drums`, `Sampler`, `Record`, `Mix Map`, `Ideas`), Factory browser (`303 / 303 files`), Arrange view, Master mixer strip (`48.0 kHz · 512 samples · 10.7 ms`), and responsive Command Palette (`Search` opened and dismissed cleanly via `Esc`).
  - Maximized and captured full-screen screenshot: [`docs/evidence/windows-cloud-gui-smoke.png`](./windows-cloud-gui-smoke.png)

---

### Step 5: Clean Workspace Build Timing

- **Methodology:**
  - Removed all prior build artifacts via `cargo clean` (freed `29,658` files / `28.3 GiB`).
  - Timed `cargo build --locked --workspace` (dev profile, default parallelism = 8 logical cores, warm `~/.cargo` crate registry cache so zero network download latency is included) using PowerShell `[System.Diagnostics.Stopwatch]`.
- **Command:**
  ```powershell
  cargo clean
  $sw = [System.Diagnostics.Stopwatch]::StartNew()
  cargo build --locked --workspace
  $code = $LASTEXITCODE
  $sw.Stop()
  ```
- **Exit Code:** `0`
- **Outcome:** **PASS**
- **Wall-Clock Time:** **`218.39s` (`03:38.39`)** (`cargo` reported `Finished dev profile [unoptimized + debuginfo] target(s) in 3m 38s`)
- **Machine Specs:** Windows Server 2022 Standard (Build 20348), 8-core Intel Xeon Platinum 8375C @ 2.90 GHz, 32 GB RAM, local NVMe/SSD (`C:`).
- **Notes:** No `os error 1455` (paging file too small) or `cached cgu` corruption occurred even at full 8-core parallelism.

---

## 4. Delegated to Local Machine / Not Verified Here

The following checks cannot be executed on this GPU-less, audio-less Windows cloud VM and are **delegated to a local Windows machine**:

1. **Real Audio Hardware / WASAPI Endpoint Tests** — No physical or virtual WASAPI audio render/capture endpoints exist on Windows Server 2022 cloud VMs; `--null-audio` was used everywhere. Ignored tests requiring real endpoints (e.g., `rizz-audio-io::periods::wasapi_output_periods`, `rizzdaw::studio::tests::input_preferences_are_visible_at_720p`) remain delegated to local hardware.
2. **Hardware GPU Snapshot Baseline Parity** — The 6 `rizz-ui` snapshot diffs (8–27 px) occur under Microsoft Basic Render Driver / WARP; exact 0-pixel parity against Windows hardware-GPU baselines must be verified on a GPU-equipped Windows machine.
3. **Ignored Acceptance / Prebuilt-Fixture Tests** — Workspace tests marked `#[ignore]` requiring external setup (`RIZZ_FLOW_BIN`, prebuilt CLAP fixture alongside GUI, release probe overhead) were not run.
