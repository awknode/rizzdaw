# G7 downstream qualification — Manifold `30687599`

These are isolated experiments for the [device proposal](device-authoring.md).
The lab envelope is not a `.rizz` format revision. Native Manifold remains
an independently maintained upstream project. Use only generated inputs.

## Inspection, presentation and conversion

`device_reopen.inspect` takes immutable envelope bytes, an in-memory map from
digest to package bytes and host-only `LocalReview` facts. The envelope example
is `test_device_reopen.py`. The `embedded` value is the original UTF-8 JSON
text, not a decoded package to be reserialized. Referenced packages come only
from the map. Do not resolve paths or load URLs from the document. The lab
dependency set is an inventory of already verified content digests supplied
by the host. Publisher is an asserted label, not a verified signature.

Every result retains the input bytes for save-copy. Envelopes and package
documents are individually limited to 4 MiB, depth 24 and 65,536 values.
Duplicate members, nonfinite numbers and unpaired surrogates fail inspection.
The package and bundle have separate digests. The local review key binds
instance, publisher, package identity/version/content, runtime, catalog,
dependencies and allowed command kinds. Changing storage location alone does
not confer or revoke trust. A document cannot grant itself approval. Revoked
instances, packages or dependencies must remain inert even after prior review.
No extensions participate in executable policy. The caller must recheck facts
before preparation and publication, including revocation since inspection.

`review-matched` only permits proceeding to native validation. The oracle
neither authenticates a publisher nor validates all graph semantics, resolves
subgraph permissions, grants host access or authorizes running arbitrary JS.
The [Rune layout and migration model](device-layout.md) generates data, not
widgets. Unknown semantics block automatic conversion. Previewing an edit
does not modify the source, trust database or automation. Synthetic tests:

```sh
python3 -B -m unittest discover -s tools/renderer_lab
```

## Release Engineering: native scratch copy

Use the existing serialized build guard. Set `LAB` to the absolute path of
this checkout's `tools/renderer_lab`, `M` to a fresh disposable Git checkout
of `ShamanicArts/manifold` with normal LF blobs, and `OUT` to an absolute,
unused private results path outside both repositories. Use a fresh target
or prove the selected Cargo artifacts belong to this exact checkout. Require
locked dependencies. Run from a shell configured to stop on errors, preserve
all exit codes, test discovery, tool versions, source pins and executable
hashes. Do not commit the overlays or reuse a release checkout.

```bash
set -eu
umask 077
cd "$M"
test "$(git rev-parse HEAD)" = 306875991be96255cd02378c7827227794b719aa
test "$(git rev-parse 'HEAD^{tree}')" = 6747acff140f414919c56006835ae27c8b52faa1
test -z "$(git status --porcelain)"
mkdir "$OUT"
mkdir -p crates/manifold-native/tests
cp "$LAB"/{ring_probe,receipt_probe,g7_retirement_probe}.rs crates/manifold-native/tests/
cp "$LAB/g7_replay_probe.rs" crates/manifold-project-js/tests/
cp "$LAB/g7_session.rs" crates/manifold-project-js/examples/
cargo +1.99.1 test --release --locked -p manifold-native --lib parameter_transactions
cargo +1.99.1 test --release --locked -p manifold-native --doc parameter_transactions
cargo +1.99.1 test --release --locked -p manifold-native --lib resource_budget
cargo +1.99.1 test --release --locked -p manifold-native --test ring_probe --test receipt_probe --test g7_retirement_probe
cargo +1.99.1 test --release --locked -p manifold-project-js --test g7_programmable_devices --test g7_replay_probe
```

Expect 11 transaction tests including CLAIMED, six compile-fail examples,
four upstream resource tests, then 6 + 9 + 4 downstream tests. Require
8 upstream G7 tests and 4 [downstream replay cases](g7-replay-probe.md).
The retirement probes distinguish count from byte exhaustion and actual from
reserved usage; check abort/retry, exact fit in both commit orders, close
while staged, and reclaim. Never interpret an empty filter as a pass.

## Two independent feature builds

The example imports the pinned upstream generated controller from
`tests/support/bundles.rs`. Use the same target sequentially and copy the
first executable **before** building the second. `TARGET` below is the
absolute Cargo target directory, with the standard native release layout.

```bash
cargo +1.99.1 build --release --locked --target-dir "$TARGET" -p manifold-project-js --example g7_session
cp "$TARGET/release/examples/g7_session" "$OUT/default-bin"
cargo +1.99.1 build --release --locked --target-dir "$TARGET" -p manifold-project-js --example g7_session --no-default-features --features scripting
cp "$TARGET/release/examples/g7_session" "$OUT/scripting-bin"
sha256sum "$OUT/default-bin" "$OUT/scripting-bin"
python3 -B "$LAB/g7_exchange.py" "$OUT/default-bin" "$OUT/scripting-bin" "$OUT/exchange"
```

Each writer validates a native package round trip, exports a schema-1
catalog, runs seven generated steps, and saves the controller. The runner
checks full Git identity, the committed 11-file project-js source digest,
locked PsychoScript version/checksum, compiler, profile, target, feature
selection, package/catalog equality and session header. It tests the real
`modulated-gain` panel, fallback, and eight inspection outcomes per build.
Both self-reads must continue with the next 24 commands matching a fresh
deterministic run. Each foreign read must refuse specifically for the build
and also reject a caller supplying the foreign identity. The **probe** exits
zero on expected refusal. All six invocations and unchanged file hashes
are required before `exchange/report.json` is written. Preserve incomplete
outputs on failure; retry in a fresh directory. A Python mock pass alone
does not qualify native execution, a distribution build or a realtime host.
