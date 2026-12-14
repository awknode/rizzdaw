# T-194 · engine M2 (Linux)

Base `20a7ff4`, including M1 `125de35`, under [CR-008](../changes/CR-008.md).

## Research and failure

The existing provider can supply only a complete, plan-lifetime planar slice.
Skipping a temporarily unavailable clip would unmask the previous layer, and
the current infallible offline driver could export the resulting hole. The
new tests require the real `scan` reader, a distinct paged provider result,
an intentionally stalled live worker and a fallible export path.

- M1 `stream/pool.rs`: `request` can touch filesystem metadata even for a
  ready page. A `Lease` pins pool storage until dropped. Only `stereo()`
  and borrowed slices belong in the source loop. Use one manual reader
  (`step`, then `poll`) off RT so there is no channel wait in processing.
- [rtrb 0.4.1](https://docs.rs/rtrb/0.4.1/rtrb/) crate docs and pinned
  source: fixed-capacity wait-free SPSC; `push` returns ownership on full.
  Keep a return slot, never discard a failed push containing leases. Bound
  drains by the initial `slots()` snapshot. See also the public [callback
  guidance](https://www.portaudio.com/docs/v19-doxydocs/writing_a_callback.html).
- Engine `Transport::run` wraps only from before loop end. Worker windows
  must include source offsets and the wrapped head. Keep `render_clips`'s
  document pairing and authoritative overwrite order even on starvation.
