# V13 · paired clock audit (experimental)

Release archives, 20 separate 600-call trials per workload, 48 kHz, 480
frames, unchanged elapsed deadline ≥10 ms. Run `python3 -B
docs/handoff/audit_v13_pairs.py <measure.log> --expected-sha256 <digest>`.

| Input | Measurement SHA-256 |
|---|---|
| `3f1eaaee78f6d6c2df939d1ecf2e1db92ba27627` | `a58e5203ebcdba790582be92933b8bd1e0fede5e26c45a5b7e27895c46d61a4c` |
| `db5515327c3d818f2fe068a5d925365bdf1f3ba9` | `5a5f4e57982b3a2426257e2ac1c25be7f6b33ed923b9495ea95c4c179f57639b` |

| Workload | Late / 12,000 | Also ≥10 ms CPU | Late with <7 ms CPU | Elapsed − CPU ≥10 ms | Total elapsed over budget (ms) |
|---|---:|---:|---:|---:|---:|
| Reference Heavy | 126 | 7 | 107 | 11 | 323.509028 |
| Reference Dry | 8 | 0 | 6 | 0 | 11.794072 |
| RMS experiment Heavy | 168 | 33 | 105 | 15 | 403.108750 |
| RMS experiment Dry | 20 | 0 | 19 | 7 | 61.239049 |

J1 had zero misses in both. Diagnostic columns overlap. The elapsed excess
is a sum over individual calls, not a device dropout duration. Seven ms is a
diagnostic cut only. In the reference, 107 of 126 late Heavy calls used less
than 70% of a period on-thread. In 11 calls the gap itself reached a full
period. Faster DSP alone cannot rescue those calls if that gap persists.
The gap does not establish scheduling, contention or any particular cause.
Keep the RMS experiment out. Obtain context-switch and preemption evidence
outside the callback alongside the next comparable physical release run;
preserve the timing-only control and the original threshold.

These are paired diagnostics, distinct from the original pooled Linux
reference **142/12,000**. The separate external Windows desktop, Windows VM
and Linux VM results still need raw log identity, workload and ordering
checks. Do not pool across machines or relabel these results as acceptance.
