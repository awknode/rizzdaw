# T-198 · L3 report byte boundaries (Linux)

Fixture only, ready for independent review. Base `29eee54`, red `42aa273`,
green `58b5eeb`. This extends the [workshop fixtures](T-198-fixtures-linux.md),
which measure line sizes and evict by payload length. The new test uses
synthetic data, standard-library JSON and an in-memory byte sink. It imports
no bridge code and needs no credentials. Review remains CLI-only.

## Reproduce from the worktree root

Python 3.13.5. SHA-256 of `tools/test_report_budget.py` after FIFO review:
`7dac38f9a6fef6b1ea1954be055c42922a5734c49eaeae48d5967dec9bccc014`.

| Command | Outcome |
| --- | --- |
| `python3 -B tools/test_report_budget.py -v` (red) | Exit 1, 7 tests, 6 failures including subtests: result-only sizing missed four line overflows and two FIFO evictions. |
| `python3 -B tools/test_report_budget.py -v` (green) | Exit 0, 9 passed, 0 failed or skipped. |
| `python3 -B tools/test_workshop_review.py -v` | Exit 0, 19 passed, 0 failed or skipped. |
| `git diff --check 29eee54` | Exit 0. |

## FIFO review follow-up · base `d3013e9`

Immediately before inserting the seventeenth entry or the fourth record
that would take the cache to **4,194,305 bytes**, the fixture requests
revision 0 without supplying a report and checks the returned ID and report.
FIFO still evicts 0, retaining revisions 1–16 or 1–3 respectively. The
exact 4,194,304-byte control retains all four revisions. Both Python suites
above passed again (9 and 19 tests); `git diff --check` exited 0.

Negative control: the in-memory LRU variant below exited 1 as expected
(9 tests, 3 failures including subtests). It evicted 1 instead of 0 for the
entry count, extra key byte and extra metadata byte.

```sh
python3 -B - <<'PY'
from tools import test_report_budget as t
class LRU(t.FixtureSession):
    def publish(self, request_id, identity, *args, **kwargs):
        key = t.encoded(identity)
        if key in self.cache:
            self.cache[key] = self.cache.pop(key)
        super().publish(request_id, identity, *args, **kwargs)
t.FixtureSession = LRU
t.unittest.main(module=t, verbosity=2)
PY
```

## Boundary observations

- **Line:** The fixture counts the ASCII JSON-RPC envelope, request ID,
  `isError`, structured report, escaped JSON text copy and final LF. A quote,
  backslash, newline, `é` and `🎵` exercise both escaping layers. The success
  line with ID `1` is 214 + 2 × 524,181 = **1,048,576 bytes**. Both copies
  decode to the original. Reusing the result for ID `10` adds one byte and
  emits nothing; ID `2` still works. A quoted `🎵` ID alone costs 14 bytes.
  Success and tool-error misses at 1,048,577 bytes write and cache nothing.
  An exact-limit tool error is sent but never cached.
- **Session:** Each record retains three encoded buffers: 309 bytes of key
  (including revision, media digest and settings), 32 of metadata and
  179 + 2 × 524,028 of result. Four records occupy **4,194,304 bytes**.
  Adding one byte to just the fourth key or just its metadata evicts the
  oldest, leaving 3,145,729 bytes. A seventeenth small entry also evicts
  the oldest. A key larger than the entire budget bypasses retention without
  displacing a valid record. Request IDs and LF are rebuilt on every send.
- **Refusals:** NaN and both infinities fail in ID, nested settings, metadata
  and nested readings before output or retention. Revocation after encoding
  on a hit or a miss clears the warm cache, leaves previously sent bytes
  untouched and blocks subsequent sends.

The budget covers retained encoded data, excluding Python object overhead,
temporary encoding buffers and the test sink. A synchronous hook models
revocation ordering. Real concurrent publication, bounded subprocess I/O,
dependency validation and safe protocol errors still need integration review.
No Cargo, Windows, CLI or live MCP checks in this fixture assignment.
