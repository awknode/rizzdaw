# Core architecture decisions

## ADR 01 · Reconcile before optimizing

The published Windows 0.7.1 source and cumulative Linux 0.8.3 workflow have a common VST3 ancestor but neither contains the other. Preserve both histories in a development-only merge, retain the Windows lockfile and timing-sensitive host fixes, and use the resulting `8732795` as the unchanged comparison source. Capture old audio in its own checkout. Compare on identical inputs and report machine differences. Do not infer native Windows results from Linux.

## ADR 02 · Keep the reference executable

Continue to use the existing single-claim `RenderPlan`, ordered mix, resident PCM and collector by default. [PortAudio's callback guidance](https://www.portaudio.com/docs/v19-doxydocs/writing_a_callback.html) excludes unbounded work and blocking. Rust's [Arc](https://doc.rust-lang.org/std/sync/struct.Arc.html) runs the payload destructor on the last strong release: atomic refcounts alone cannot guarantee safe audio-thread retirement. Model exclusive outstanding work before introducing workers. A timeout cannot reclaim DSP state. R-RT-02 and R-MEDIA-01 changes require separate review. Keep unapproved experiments isolated.

Before measurements use the [Q2 promotion criteria](../parallel-core/verification.md) with the [reviewed measurement rules](../evidence/T-188-linux.md): at least six balanced alternating release pairs after warm-up and 1,024 measured segments per run; median paired p99 gain ≥15% for the intended wide case, regression ≤5% on small/deep cases, no new misses or xruns in any pair and verified parity. High noise means inconclusive. Device criteria are independent. Q3 requires an observed cross-host difference and an owner decision.

## ADR 03 · Session edit identity

`DocumentController` can restore exactly the original `Arc` after undo. Neither pointer equality, persisted UUID, undo depth nor the file recipe digest detects that intervening edit. Use an opaque, process-local integer assigned when creating the controller and at `after_document_change`, including undo and redo. Allocate distinct stamps to divergent drafts; copying a controller preserves its last stamp until an edit. Treat open gestures and counter exhaustion as unavailable. Pair this value with the existing session epoch and pairing identity. Compare for equality, never adjacency. No project format change and no audio-thread access.

The design borrows the strong-precondition rule from [RFC 9110 §13.1.1](https://www.rfc-editor.org/rfc/rfc9110#section-13.1.1). The counter provides uniqueness only; [Relaxed ordering](https://doc.rust-lang.org/std/sync/atomic/enum.Ordering.html) does not publish the document. Keep all validation and mutation on the owning UI thread. Following the [MCP tools guidance](https://modelcontextprotocol.io/specification/2025-06-18/server/tools), a new capability must require a separate local decision. Neither a valid revision nor the existing transport switch can grant edit permission.

## ADR 04 · Validate the native checkout at each transition

After integrating Windows 0.8.3, keep [CR-006](../changes/CR-006.md) as the
VST3 default. Before giving a plugin project state, check that its class
uniquely identifies a current module and its negotiated role matches the
slot. Check physical bus widths, roles and count again after activation.
During processing, observe the suspension latch before entering the plugin
and before consuming the result. An invalidated parameter map requires fresh
instantiation: queued edits could otherwise change a different control.

Use [CR-012](../changes/CR-012.md) only by explicit selection. Require a
requested rescan for policy changes; retain failure and retry records when a
CLI search covers only part of the desktop's paths. See [cache migration](../evidence/T-202-cache-guard-linux.md)
and [native regression fixtures](../evidence/T-202-vst3-reconcile-linux.md).

## ADR 05 · Reserve playback demand before prefetch

An eight-track case lost 960 frames when early tracks pinned speculative
pages first. Cover all spans of the next configured block, including a loop
wrap, before filling lookahead. Two pages are a prefetch target; a larger
block still needs all its frames. Prime fails if capacity is insufficient.
On a live miss the callback counts and zeros the missing region and continues
mixing other sources. Only the worker reads, validates and retires pages.
Keep [verified pages](../changes/CR-008.md) opt-in and verify [the bounded
demand cases](../evidence/T-202-demand-linux.md) against resident playback.

## ADR 06 · Publish only complete offline results

The offline driver must surface missing media, processing faults and late
restart notifications. On retry, start again from the immutable document
with fresh native instances and pinned scan provenance. Rewinding the WAV
alone retains the previous pass's final automation values. Limit the job to
three attempts and publish only after the retirement check. The verified
resident fallback uses a bounded snapshot so the decoded bytes match the
bytes hashed. See [restart evidence](../evidence/T-202-restart-linux.md)
and [fallback limits](../evidence/T-202-export-review-linux.md).

For a stretch print, a worker owns the unpublished WAV until the UI checks
the original clip, tempo, media binding generation and reader invalidation
latch and commits one undoable edit. Cancellation releases the worker's
publication wait even if another media batch blocks UI polling. Keep worker
slots charged through termination across project resets.
