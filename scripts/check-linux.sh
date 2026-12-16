#!/usr/bin/env bash
# Linux development checks. The merge gate remains scripts/check.ps1 on Windows.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
unset UPDATE_SNAPSHOTS

failures=()
run() {
    local label=$1 code
    shift
    printf '\n==> %s\n' "$label"
    "$@"
    code=$?
    printf '%s: exit %d\n' "$label" "$code"
    if (( code != 0 )); then failures+=("$label ($code)"); fi
}

run fmt cargo fmt --all -- --check
run perf cargo check --locked --manifest-path benches/perf/Cargo.toml
run journeys cargo check --locked --manifest-path tests/journeys/Cargo.toml --features gui --tests
run windows-targets bash scripts/check-windows-targets.sh
run clippy cargo clippy --locked --workspace --all-targets -- -D warnings
run test cargo test --locked --workspace --no-fail-fast
run test-fault cargo test --locked -p rizz-persist --features fault-injection
deny_args=()
if [[ ${CARGO_NET_OFFLINE:-} == true ]]; then deny_args+=(--offline); fi
run deny cargo deny "${deny_args[@]}" check licenses bans advisories
run cleanroom pwsh -NoProfile -File scripts/cleanroom-check.ps1

if (( ${#failures[@]} )); then
    printf 'Linux preflight failed: %s\n' "${failures[*]}" >&2
    exit 1
fi
printf 'Linux preflight passed. Windows verification is still required.\n'
