# Parallel core development plan

**Proposed work, not a release or an amendment to the [specification](../SPEC.md).** Start by making more plugins playable, finding active clips cheaply and letting a musician audition a measured edit. Keep one project model, one plan compiler and one playback/export path. Introduce new concurrency behind opt-in controls only after measuring the serial path.

## Start here, coordinator

1. Read [AGENTS.md](../../AGENTS.md), SPEC §§0.2, 2–4, 10 and [status](../STATUS.md). Use fresh builder and reviewer contexts with repository material and public documentation only. This plan contains original engineering requirements. No external workstation source, identifiers, behavior snapshots or assets are needed.
2. Fetch remote history. Check open PRs, current task owners and **unmerged work** before dispatch. Pin one buildable integration SHA, record it beside each assignment and share this directory read-only if the planning PR is still open. Re-evaluate completed features by behavior. If a task is taken, give its owner the missing tests or assign a separate fixture. Do not open duplicate implementations.
3. Run the baseline checks in [verification](verification.md) concurrently with the first independent tasks. Preserve the current integration/release sequence. Do not merge, publish or change settings as part of planning. The existing repository owner controls release decisions.
4. Read [dispatch.json](dispatch.json). For each entry open its packet and find the heading starting with its ID. The scope is a scheduling label, not a path grant. Dispatch a card only when its inputs are accepted on the chosen base. One writer per active card and per file. Refill free slots immediately. Use the packet in the linked file under its ID. A card may prepare independent tests against a local fake while its prerequisite is pending. Do not integrate stubs.
5. Each builder starts from a dedicated worktree, commits an isolated red test and then the minimum passing slice. The integrator supplies parent module declarations, private test adapters, dispatch arms and approved contract changes in small commits **before** builders need them. Each builder runs the real checks before handoff. Integration reruns affected checks on the combined tree. If the base moves, invalidate only evidence affected by the diff and repeat the final gate on the actual candidate.

## Avoid repeating the production series

At research time [main 87da6e9](https://github.com/mojomast/rizzdaw/commit/87da6e94bf246d8e5ff5f61d02a2d9e7199bbaee) is the Windows 0.7.1 line. The following are cumulative preview tips, not evidence of a Windows release. The last tip was 28 commits ahead and 11 behind main. See the [Windows integration handoff](https://github.com/mojomast/rizzdaw/blob/7c30ea7dfc82c018089f2a7e16f2ac80af53e074/docs/handoff/production-windows.md), [Linux results](https://github.com/mojomast/rizzdaw/blob/7c30ea7dfc82c018089f2a7e16f2ac80af53e074/docs/evidence/T-178-linux.md) and [plugin timing contract](https://github.com/mojomast/rizzdaw/blob/d5b9afc591cad45013a6962969ac00f4341c4fa1/docs/plugin-sync.md).

| Branch under `preview/` | Inspected tip | Preserve and retest |
|---|---|---|
| `0.7.2-sync` | `d5b9afc` | T-171 native transport for both formats, loop and stop-fade splitting |
| `0.8.0-flow` | `855e13a` | T-172/173/177/178 automation, editing, browser, quarantine and printing |
| `0.8.1-stretch` | `e8839da` | T-174 offline transforms, overlap correction |
| `0.8.2-groove` | `0e1bdab` | T-175 note timing and velocity edits |
| `0.8.3-rack` | `7c30ea7` | T-176 layered processing, macros, presets and integrated handoff |

```sh
git fetch origin
git rev-parse origin/main origin/preview/0.8.3-rack
git log --left-right --oneline origin/main...origin/preview/0.8.3-rack
git diff --name-only origin/main...origin/preview/0.8.3-rack
git merge-base --is-ancestor d5b9afc origin/main
```

A missing ref requires a branch inventory refresh. Exit 1 on the ancestry check can also mean a squash. Inspect code and tests. Use the existing integrator's chosen milestone **once**, retaining Windows fixes, root decisions and CR-005. Never reapply the T-170 patch to main. If no combined build exists, start isolated work on main now. Defer overlapping wiring to the owner of the combined tree and check the Windows handoff there. Do not silently import later previews to satisfy a task.

## Dispatch board

The following rows show preferred order. P2 and P3 are independent after P1. Cross-lane dependencies are in the manifest. The first six builders can work simultaneously with one coordinating integrator. On a smaller pool take P, I, Q first, then A, L, H. Long-running hardware measurements use a quiet machine separate from compiler load. Parallelize the code, stagger full gate runs on memory-constrained hosts.

| Lane | First dispatch | Continue when ready | Deliverable |
|---|---|---|---|
| [P · plugin layouts](plugins.md) | P1 | P2, P3, P4, P5 | More usable plugins with honest routing guarantees |
| [I · timeline and workers](engine.md) | I1 | I2, I3, I4 | Faster sparse timelines, opt-in parallel DSP |
| [Q · evidence](verification.md) | Q1 | Q2, Q3 | Reproducible comparisons and regression decisions |
| [A · edit proposals](agent.md) | A1 | A2, A3 | One shared edit with local review and undo |
| [L · musical feedback](agent.md) | L1 | L2, L3 | Range review and actionable mix evidence |
| [H · devices](verification.md) | H1 | H2 | Measured latency and capability reporting |
| [M · media](engine.md) | M1 as soon as a slot frees | M2, M3 | Bounded long-recording playback and export |

**Fast path.** Start M1 or split P2/P3 across freed slots as soon as practical. P2 and P3 have separate write sets. Q1 enables comparison of every path. First ship candidates are I1, P2 after the P4 cache check, and L1/L2 with CLI access, each independently revertible. No worker pool, hardware purchase or live editing dependency for these. Next prove A3 + L3 on one real song. Delay default-on streaming or workers until their own evidence is green. P5 and Q3 are conditional extensions, not blockers for earlier slices.

## Ownership and integration

- **Integrator only:** workspace/root files, dependencies and locks, `scripts/`, public `rizz-core` contracts, module roots, shared app/CLI dispatch, shared protocol types and migration registration. Follow [change records](../changes/README.md). A proposed card ID is local to this plan. Reserve official task numbers at dispatch. Use `docs/changes/CR-draft-<TASK-ID>.md` for changes including RT fallback, media residency or wire behavior beyond the spec. Record decision, compatibility, owner and tests. No assumption of approval.
- **Engine integration queue:** one designated integrator edits `crates/rizz-engine/src/{plan,engine,render,rt,adapters,lib}.rs`. Suggested wiring order I1 → M2 → I3 → I4, skipping optional features that are not ready. Keep a serial resident build working after each commit. Give a builder an exclusive file lease only on explicit transfer. Keep each integration change in the corresponding card review. Never run independent patch generators against these files.
- **Desktop and bridge queue:** one writer connects CLI dispatch, controller rebuilds, link protocol, Python scripts and UI registrations. Add A3 and L3 as separate changes with separate switches. Fresh reviewers check RT ownership, untrusted inputs, undo, missing media and plugin lifecycle. Reviewers report findings, builders fix them.
- **Readiness:** record card, base, prerequisite commits, writer, paths, review SHA, evidence and state outside the shared source file. `ready → active → review → accepted` or `blocked` with reason. On conflict, release the slot to an independent card. A partial or blocked card cannot satisfy a dependency. Record equivalent existing work with proof. Use `dispatch.json` as static planning data, not a concurrent task database.

## Copy to a fresh builder

Prepend the standard instruction in SPEC §10.2 verbatim. Supply a concrete task number, card ID, base SHA, read-only packet path and worktree path.

> Read the assigned packet, its prerequisite evidence and verification.md. State the observable failure and your exclusive files. Check current code before editing. Build the smallest passing slice with original fixtures, preserve old readers and operations, and keep any new runtime path opt-in. Stop only the affected integration if a contract is missing. Send the integrator the requested signature, fixture and reason, then finish independent tests. Do not change another card's files, approve your own change, merge or publish. Finish using SPEC §10.5 with exact commands, result counts, commit, evidence paths, untested environments and revert switch.

Use `git worktree add -b task/<assigned-id> ../rizzdaw-wt/<assigned-id> <base-sha>` with substituted values. Give each checkout its own target directory and disposable profile. The [verification packet](verification.md) defines the final integrated scenario and reporting rules.
