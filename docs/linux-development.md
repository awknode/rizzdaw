# Linux development

`rust-toolchain.toml` pins Rust by version. Run `rustc -vV` inside the checkout
and verify the native Linux host. Rustup installs the pinned compiler, Clippy
and rustfmt without changing the workspace toolchain file.

On Debian 13 use `build-essential`, `pkg-config`, `libasound2-dev`,
`libwayland-dev`, `libxkbcommon-dev`, `libx11-dev`, `libxi-dev`,
`libxcursor-dev`, `libxrandr-dev` and a Vulkan driver. For a headless machine
use `mesa-vulkan-drivers`, `xvfb` and `xauth`. The ALSA development files are
needed at build time even for null audio. Install PowerShell 7 (`pwsh`) for
the clean-room script, and cargo-deny 0.22.3. See [environment.md](environment.md)
for the reference tool versions.

```sh
export PATH="$HOME/.cargo/bin:$PATH"
bash scripts/check-linux.sh
```

For a headless run use `xvfb-run -a bash scripts/check-linux.sh`. Provide a
writable, private `XDG_RUNTIME_DIR` if your session has none. On smaller
machines set `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2`.
With dependencies and the advisory database already cached, use
`CARGO_NET_OFFLINE=true` to prevent network access; results then describe
the cached advisories only.

The preflight also checks the two independent manifests with their committed
lockfiles: `cargo check --locked --manifest-path benches/perf/Cargo.toml` and
`cargo check --locked --manifest-path tests/journeys/Cargo.toml --features gui --tests`.
The journeys package has only a test target, so select it explicitly.
Use a single `CARGO_TARGET_DIR` within one worktree for the batch. Do not copy
the root lock into these packages when running the checks. Refresh both
standalone locks explicitly when changing shared dependencies.

`rizz-perf generate NEW_DIR` retains the R-PERF-01 graph. Use
`rizz-perf generate-inspire OTHER_DIR` to add Reverb and Multiband to its
master. The `render`, `engine` and `ui` commands validate the exact stored
workload before measuring. Report the two fixtures separately.

This preflight reports each exit code, including the separate fault-injection
suite. It uses the committed workspace lockfile. Standalone suites such as
`tests/journeys` must also be run from their own instructions when present.
The Windows 10/11 MSVC gate `powershell -NoProfile -ExecutionPolicy Bypass
-File scripts/check.ps1` is required before merging.

## CLAP on Linux

Build `rizzdaw-cli` alongside `rizzdaw` for child-process scanning. The host
searches `$HOME/.clap`, `/usr/lib/clap`, `/usr/local/lib/clap`, the nonempty
colon-separated entries of `CLAP_PATH`, and folders added in Settings. Use
absolute paths; for instance, `export CLAP_PATH="$HOME/Audio FX:/opt/clap"`.
Case and literal backslashes distinguish paths on Linux. The `.clap` suffix
also accepts mixed case. Discovery descends eight levels, treats directories
as folders, and skips non-UTF-8 paths (the child report and cache use JSON).
Use Linux-native plugins. Scanning is isolated; running plugins are in-process.

The standard GUI profile keeps `RizzDAW/plugins/clap-cache.json` under
`$XDG_DATA_HOME` or `$HOME/.local/share`. The CLI also honors an explicit
absolute `LOCALAPPDATA` override. Its scan covers defaults and `CLAP_PATH`;
rescan in the GUI to include Settings folders.

The editor host tries floating Wayland when advertised by the session, then
floating X11 and a host-created X11 parent when `DISPLAY` is set. XWayland
can provide the latter two. Headless or incompatible plugins still have
generic controls. X11 uses the system Xlib (`libx11-dev` at build time).
For the native editor smoke test, install `x11-utils` for `xwininfo` and run:

```sh
xvfb-run -a cargo test --locked -p rizz-plugin-clap --test host_service native_editor_lifecycle -- --include-ignored
```

## Audio on Linux

The Linux backend uses cpal's ALSA host, including the virtual `default`
PCM. A desktop sound server can provide that PCM. Settings requests a rate
and 64–2048 frames; the actual device configuration can differ. A change of
route behind the same virtual PCM can be invisible to cpal. If necessary
reapply the device settings, or choose an explicit output. Use `--null-audio`
to bypass host enumeration. `cargo test --locked -p rizz-audio-io --test
linux_alsa` exercises a private silent ALSA PCM without changing the session's
audio configuration. Neither this test nor the paced null driver establishes
physical playback, unplug recovery or callback performance. See
[T-36 evidence](evidence/T-36.md) for limitations and manual checks.

Investigate GPU
snapshot failures against the same checkout and rendering backend before
attributing differences to a feature. Do not replace reference images to make
a different renderer pass.
