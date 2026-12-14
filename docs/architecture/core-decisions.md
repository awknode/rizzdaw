# Core architecture decisions

## ADR 01 · Reconcile before optimizing

The published Windows 0.7.1 source and cumulative Linux 0.8.3 workflow have a common VST3 ancestor but neither contains the other. Preserve both histories in a development-only merge, retain the Windows lockfile and timing-sensitive host fixes, and use the resulting `8732795` as the unchanged comparison source. Capture old audio in its own checkout. Compare on identical inputs and report machine differences. Do not infer native Windows results from Linux.

## ADR 02 · Keep the reference executable

Continue to use the existing single-claim `RenderPlan`, ordered mix, resident PCM and collector by default. [PortAudio's callback guidance](https://www.portaudio.com/docs/v19-doxydocs/writing_a_callback.html) excludes unbounded work and blocking. Rust's [Arc](https://doc.rust-lang.org/std/sync/struct.Arc.html) runs the payload destructor on the last strong release: atomic refcounts alone cannot guarantee safe audio-thread retirement. Model exclusive outstanding work before introducing workers. A timeout cannot reclaim DSP state. R-RT-02 and R-MEDIA-01 changes require separate review. Keep unapproved experiments isolated.

Before measurements use the [Q2 promotion criteria](../parallel-core/verification.md): at least five alternating release pairs after warm-up; median paired p99 gain ≥15% for the intended wide case, regression ≤5% on small/deep cases, no new misses and verified parity. High noise means inconclusive. Device criteria are independent. Q3 requires an observed cross-host difference and an owner decision.
