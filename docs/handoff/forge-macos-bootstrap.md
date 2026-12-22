# First native Mac session: Forge VST3 and Rune Studio

**Engineering handoff, not distribution approval.** Start only in an owner-activated Mac session. Budget the first 30 minutes for the thin native build and first diagnostic. Use the GUI login, an Apple-provided macOS SDK and a Metal-capable display. No SDK copying, sudo, system installs, credentials, unrelated development or edits to released artifacts. Keep logs and artifacts private. Never publish musician files, path-bearing reports or audio. Read AGENTS.md, docs/SPEC.md (§0.2, §4.1, §10.5), docs/STATUS.md in each checkout.

## Immutable implementation pins

| origin branch | commit | tree |
|---|---|---|
| `task/macos-forge` | `3dcc0c70aff133f6c48bfb591c3ea5a9e7e7cd02` | `ea8cb8185a2fb36c0ef76f609c24e4c7b4c40517` |
| `task/macos-studio` | `ff0e4bff0b1176b7a1caef199d50b4c1c7323a18` | `7cb5a44eb4f9d7c7c4be73f9a3fe0cd29e83282c` |

Keep this handoff open; the Forge implementation pin contains the preceding documentation revision. Forge descends from PR #6 `12ec8f6be5f175dba7f296e6b31cb9ac3982c414`; Studio descends from `v0.9.2` `0baab77ecffe394c8d6ac7697ab7958d112ef2d9`. The tag does not contain the plugin workspace. Do not merge or substitute either history. The shared UI branch is not an additional dependency. For reasoning and official links see [architecture](macos-architecture.md), [audit](macos-compatibility.json), [signing](../../tools/macos/README.md).

## Start here

Prerequisites: 13.0+ macOS, current compatible Xcode/CLT with active SDK, clang, libtool, lipo, vtool, otool, codesign and plutil. Full Xcode for Instruments and later notarization. Allow ~25 GiB free initially, more for two architectures. Use an existing checkout and normal repository access where possible. Bash; choose unused worktree names. Run the following in the parent directory of the desired worktrees. On an existing clone set `REPO` to its absolute path. The shell exits on mismatched pins and does not reset worktrees.

```bash
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
REPO=${REPO:-"$PWD/rizzdaw"}
if [ ! -e "$REPO" ]; then git clone --no-checkout https://github.com/mojomast/rizzdaw.git "$REPO"; fi
git -C "$REPO" fetch origin task/macos-forge task/macos-studio
F=3dcc0c70aff133f6c48bfb591c3ea5a9e7e7cd02
S=ff0e4bff0b1176b7a1caef199d50b4c1c7323a18
if [ ! -e mac-forge ]; then git -C "$REPO" worktree add --detach "$PWD/mac-forge" "$F"; fi
if [ ! -e mac-studio ]; then git -C "$REPO" worktree add --detach "$PWD/mac-studio" "$S"; fi
test "$(git -C mac-forge show -s --format='%H %T')" = "$F ea8cb8185a2fb36c0ef76f609c24e4c7b4c40517"
test "$(git -C mac-studio show -s --format='%H %T')" = "$S 7cb5a44eb4f9d7c7c4be73f9a3fe0cd29e83282c"
test -z "$(git -C mac-forge status --porcelain)"
test -z "$(git -C mac-studio status --porcelain)"
cd mac-forge
xcrun --sdk macosx --show-sdk-path
df -h .
export MACOSX_DEPLOYMENT_TARGET=13.0 CARGO_BUILD_JOBS=2
rustup toolchain install 1.100.1 --profile minimal --component rustfmt,clippy --no-self-update
cargo build --locked --release --manifest-path plugins/forge-vst3/Cargo.toml --lib --target "$(rustc -vV | awk '/^host:/ {print $2}')" --target-dir "$PWD/target/mac-bootstrap/forge/cargo"
```

If rustup is absent use the [official installer](https://rustup.rs/) with `-y --no-modify-path --profile minimal --default-toolchain none` and the PATH above. Use the native shell and toolchain, not a translated terminal. Do not change global defaults or silently update lockfiles. The direct build above deliberately needs neither Python nor a notice generator. Expect `target/mac-bootstrap/forge/cargo/<triple>/release/libforge_vst3.dylib`. For a quick compile diagnostic use `cargo check --manifest-path plugins/forge-vst3/Cargo.toml --locked --all-targets` with the same `--target` and `--target-dir`. Record the first actual failure with the exact command and tool versions before making edits. Make fixes on new `task/mac-native-forge` and `task/mac-native-studio` branches at the corresponding pins. Do not force-push.

## Bootstrap and packaging

From `mac-forge/` for all remaining commands. Use Python 3.11+ (`tomllib`); use an existing interpreter or, with an existing Homebrew, `brew install python@3.13` if missing and set `PY=python3.13`. The Python tools use standard library only. No Homebrew audio/graphics libraries are needed. If a tool is unavailable continue native compilation first. Use only the approved official Rust registry and pinned Rune Git repo; keep Cargo credentials out of logs.

```bash
export PATH="$HOME/.cargo/bin:$PATH" MACOSX_DEPLOYMENT_TARGET=13.0 CARGO_BUILD_JOBS=2
PY=${PY:-python3}
"$PY" -c 'import tomllib'
B=tools/macos/bootstrap.py
"$PY" -B "$B" doctor --studio ../mac-studio
"$PY" -B "$B" build --product studio --studio ../mac-studio
if ! cargo about --version 2>/dev/null | grep -q '0\.9\.3'; then
  cargo install --locked --version 0.9.3 cargo-about --root "$PWD/target/about"
  export PATH="$PWD/target/about/bin:$PATH"
fi
"$PY" -B "$B" smoke
"$PY" -B "$B" smoke --product studio --studio ../mac-studio
```

`doctor` prints SDK, OS, toolchain, architecture and Git identities. `build` uses explicit targets and checks each Mach-O, system dependencies and architecture. `stage` adds plist, resources, notices, unsigned hashes and local ad-hoc signing on copies. `smoke` includes those stages and runs the UI exercise. Accept `--arch arm64`, `--arch x86_64`, `--arch universal2`; default is native. New stage attempts create fresh directories under `target/mac-bootstrap/{forge,studio}/` and reuse build output. Record the printed `Evidence:` and `Local bundle:` paths. Verify manifests at the package level, not merely a successful cargo exit. If a license check fails, retain the diagnostic; never insert fake notices. A machine without a display may still build and stage. Never claim smoke based only on `open`.

Second slice only after native success and if SDK/toolchain support it:

```bash
rustup target add --toolchain 1.100.1 aarch64-apple-darwin x86_64-apple-darwin
"$PY" -B "$B" stage --arch universal2
"$PY" -B "$B" stage --arch universal2 --product studio --studio ../mac-studio
```

`lipo -create` must preserve both input slice hashes; verify the deployment version printed by vtool for every executable, including the CLI. No `/opt/homebrew`, checkout paths or unbundled `@rpath` dependencies. Test the correct process slice on each architecture separately. Report Intel build, translated execution and physical Intel separately.

## Validate the packaged bytes

Set `VST` and `APP` to the absolute printed ad-hoc bundle paths; set `VALIDATOR` to the approved matching-architecture [Steinberg validator](https://steinbergmedia.github.io/vst3_dev_portal/pages/What+is+the+VST+3+SDK/Validator.html) if available. Do not obtain an unapproved SDK or claim an independent pass for the in-tree smoke host.

```bash
codesign --verify --deep --strict --verbose=2 "$VST"
codesign --verify --deep --strict --verbose=2 "$APP"
xcrun nm -gU "$VST/Contents/MacOS/Forge" | grep -E '_(bundleEntry|bundleExit|GetPluginFactory)$'
"$VALIDATOR" "$VST"
"$APP/Contents/MacOS/rizzdaw-cli" scan-plugins --one "$VST" --out "$PWD/target/local-scan.json"
cargo test --locked --manifest-path ../mac-studio/Cargo.toml -p rizz-plugin --lib mac_
cargo test --locked --manifest-path plugins/forge-vst3/Cargo.toml --lib cocoa_geometry
```

- [ ] Confirm actual exports, `moduleinfo.json`, one instrument class `52495A5A464F52474553594E00000001`, 128 factory identities and scan report success. Inspect diagnostics if the child protocol returns a failed probe. The Studio generic host does not provide the native editor window for arbitrary VST3s.
- [ ] Forge smoke: real image, two windows and independent instances, resize, 16 attach/remove cycles, factory teardown. Verify visible paint and keyboard in a GUI VST3 host. Use a temporary plugin search directory or the user VST3 folder per [installation/removal](../../tools/macos/README.md); never overwrite an installed bundle. Open two editors, drag beyond bounds, Shift-fine, wheel, exact entry, cancel, search, audition and release, switch focus. Check host shortcuts and automation begin/end. Change display/backing scale and size, hide/show, close in reverse order, reload, repeat. Check for callbacks after teardown, stuck notes, leaks and duplicate actions. Do not run AppKit UI from Rust test-worker threads. Older native tests assume desktop physical-pixel scaling; record their failures separately and do not weaken assertions.
- [ ] In the host, play overlapping notes with sustain/bend, tempo changes and offset automation; save, close, reopen, offline render and compare. Confirm independent programs, sample-rate reactivation and callback allocation guard. Use generated material only.
- [ ] Studio: Finder launch relocated outside the repo, Metal window, two demos playable, layout persistence, native Save As into Documents and reopen. Cmd+, settings, dirty Cmd+Q cancel/save/discard, close last window separately. Test CoreAudio discovery, playback, recording permission denial/grant and retry, reconfiguration and actual negotiated rate. Check MIDI source discovery, repeated notes and disconnect. Record absent hardware as unverified. Confirm bundle hashes after using demos. No user project mutation.

## Portable evidence

```bash
P=plugins/forge-vst3
export CARGO_TARGET_DIR="$PWD/target/mac-bootstrap/forge/cargo"
export CARGO_BUILD_TARGET="$(rustc -vV | awk '/^host:/ {print $2}')"
"$PY" -B "$P/scripts/verify_portable.py" plan > target/plan.json
"$PY" -B "$P/scripts/verify_portable.py" run target/mac-a
"$PY" -B "$P/scripts/verify_portable.py" run target/mac-b
"$PY" -B "$P/scripts/verify_portable.py" compare target/mac-a target/mac-b
"$PY" -B "$P/scripts/verify_portable.py" compare-hashes "$P/fixtures/portable-linux-reference.json" target/mac-a
unset CARGO_TARGET_DIR CARGO_BUILD_TARGET
```

Use fresh evidence names. The plan checks 352 positive and 15 negative fixture records, the two exchange containers and 128 ordered patches. Expect 26 required adapter tests plus the capture test and 129 stereo files. The capture uses the shared runtime; host testing is separate. The [Linux digest set](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7930856583) is bound to the exact plan and requires no audio transfer. Exit 1 = differences, 2 = invalid/incomplete evidence. Reject nonfinite samples, missing tests and any bit difference including signed zero. If digests diverge, use `"$PY" -B "$P/scripts/verify_portable.py" compare "$LINUX_REF" target/mac-a` only with a privately supplied reference under the owner's transfer policy. Record first frame/channel, peak, RMS and spectral residual. Classify repeatability, onset/timing, pitch, release and tail before investigating CPU math, SIMD or libm; a perceptual explanation is not a waiver.

## Triage, release boundary and return

1. Verify pin/toolchain, GUI login, SDK, target triple, storage and deployment flags. Isolate Rust from ARC with `xcrun --sdk macosx clang -fobjc-arc -fblocks -Wall -fsyntax-only plugins/forge-vst3/native/editor.m`. Never set `FORGE_DARWIN_RUST_CHECK` on a Mac.
2. For discovery failures inspect plist, exact case, `file`, `otool -L`, `vtool -show-build`, `nm`, signing and matching host slice before changing loader logic. For a crash retain a private symbolicated stack and the smallest repeatable action. For UI hangs check main-thread ownership, reentrant calls and monitor/timer cancellation. For black Studio windows inspect VM Metal availability before changing Rune. Distinguish missing hardware, missing consent and stream configuration errors.
3. Report exact commit/tree per checkout, OS/SDK/CPU, commands, timings, first failures, fixes, hashes and missing checks using SPEC §10.5. Coordinate via PR #6 (Forge), #8 (shared UI), #9 (RE). No duplicate shared UI or DSP work. No release signing, notarization, publication or merges in this assignment. Later owner-authorized distribution uses the [inside-out signing and Gatekeeper procedure](../../tools/macos/README.md) on copies with owner-controlled Keychain access. Validate the downloaded container offline on a clean machine before release.

### Linux preparation record

TASK: macOS preparation · STATUS: partial pending native and regression evidence. REQUIREMENTS COMPLETED: platform scaffolding, tooling, audit, verification plan; R-CR-01..04 and RT boundaries observed. ARTIFACTS: above pins, [audit](macos-compatibility.json), [sources and future AU design](macos-architecture.md).

CHECKS RUN: `python3 -B tools/macos/audit.py --studio ../mac-studio --offline` matched 12 closures; `python3 -B plugins/forge-vst3/scripts/macos-test.py -v` 4 passed; `python3 -B plugins/forge-vst3/tests/portable_verify.py` 4 passed; `python3 -B tools/macos/test_bootstrap.py` 3 passed; `python3 -B ../mac-studio/tools/studio_macos_test.py` 1 passed. Synthetic and mocked checks only. `git diff --check` clean. Targeted rustfmt passed new files and Studio changes. Existing `src/lib.rs` and `src/editor.rs` have formatting differences at baseline; whole-workspace formatting attempt timed out.

Synthetic legacy packaging comparison on Linux: `python3 -B /tmp/opencode/mac-graphs/compare-packagers.py` (local harness) ran the baseline and final `package.py` with identical provenance and generated format-only ELF/PE inputs. After restoring the original non-Mac limitation and newline policy, 12 Windows, 12 Linux and 13 combined output files including archives matched byte-for-byte. This is packaging evidence only.

[RE Forge Linux](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7930934644): after a test-only OnceLock fix for a staged file repeatedly replaced during parallel authorization, `cargo test --locked` 299 passed / 0 failed / 1 ignored; native host 12/12 twice; strict Clippy and restaging regression passed at `967d220f`. A reused capture destination correctly failed closed. A fresh run passed all 27 required tests and matched all 129 reference renders byte for byte. The next commit adds the digest file, comparison utility and tests, and only reformats one Rust assertion. [Initial checks](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7930764578): `cargo check --locked --all-targets` and both geometry tests passed, Darwin cross-check stopped in a C dependency, MSVC cross-check lacked ml64.exe.

NOT RUN / BLOCKED: local Linux `build_slot.py --quick` denied admission below 6 GiB. `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1` unavailable on this host. Windows QA suspended. All Apple execution outstanding. CONTRACT CHANGE REQUESTS: none; protected paths unchanged vs bases. DEPENDENCIES REQUESTED: none in the product graphs. OPEN FINDINGS / RISKS: see triage above. CLEAN-ROOM ATTESTATION: I did not access forbidden sources (§0.2). NEXT READY TASK SUGGESTION: native thin build and first UI smoke.
