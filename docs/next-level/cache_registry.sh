#!/bin/bash
# Dash drops environment names with hyphens, including Cargo's binary paths.
# Cargo passes the compiler as $1. Cache third-party registry compilations
# only. The random target path otherwise defeats sccache's CARGO_* hash.
# Keep --out-dir, all compiler inputs and the real Cargo/test environment.
case "${CARGO_MANIFEST_DIR:-}" in
    "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*)
        unset CARGO_TARGET_DIR
        exec "$NL_SCCACHE" "$@"
        ;;
    *) exec "$@" ;;
esac
