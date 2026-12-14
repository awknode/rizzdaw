# T-185 · M1 bounded PCM reader — Linux

2026-12-14, `task/T-185-M1`, base `8732795`, red `36e35f2`, implementation
`aa80ec4`, review fixes `ee9b3f1` below. Re-review pending. Scope: worker prototype only. See
[draft residency decision](../changes/CR-draft-T-185.md).

## Research and use

Microsoft's [RIFF](https://learn.microsoft.com/en-us/windows/win32/xaudio2/resource-interchange-file-format--riff-)
specifies byte counts and word padding; [WAVEFORMATEX](https://learn.microsoft.com/en-us/windows/win32/api/mmreg/ns-mmreg-waveformatex)
defines frame alignment; [WAVEFORMATEXTENSIBLE](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ksmedia/ns-ksmedia-waveformatextensible)
distinguishes valid/container widths, channel mask and subtype. Tested against
the repository's resident Symphonia decoder, `hash_file` and native peak builder
on original synthetic files. No supplied audio or external product fixtures.

1. On a worker call `rizz_media::stream::scan(path, rate, expected_hash, progress)`.
   Use `None` only for new imports. `Resident(reason)` delegates to normal
   verified import; `Paged { source, peaks }` returns the full-file BLAKE3 via
   `source.hash()` and a native pyramid suitable for `write_peaks`. Reject
   errors. Strict RIFF length, fmt before one data chunk, finite samples only.
2. Share `PagePool::new(256, 16)` across assets. Move the returned reader to a
   worker calling `run`, or manually `step` it for offline work. `prefetch` takes
   a native frame and optional loop head and also predicts the next page.
   `request` returns `Ready(Lease)`, `Queued(key)` or coalesced `Pending(key)`.
   Drain `poll` including per-key errors; `Full` means drain, `Busy` requires
   releasing pins or splitting the working set. Some prefetch jobs may already
   be queued on pressure. The tests show both pump modes.
3. Slice from `frame - lease.first_frame()` to the valid page end, then request
   the next frame. `channel` is native, `stereo` duplicates mono by reference.
   Invalidate the whole pool on seek, cancel or relink; check generation on
   previously prepared leases. Re-scan changed media with the saved hash.
   Drop the pool before joining the worker. Retire a disconnected pool.

## Safety and bounds

One slot owns each PCM allocation, including during queue transfer. Eviction
selects a free or least-recently-used unpinned slot. `Arc::get_mut` gates the
only worker write. Shared immutable leases never cause PCM copies. A single
reader and two bounded channels transfer ownership; queued + executing +
uncollected jobs together cannot exceed depth. Only the pool advances generation
and checks it again at publication, even after a successful read. No `unsafe`.

Worker-side metadata checks at request/open/publication include Unix inode and
change time. Every newly read page must match its scan digest. No filesystem
snapshot guarantee: a metadata-preserving rewrite may escape fast detection on
a cache hit, which still serves verified old bytes. Full hash verification on
reopen remains required. Cancellation cannot interrupt a blocked OS call.

**RT boundary:** no callback integration. Only borrow already pinned samples in
processing. Pool operations include metadata I/O and standard channels; keep
all queue work, lease management, final drops and shutdown off RT. M2 must
provide RT transfers, miss handling, retirement and allocation-guard evidence.
Rollback: keep the current resident path (default); stop submitting work,
invalidate, retire leases off RT, drop pool and join reader. No format changes.

## Diagnostics

Linux 6.12.113+deb13-cloud-amd64 x86_64, AMD EPYC 7742 VM, pinned Rust
1.100.1, debug tests on a shared host, power mode uncontrolled. One serial
`working_set_and_block_windows` run on candidate, tmp files, 48 kHz stereo
Float32. Deterministic integer sequence (`wav` helper), no random seed. Raw
test output via the `--nocapture` command below; ephemeral files removed.
Full WAV BLAKE3 in ascending frame count:

```
a70b7def9e2a59cbec7a53cdabf8ea487a62c2c395946ad97b8d2f99405b4133
50efb7f64d14c4890c405e5e8ef292c1a50f3223e4d8cbda174ec8b42d90862a
```

|Frames|Resident decode + hash + peaks ms|Scan ms|Checked replay ms at 64 / 256 / 480 / 512 / 4096|
|---:|---:|---:|---|
|40,960|34.002|12.240|12.078 / 10.012 / 18.577 / 9.242 / 9.244|
|409,600|598.210|970.528|334.295 / 354.378 / 500.629 / 223.322 / 390.563|

Manual reader pump; replay includes metadata and comparisons to resident
samples. Zero differences, pressure or failures; high-water one, 2 / 47
evictions. These noisy timings do not establish a speedup or device safety.
The separate stalled-reader case filled depth 2, rejected 33 requests, drained
both completions and recovered. Replacement, cancellation, short reads, digest
mismatch despite matching metadata, pinned eviction, disconnection and threaded
two-offset/loop prefetch have separate tests.

PCM payload: 3 × 65,536 = 196,608 bytes for both runs (maximum 256 pages =
16 MiB); resident payload 327,680 / 3,276,800 bytes. Per scan: 128 KiB input
scratch + 64 KiB decode scratch, plus 32 bytes per indexed page (160 / 1,600)
and peak payload (5,120 / 96,000 bytes). Peak conversion temporarily also holds
the packed v1 representation (payload + 54 + 8 bytes per level). Reader scratch
128 KiB. Separately: one Slot, LRU index and reference-counted pair of vector
descriptors per page; depth Job and depth Return channel entries; source path,
format and stamp per index. Each active Lease adds a descriptor and pins one
existing page, not more PCM. No allocator overhead or RSS measurement; the
test retains its oracle. M2 needs isolated release import/replay/export RSS.

## Commands and outcomes

Cargo prefix for every row: `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/tmp/opencode/c185 CARGO_BUILD_JOBS=1 cargo`.

- `test --locked -p rizz-media` baseline exit 0: 33 passed. Duplicate baseline
  `test --locked -p rizz-media -q` timed out at 120 s during build, rerun 33/33.
- `test --locked -p rizz-media --lib stream::` red exit 101: missing scan,
  Selection, PagePool, Request. During development fixed an unsupported
  TrySendError method and a test mutation that changed both alignment and bit
  width (exit 101 each); initial Float32 and then width matrix passed.
- `test --locked -p rizz-media --lib stream:: -- --nocapture --test-threads=1`
  final exit 0: 11 passed, 10 filtered out.
- `test --locked -p rizz-media` final exit 0: 21 unit + 23 integration, 0
  failed or ignored, 0 doc tests. Existing unused workspace dependency warnings.
- `fmt -p rizz-media -- --check` and `clippy --locked -p rizz-media --all-targets -- -D warnings` exit 0 each.
- `git diff --check` exit 0. Removed `/tmp/opencode/c185` after checks.

Media-only assignment: no workspace/Windows gates, engine RT guard, app/CLI,
persistence, hardware, release benchmark or listening checks. No live claim.

## Replacement review follow-up · 2026-12-14

Starting at `d35e4f6`, regression commit `c69c1ec` reproduced both review
findings: a changed second path received the first path's success, and a
matching-stamp digest failure left a cached page available via a clone.

`ee9b3f1` retains up to eight distinct scan bindings inline per pending slot,
including the original requester. A clone reuses its binding. All must still
validate for a successful shared completion, even if they joined after I/O.
An unaffected path can retry after a failed completion. The ninth distinct
scan receives `Full` and can retry after publication. The descriptor overhead
is bounded by eight optional source handles per slot; no PCM copies or changes
to residency, page or queue limits. A stamp or digest mismatch or unexpected
EOF latches the scanned index as changed, shared by all clones across pools.
Ready lookups, queued reads and successful returns awaiting publication check
the latch. Only a fresh scan supplies a new binding. Existing leases are
immutable snapshots; retire prepared windows on change. This does not detect
a metadata-preserving edit until changed bytes are read.

Same Cargo prefix and Linux host as above:

- `test --locked -p rizz-media --lib stream::tests::binding_ -q`: red exit 101
  (2 failed); green exit 0 (3 passed, including bounded joins and retry).
- `test --locked -p rizz-media --lib stream:: -- --nocapture --test-threads=1`:
  exit 0, 14 passed, 10 filtered. Same hashes, active PCM, peak and index sizes.
  Resident/scan ms 20.958/37.203 and 309.217/425.635. Checked replay ms in
  the block order above: 70.598/40.471/38.916/33.673/31.397 and
  360.358/550.527/299.888/286.891/229.562. Diagnostic only.
- `test --locked -p rizz-media -q`: exit 0, 24 unit + 23 integration,
  zero failed or ignored, zero doc tests.
- `fmt -p rizz-media -- --check`, `clippy --locked -p rizz-media --all-targets -q -- -D warnings`
  and `git diff --check` each exited 0. Removed `/tmp/opencode/c185` again.
  Same media-only scope and untested environments as above.
