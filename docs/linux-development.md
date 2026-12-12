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

This preflight reports each exit code, including the separate fault-injection
suite. It uses the committed workspace lockfile. Standalone suites such as
`tests/journeys` must also be run from their own instructions when present.
The Windows 10/11 MSVC gate `powershell -NoProfile -ExecutionPolicy Bypass
-File scripts/check.ps1` is required before merging.

For plugin discovery, set `CLAP_PATH` to a colon-separated list of native
directories. CLAP audio processing and the Win32 editor host are separate:
use generic controls for Linux tests. A paced null driver does not establish
physical playback, unplug recovery or callback performance. Investigate GPU
snapshot failures against the same checkout and rendering backend before
attributing differences to a feature. Do not replace reference images to make
a different renderer pass.
