# Downstream qualification: historical saves and full-song identity

From the repository root, Python 3.10+ stdlib:

```sh
python3 -B tools/renderer_lab/qualification.py fixtures
python3 -B tools/renderer_lab/test_qualification.py
python3 -B tools/renderer_lab/qualification.py history "$PUBLIC_CAPTURE" "$PUBLIC_PIN"
# Authorized custodian only, offline, on a read-only copy outside the checkout:
python3 -B tools/renderer_lab/qualification.py custodian-song "$BUNDLE" "$PIN_FILE"
```

`fixtures` checks only public references. Tests use synthetic short streams.
The last two commands consume **external native evidence**. Exit 0 means the
requested check passed, 1 means valid but bit-different audio, 2 means invalid
evidence or failed safety controls. Never publish private inputs, command logs,
hashes, names, nulls or mapping. Only release approved aggregate counts.

## Trust and capture format

Use a frozen directory of regular single-link files. `manifest.json` is UTF-8
JSON ≤4 MiB, no duplicate keys, extra fields, nonfinite numbers or coercions.
The separately retained pin file contains the lowercase SHA-256 of its exact
bytes, optionally newline terminated. Have the independent capture supervisor
approve the input inventory, ordered mapping and producer identities **before**
rendering, witness the runs and seal the complete manifest at capture. Never
derive the trust pin from an untrusted submission. The checker cannot prove
which code ran, detect a lying supervisor, or establish inventory completeness
from opaque project bytes. Do not allow concurrent writers.

Both formats have `producers` keyed by `baseline` and `candidate`, each with
`revision` (40 lowercase hex) and `binary_sha256` (64 lowercase hex; distinct
binaries). All file digests below are raw SHA-256. Canonical JSON where specified
means Python `json.dumps(value, sort_keys=True, separators=(',', ':'), allow_nan=False)`
encoded as UTF-8. See `test_qualification.py` for executable example producers.

## History (`schema: "history/v1"`)

Only `manifest.json`. Follow [native persistence](project-transport.md), including
the `Document` and extension side map, on disposable copies. `cases` has four
filename keys pinned at `831a8b01`: `tests/fixtures/projects/`'s `sample-v1.rizz`,
`sample-v1.rizz.json`, `v0-synthetic.json`, and `experimental/rune/tests/fixtures/`'s
`nl1-forge-mapped.rizz.json`. Stage text as LF. For each case supply:

* `before`, `after`: input file hashes around candidate open → Save As to a
  **different** current container → reopen in candidate and original reader.
  `source_schema_version` is 0 for v0, otherwise 1; `read_only:false`,
  `save_as:true`, `warnings:[]` (persistence warnings, no media resolution).
* `opened`, `saved`, `reopened`, `baseline_reopened`: whole parsed v1 JSON
  snapshots, respectively native re-encoding on load, actual saved payload,
  candidate re-encoding after reopening and baseline re-encoding after reopening.
  Preserve array order, scalar types, IDs, raw extensions, parameters, plugin
  bytes and all metadata. Use the discrete token codec from
  `crates/rizz-persist/tests/migration.rs`. The independent v0 projection must
  match `v0-synthetic.expected-v1.json` before codec normalization (`mode:1`
  becomes `"high_pass"`, empty device params omitted). The binary sample uses
  its pinned JSON twin as oracle. Native readers must verify zstd/BLAKE3.
* Two **top-level** controls use canonical JSON input and report `before`,
  `after`, `wrote:false` plus: `newer` changes only sample JSON schema to 2,
  requires `source_schema_version:2`, `read_only:true`, `save_refused:true`;
  `bad_v0` sets first lane's first FX kind to `"reverb"`, requires
  `error:"migration"`. No automatic rewrite, downgrade or partial adoption.

## Custodian (`schema: "song/v1"`)

This is stricter than the two-folder `compare.py production` diagnostic.
`inventory` has `project` (digest of `project.bin`) and `media` (ordered list
of digests for `media-0000.bin` onward, 1–9999 entries). `mapping` maps `master`
and `stem-01` through `stem-07` to distinct opaque 64-lowercase-hex tokens
assigned to stable bus/track IDs. Keep the identity table separately in custody.

`runs` requires all eight `<side>-<mode>-<stage>` combinations: baseline/candidate,
resident/paged, initial/reopen. Observe effective paging, no silent fallback.
Each initial run saves a separate `<side>-<mode>-initial.saved`; start a fresh
process on that file for reopen. Every row contains exactly:

* `side`, `mode`, `stage`, `binary_sha256`, `inventory_sha256` (canonical original
  inventory), `mapping` (full object), `saved_sha256` (same for both stages),
  `opened_sha256` (original project for initial, paired save for reopen);
* `rate:48000`, `channels:"LR f32le"`, `start_frame:0`, `frames:9600000`,
  `block:512`, `warnings:[]`, `underruns:0`, `fallback:false`;
* `outputs` keyed like mapping, each value the digest of `<run>.<key>.f32le`,
  exactly 76,800,000 bytes of aligned interleaved stereo without headers.

All files are required, extras rejected. Compare each stream directly to its
baseline-resident-initial counterpart, including signed zero, in 8,192-frame
chunks. Reject wholly silent or nonfinite streams. No trimming, summing stems,
gain matching or offset search. That's 200 seconds, 153,600,000 scalar samples
per run and 56 comparisons. Bit identity does not establish musical quality,
real-time safety, native durability or release approval.
