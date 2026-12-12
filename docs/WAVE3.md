# Wave 3 — prototype review, export and Linux support

Started 2026-12-12. Four parallel worktrees share local development snapshot
`a728ee8`. Its parent is Wave 2a `4d6f776`. The input files are taken from
T-34 `913019f`, T-22 `046dbaa`, T-30 `a7d7d3b`, T-31 `4292d40`, L-PRE
`b76df34` and documentation `57fd9ff`. See [Linux evidence](evidence/linux-integration.md)
for the prior results and [HANDOFF](HANDOFF.md) for the Windows queue.

The snapshot is a convenience for exercising the new app while the individual
branches await integration. Use `git diff a728ee8..task/T-35` (substitute
the task ID) to isolate a builder's work. Once the prerequisite tasks are
merged and green, rebase only the commits **after** `a728ee8` onto the new
main in the owning worktree. Do not merge the setup commit or repeat the
earlier task changes. Verify the rebased diff and rerun the full gate.

## Work packets

### T-32 — independent review (SPEC §11, G-3)

The fresh reviewer owns `docs/evidence/T-32.md`. Trace the audio callback,
unsafe state sharing and retirement, plugin lifetime, save and recovery
paths, contract compliance, extension hooks, licensing and originality.
Record severity, requirement, expected and observed behavior, file and line,
responsible task and a way to verify each finding. Assign fixes to the
original builders. Review changes since the input snapshot separately.

**Review outcome:** [T-32 evidence](evidence/T-32.md), source revision
`14f9096`, reports 6 critical, 7 high and 4 medium findings. G-3 is on hold.
Track the fixes below against the actual integrated revision. A passing
original journey suite does not cover these counterexamples.

| Finding | Remediation route | Required evidence |
|---|---|---|
| RT1, RT2, RT3 | T-37 engine and DSP; T-36 host input; T-22 app fault recovery | Extreme seek, low rate and invalid ID under allocation guard; queued handover, bypass and reset with wet audio |
| PL1, PL2 | T-36 host and T-22 app | Immediate save after an edit; bypassed and restarting processors; failed restore retains original bytes |
| F1, F2 | T-38 persistence and T-22 app | Concurrent sessions, interrupted origin updates and changed media on Collect and Save |
| F4, F5 | T-35 export | Project/source path aliases rejected, original hashes intact, rendered CLAP state verified |
| L1 | `tooling/notices` | Notices generated for the final graph and bundled assets, verified in release package |

The [independent follow-up](evidence/T-32-rt-followup.md) covers T-36
`b14d507` and T-37 `f8b6583`. It predates the T-39 application changes.
The original panic inputs appear addressed. Further work covers the order
of queued seeks, transiently busy processors, application fault recovery and
the interaction of bypassed plugin edits with save and undo. PL4, F3 and
roadmap findings H1/H2 also remain open in the report.

### T-33 — visual review and focused polish (SPEC §6.5, G-4)

Owns the UI crate's presentation code and tests except the transport menu,
plus the T-33 report and captures under `docs/evidence/`. Measure contrast,
check clipping and keyboard states, and document the eight rubric items.
Capture 100% and 150% scale, the minimum and large window sizes, and J-1/J-2
interaction evidence. Keep software rendering results separate from the
144 Hz reference assessment. Record intentional changes and preserve the
existing goldens for review. The owner decides G-4.

Linux results on `task/T-33` at `e3a227b`: [rubric and screenshots](https://github.com/mojomast/rizzdaw/blob/e3a227b/docs/evidence/T-33.md)
and [35.75-second native recording](https://github.com/mojomast/rizzdaw/blob/e3a227b/docs/evidence/T-33/j1-j2.mp4).
The search hint and master status measured 6.30:1 and 5.92:1 after correction.
The [follow-up](https://github.com/mojomast/rizzdaw/blob/2838e14/docs/evidence/T-33.md)
raised device latency from 3.67:1 to 5.41:1 at both scales. It also corrected
the 220-point mixer layout and CPU/scope overlap. The integrator reran the
six live-dock tests with T-35's export menu present. Clip handles and title
clearance still need review.

### T-35 — WAV export (R-ENG-06, R-PLUG-02/04/06)

Owns `apps/rizzdaw/` except `src/audio.rs`, `apps/rizzdaw-cli/`, the UI
transport menu, and the engine offline renderer if needed. Add GUI export
options, progress and cancellation. The CLI should render saved CLAP state;
the GUI should render the current snapshot, including unsaved changes. Use
the existing CLAP lifetime rules and make unavailable plugins visible to
the user. Preserve the source and any existing output on failure or cancel.

Verify a real test-plugin gain of 0.5, float and PCM24 WAV output, fixed
settings determinism and 64/512/4096-frame agreement within 1e-6. Exercise
failure, cancellation and cleanup. Record results in `docs/evidence/T-35.md`.

### T-36 — Linux host integration (R-PLUG-01/05/06, R-IO-01..03)

Owns `rizz-plugin`, `rizz-plugin-clap`, `rizz-audio-io`, the test plugin,
`apps/rizzdaw/src/audio.rs`, `docs/linux-development.md` and the T-36 report.
Verify Linux CLAP discovery, case-sensitive paths, platform GUI negotiation,
editor close/reopen and generic-control fallback. Check device selection,
requested versus negotiated settings, loss and reconnect. Check Win32 editor
and WASAPI behavior on Windows. Hardware observations must be identified
separately from simulated device tests.

## Integration checks

See [Wave 3 Linux verification](evidence/wave3-linux.md) for the exact
export and host inputs and the first combined journey results. For T-39 and
T-40, use `21e6632` instead of `a728ee8` as the excluded base when reviewing
and rebasing. That snapshot includes T-35 and T-36, which must land first.
For T-41 and T-43 exclude `8c5bd29` (T-39, T-38 and T-40), and for T-42
exclude `e49d6f3` (T-39 and T-37). These bases are single-parent test inputs.

The preview packaging recipe at `tooling/notices` (`378a989`) uses cargo-about
0.9.3 and the bundled font and icon license texts. Its Linux `-Offline
-NoticesOnly` output included all 298 external normal dependencies reported
by `cargo tree` for the two applications and all three asset notices. Rebuild
against the final lock, inspect the packaged binaries and notices on each
target, and check source obligations before closing L1.

1. Review each SPEC §10.5 handoff and its own diff. Keep frozen contract
   changes subject to the CR procedure. Prioritize any data-loss or real-time
   safety findings before evaluating new capabilities.
2. Test export against the updated host, including unavailable plugins and
   live session shutdown. Run the 14 standalone journey tests with `--features gui`
   and compare the updated shell to the prior Linux captures.
3. Verify the full Windows gate before every merge and on `main` afterward.
   Rerun the performance protocol on the reference machine before claiming
   the budgets. G-3, G-4 and G-5 require their respective evidence and approvals.
