#!/usr/bin/env bash
# RE2: run against the prebuilt Studio Rust test executable from this revision
# (--bin studio --features workspace-experimental,manifold-experimental).
# Usage: docs/rune/rw25-grains/probe.sh /path/to/deps/studio-HASH [runs]
# Run from the pinned checkout. Optionally set RW25_EXPECT_HEAD (full SHA)
# and RW25_EXPECT_SHA256 from the build receipt to check binary provenance.
# One fresh process and generated stereo fixture per run. The test holds C4
# on the mounted 760x320 panel and services the normal Studio poll with ~5 ms
# sleeps. All *_us observations are monotonic offsets from pointer-down:
# gate frame, first visible live cue with L > 0.005, last mailbox read,
# observed gate release, first stale frame and disappearance. Subtract
# last_read_us from stale_us and retired_us for the two measured cue ages.
# Includes host scheduling, null callback and UI polling. No device/DAC,
# display scanout or sample-accurate input-to-sound latency is measured.
set -euo pipefail

runs=${2:-3}
if [[ $# -lt 1 || $# -gt 2 || ! -f $1 || ! -x $1 || ! $runs =~ ^[1-9][0-9]{0,3}$ ]]; then
    echo "Usage: $0 /path/to/studio-test-executable [runs:1..9999]" >&2
    exit 2
fi
binary=$(realpath -- "$1")
root=$(git -C "$(dirname -- "$0")" rev-parse --show-toplevel)
head=${RW25_EXPECT_HEAD:-$(git -C "$root" rev-parse HEAD)}
checksum=${RW25_EXPECT_SHA256:-$(sha256sum -- "$binary" | cut -d' ' -f1)}
guard() {
    local status pin digest
    status=$(git -C "$root" status --porcelain --untracked-files=no)
    pin=$(git -C "$root" log -1 --format='%H parents=%P tree=%T')
    digest=$(sha256sum -- "$binary")
    if [[ -n $status || ${pin%% *} != "$head" || ${digest%% *} != "$checksum" ]]; then
        echo "Checkout or binary mismatch: $pin $status $digest" >&2
        exit 1
    fi
    echo "run=$i $1 cwd=$PWD root=$root head=$pin tracked=clean sha256=$digest" >&2
}
test_name=grain_panel::instrument::tests::mounted_grain_pad_down_sounds_and_expires_while_held_without_up_retrigger
for ((i=1; i<=runs; i++)); do
    guard before
    # libtest returns success for zero matches. Reject old or wrong binaries
    # instead of emitting an empty measurement. Preserve failed test logs.
    if ! log=$("$binary" --exact "$test_name" --nocapture --test-threads=1); then
        echo "$log" >&2
        guard after-failure
        exit 1
    fi
    guard after
    if [[ $log != *'rw25_grains rate_hz='* || $log != *'1 passed; 0 failed'* ]]; then
        echo "Expected one RW25 timing result from $1, got: $log" >&2
        exit 1
    fi
    row=${log#*rw25_grains }
    printf 'run=%d %s\n' "$i" "${row%%$'\n'*}"
done
