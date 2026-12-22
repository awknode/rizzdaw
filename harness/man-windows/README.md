# MAN-WINDOWS harness (task/man-windows-checks)

Windows Integrator evidence and test harness for MAN-01. Harness/tooling files
only — no Rune Studio source edits, no edits to either distributed candidate.

## Scope discipline

- Exact nested-Rune build invocation: `cargo build --locked --release
  --manifest-path experimental/rune/Cargo.toml -p rizzdaw-rune --bin studio`
  (see `manbuild.py`). Base-S build validates harness mechanics only.
  **Integrated build executes only on an Astra-pinned receipt.**
- Every measurement names its exact executable path + sha256 in the evidence
  header. Harness mechanics were pre-validated against retained 0.9.2 release
  binaries; that validates mechanics, never source behavior of S+delta.
- Isolated `LOCALAPPDATA` profiles under `harness/man-windows/profiles/`;
  user state is never touched. No cloud QA, no VMs, no paid sessions.
- Physical MIDI event flow is UNTESTED on this machine unless loopback
  hardware appears (see `evidence/inventory-w01.json`).

## Files

- `rinspect.py` — rune-inspect v2 JSON-RPC client (named pipe, chunked reads).
- `manlaunch.py` — isolated-profile launcher + tree/key/text/tap helpers.
- `manbuild.py` — exact build runner with provenance/toolchain capture.
- `inventory.py` — physical device/MIDI/backend availability evidence.
- `evidence/` — machine-generated JSON/log outputs (committed per receipt).
- `profiles/` — disposable isolated appdata (gitignored).

## Conventions

Bounded parallelism (`CARGO_BUILD_JOBS=1` default; at most `-j4` for
memory-tolerant phases) — the laptop runs at 80-90/95 GB commit. Evidence
files are machine-written; report digests verbatim, never transcribed.
