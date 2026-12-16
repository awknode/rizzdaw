#!/usr/bin/env bash
# Typecheck Windows production AND test code on Linux. No emulator or host
# libraries: cross-built C/assembly dependencies use the MinGW target below.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
export PATH="$HOME/.cargo/bin:$PATH"

case "${1:-all}" in
    all|msvc|gnu) mode=${1:-all} ;;
    *) echo 'usage: bash scripts/check-windows-targets.sh [all|msvc|gnu]' >&2; exit 2 ;;
esac

check() {
    local target=$1
    shift
    echo "==> cargo check --locked --target $target --all-targets $*"
    cargo check --locked --target "$target" --all-targets "$@"
}

# One crate can declare clashing externs in different modules, including a
# cfg(test) module. Treat this as a hard error even outside Clippy.
if [[ -n ${CARGO_ENCODED_RUSTFLAGS:-} ]]; then
    export CARGO_ENCODED_RUSTFLAGS+=$'\x1f-Dclashing_extern_declarations'
else
    export RUSTFLAGS="${RUSTFLAGS:-} -Dclashing_extern_declarations"
fi

if [[ $mode != gnu ]]; then
    # These packages can be checked with rust-std alone, without the MSVC
    # toolchain/SDK needed by the full desktop's native dependencies.
    check x86_64-pc-windows-msvc -p rizz-core -p rizz-score-wire -p rizz-dsp \
        -p rizz-audio-io -p rizz-plugin -p rizz-plugin-clap -p rizz-test-plugin
fi

if [[ $mode != msvc ]]; then
    # blake3 and zstd-sys need actual Windows C and assembler tools. The
    # workspace includes the desktop lib test (soak + recorder in one crate).
    if ! command -v x86_64-w64-mingw32-gcc >/dev/null && \
        command -v x86_64-w64-mingw32-gcc-posix >/dev/null; then
        export CC_x86_64_pc_windows_gnu=${CC_x86_64_pc_windows_gnu:-x86_64-w64-mingw32-gcc-posix}
    fi
    check x86_64-pc-windows-gnu --workspace
    check x86_64-pc-windows-gnu --manifest-path benches/perf/Cargo.toml
    check x86_64-pc-windows-gnu --manifest-path tests/journeys/Cargo.toml --features gui
fi
echo "Windows target metadata checks passed ($mode). Native MSVC build and execution still required."
