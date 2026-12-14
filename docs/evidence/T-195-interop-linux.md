# T-195 · Rust and Python v2 transcript checks

**Test-only interoperability experiment, Linux, base `eaed6b7`.** The
[Rust generator](../../tools/link_vectors.rs) reads a synthetic client
transcript and the intended reply body on stdin. It verifies the Python client
tag via RustCrypto `Mac::verify_slice`. The [Python checker](../../tools/check-link-vectors.py)
compares both Rust output lines byte for byte with the Python HMAC reference.
Every input uses published synthetic key and nonce sequences from the
[known-answer test](T-195-proof-linux.md). Do not use these values for pairing.

## Reproduction outside the workspace

Copy `tools/link_vectors.rs` to an empty directory outside this checkout
(`/tmp/opencode/t195-interop` here). Use this disposable `Cargo.toml`:

```toml
[package]
name = "link-vectors"
version = "0.0.0"
edition = "2024"
publish = false

[[bin]]
name = "link-vectors"
path = "link_vectors.rs"

[dependencies]
hmac = "=0.12.1"
sha2 = "=0.10.9"
```

In that directory the following commands exited 0:

```sh
export PATH="$HOME/.cargo/bin:$PATH" CARGO_HOME=$PWD/cargo-home CARGO_TARGET_DIR=$PWD/target
cargo fetch
cargo build --locked --offline
cargo clippy --locked --offline -- -D warnings
```

Temporary lock SHA-256 `a8db15dfd66b3a85cd85cb8821f95992aba565ea81a9528db7da0cf43a7c2879`.
The disposable manifest and lock are outside the application. The versions
above were used for this experiment only. The integrator still needs to select
and review dependencies, licensing and advisories for a desktop implementation.
API references: [HMAC verification](https://docs.rs/hmac/0.12.1/hmac/) and
[SHA-256](https://docs.rs/sha2/0.10.9/sha2/).

From the proof checkout:

```sh
env PATH="$HOME/.cargo/bin:$PATH" rustfmt --edition 2024 --check tools/link_vectors.rs
python3 -B tools/check-link-vectors.py /tmp/opencode/t195-interop/target/debug/link-vectors
```

Both exited 0. Four exact agreements: receipt, authenticated denial, UTF-8
and both directions at 16,384 bytes. Nine refusals returned exit 2 with empty
output: one extra byte in either direction, changed body, wrong role, legacy
version, extra LF, invalid UTF-8, changed nonce and reflected proof.

This checks transcript encoding, tag verification and size limits. The child
process receives the complete synthetic input rather than operating on a
socket. It does not implement live dispatch, fresh key generation, permission
checks or JSON schema validation. The desktop requires the [v2 design](../changes/CR-draft-T-195.md)
before any proposal capability can be enabled.
