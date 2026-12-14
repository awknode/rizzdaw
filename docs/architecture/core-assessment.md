# Core upgrade · before and after

**Linux candidate through `74427c5`**, compared with the original `8732795` baseline.
The Windows 0.8.3 release through `eb6a407` is part of the candidate history.
In particular, the shipping VST3 bus expansion belongs to Windows. See the
[packet ledger](core-upgrade-status.md) for ownership and the [Windows test
queue](../handoff/core-windows.md) for work that needs a native host.

## What a musician can exercise

| Task | Starting point | Candidate evidence and limits |
|---|---|---|
| Load a plugin with auxiliary buses | A stereo-only adapter could reject a usable stereo main. | Retains the Windows CR-006 default. Explicit main-only mode adds bounded layouts and reports unsupported roles. The [Night Market Key test](../evidence/T-202-plugin-journey-linux.md) measures half gain with seven frames of latency, then preserves the unavailable module's original state on save. Auxiliary buses stay inactive. |
| Automate and print a track | Automated freeze existed, with no combined proof for an optional input and loop wrap. | The [Glass canopy test](../evidence/T-202-loop-journey-linux.md) checks two loop wraps before and after thaw. The printed gain step lands at frame 24,032. All 2,688,000 stereo frames agree with the dry-media calculation within 1e−6. |
| Reopen and edit long audio | The project needed complete decoded buffers, including for a short native trim. | Opt-in verified WAV pages provide immutable ranges, preserve padding through reversal and support cancellable print. A changed binding rejects publication. A verified resident fallback charges snapshot bytes against the desktop budget. See [M2 desktop](../evidence/T-202-desktop-pages-linux.md) and [M3](../evidence/T-197-linux.md). |
| Export with limited memory | Resident PCM was the sole mode. | Four paged and four resident [Night Market renders](../evidence/T-202-media-journey-linux.md) of bars 1–5 are byte-identical at 480 and 512 frames. Both paths reject corrupted media. Persistent native processing failure ends without a WAV; retry starts from the saved state. |
| Evaluate a proposed level change | A saved-file edit could be previewed as data. Its effect on the unsaved mix required separate work. | Native `review` measures a revision-bound range. The test-only [desktop journey](../evidence/T-195-journey-linux.md) exercises rejection, staleness even after undo, audition, acceptance, replay, one undo step and reopening the edit. External-plugin projects refuse native review before module loading. |

On the saved song, changing Glass tide from −2 to −3 dB reduced independent
dry RMS by 1 dB and full-mix RMS by 0.105048 dB over [bars 2–4](../evidence/T-202-musical-linux.md).
The desktop test used a different, unsaved master setting and the first bar.
Its untrimmed result changed from −27.53121 to −27.91990 LUFS. A monitor
trim of −0.38869 dB on the original still left a −53.55126 dBFS residual.
The measurements establish a signal change. Listener preference remains open.

## What the measurements justify

* **Search:** In the [I1 release probe](../evidence/T-180-linux.md), sparse
  10,000-clip queries checked 16 clips instead of 10,000. Median query p99
  fell from 43,652 to 220 ns using 39,968 bytes of nodes. The dense case
  retained a direct scan. These numbers cover lookup only.
* **Memory:** At 256,000 and 2,560,000 stereo frames the [M2 probe](../evidence/T-194-linux.md)
  held the same 524,288 bytes of PCM. Process high-water after export was
  5,916 and 6,156 KiB; descriptor storage increased with duration. The test
  manually serviced the worker between callbacks. Late demand and replacement
  fixes require fresh timing before a rollout.
* **Scheduling:** The [early I3 model](../evidence/T-196-linux.md) had 79
  serial versus 124 worker misses at width 64. Subsequent correctness fixes
  invalidate those timings for promotion. The [Q2 rules](../evidence/T-188-linux.md)
  require balanced paired runs, worst-pair reporting and zero added misses.
  Live processing remains serial. No worker operates on the active graph.
* **Throughput and hardware:** The [baseline](../evidence/T-202-linux.md#r-perf-01-baseline)
  achieved 2.152× median on a contended VM against the 8× target. A quiet
  paired comparison, physical 48 kHz/256 soak, device recovery and loopback
  latency are outstanding. A null-device result cannot qualify a physical host.

## Deployment boundaries

Use the default resident path by leaving `RIZZ_PAGED_PLAYBACK` and
`RIZZ_PAGED_EXPORT` unset. `RIZZ_MAIN_ONLY=1` selects the experimental
adapters; `0` requests strict rollback. Unset it to restore the released
VST3 policy and strict CLAP. Restart and rescan after changing policies.
Selection, proposal and receipt tools in the production MCP bridge remain
gated on [authenticated pairing](../changes/CR-draft-T-195.md). Workshop
review also needs end-to-end confinement and revocation. No change to the
project format is needed to return to the default paths.
