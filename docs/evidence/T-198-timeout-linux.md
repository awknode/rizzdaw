# T-198 · L3 offline report child (Linux)

Base `29eee54`, branch `task/T-202-workshop-timeout`, Python 3.13.5.
Test-only follow-up to the [workshop fixtures](T-198-fixtures-linux.md).
Independent review follow-up below. Review stays CLI-only.

## Reproduce from the checkout root

`python3 -B tools/test_review_timeout.py -v`

- Red `99d6830`: exit 1, 1 passed and 1 failed. Checking the size after
  `communicate()` missed a live overflow. The child wrote 1,048,577 bytes
  and paused; the runner returned `timeout` instead of `too_large`.
- Candidate `60cf8d1`: exit 0, 8 passed, 0 failed or skipped, 1.537 s.
  `git diff --check 29eee54` exited 0 on the fixture changes.

## Observations

The runner launched only this fixture with the current Python interpreter
(`-I -S -B`), an empty environment, closed input via `DEVNULL` and two pipes.
No shell, pairing, network, plugin or CLI. Each child counted four synthetic
one-byte frames (`00 01 02 03`, SHA-256
`054edec1d0211f624fed0cbca9d4f9400b0e491c43742af2c5b0abebf0c990d8`)
from a read-only file in a fresh directory under the worktree.

- A single monotonic deadline covers launch, pipe reads and exit. Tests
  originally injected 0.5 s for timeouts and 2 s otherwise, below the 30 s ceiling.
  The two silent cases saw one byte before a five-second pause, or all
  13 bytes and both EOFs before a five-second pause. Neither returned a
  report. Local cancellation after the first byte returned before expiry.
- The selector drained both streams in chunks of at most 16 KiB, counting
  stderr but discarding its contents. Exactly 1 MiB including the newline
  succeeded on stdout alone and split across streams. Exit 7 withheld the
  report at the limit and with a private diagnostic. One byte over on
  stdout, stderr or the combined streams stopped the still-live child.
- Timeout, cancellation and overflow required `-SIGKILL` and no reply.
  On every return both pipes were closed and a second `waitpid` raised
  `ChildProcessError`: no child or background reader remained to publish
  late. Each directory contained only the original input with unchanged
  bytes and ctime before cleanup. The tests verified directory removal.

## Independent review follow-up · total deadline (base `5ed9597`)

The `trickle` child flushes one space every 50 ms for 80 iterations before
its report. With a one-second deadline measured from before launch, the
test observed at least two bytes, `timeout`, `-SIGKILL` and no reply. The
child was reaped in `[1, 2)` seconds including cleanup, less than one idle
interval after the last observed progress. These checks allow coalesced
reads and do not require an exact byte count or wake-up time.

- Negative control: temporarily reset the deadline to one second after
  each stdout read. `python3 -B tools/test_review_timeout.py -v ReviewTimeout.test_progress_does_not_extend_total_deadline`
  exited 1 (one failure, 4.104 s): the sliding timer accepted the late report.
- Removed that mutation. `python3 -B tools/test_review_timeout.py -v` exited
  0 (9 passed, 0 failed or skipped, 2.642 s).

## Scope

This covers a single trusted local child. The 1 MiB pipe budget is separate
from the serialized MCP line limit; enforce that again after wrapping.
No process-tree containment, Windows, real renderer, workshop confinement,
bridge integration, Cargo or workspace gates tested. Keep activation blocked
pending boundary review. Removing these fixtures requires no runtime switch.
