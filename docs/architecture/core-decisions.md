# Core architecture decisions

## ADR 01 · Reconcile before optimizing

The published Windows 0.7.1 source and cumulative Linux 0.8.3 workflow have a common VST3 ancestor but neither contains the other. Preserve both histories in a development-only merge, retain the Windows lockfile and timing-sensitive host fixes, and use the resulting `8732795` as the unchanged comparison source. Capture old audio in its own checkout. Compare on identical inputs and report machine differences. Do not infer native Windows results from Linux.

## ADR 02 · Keep the reference executable

Continue to use the existing single-claim `RenderPlan`, ordered mix, resident PCM and collector by default. [PortAudio's callback guidance](https://www.portaudio.com/docs/v19-doxydocs/writing_a_callback.html) excludes unbounded work and blocking. Rust's [Arc](https://doc.rust-lang.org/std/sync/struct.Arc.html) runs the payload destructor on the last strong release: atomic refcounts alone cannot guarantee safe audio-thread retirement. Model exclusive outstanding work before introducing workers. A timeout cannot reclaim DSP state. R-RT-02 and R-MEDIA-01 changes require separate review. Keep unapproved experiments isolated.

Before measurements use the [Q2 promotion criteria](../parallel-core/verification.md): at least five alternating release pairs after warm-up; median paired p99 gain ≥15% for the intended wide case, regression ≤5% on small/deep cases, no new misses and verified parity. High noise means inconclusive. Device criteria are independent. Q3 requires an observed cross-host difference and an owner decision.

## ADR 03 · Session edit identity

`DocumentController` can restore exactly the original `Arc` after undo. Neither pointer equality, persisted UUID, undo depth nor the file recipe digest detects that intervening edit. Use an opaque, process-local integer assigned when creating the controller and at `after_document_change`, including undo and redo. Allocate distinct stamps to divergent drafts; copying a controller preserves its last stamp until an edit. Treat open gestures and counter exhaustion as unavailable. Pair this value with the existing session epoch and pairing identity. Compare for equality, never adjacency. No project format change and no audio-thread access.

The design borrows the strong-precondition rule from [RFC 9110 §13.1.1](https://www.rfc-editor.org/rfc/rfc9110#section-13.1.1). The counter provides uniqueness only; [Relaxed ordering](https://doc.rust-lang.org/std/sync/atomic/enum.Ordering.html) does not publish the document. Keep all validation and mutation on the owning UI thread. Following the [MCP tools guidance](https://modelcontextprotocol.io/specification/2025-06-18/server/tools), a new capability must require a separate local decision. Neither a valid revision nor the existing transport switch can grant edit permission.
