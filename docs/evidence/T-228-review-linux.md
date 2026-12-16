# T-228 · B3 independent Astra review · Linux

**Request changes — incompatible key history can trigger a closed Gate.** Reviewed `95add37..de52e66` statically against B3, routing-v2 and the RT checklist.

## Finding (medium)

`crates/rizz-engine/src/render.rs:523–535` gates delay transfer on the route identity but swaps the processor even on a source or tap change. `crates/rizz-dsp/src/key.rs` keeps `KeyFilter.state` inside that processor. `select` does not clear it when external + HP remains enabled. Thus a different, completely silent key can open a closed Gate. This is a detector transient, not direct audio summation or the expected release of an open envelope.

Regression recipe: at 48 kHz, use a steady pad, external Gate, HP enabled at 80 Hz, threshold −42 dB. Feed a muted pre-fader unity DC key for several seconds until the filter settles and Gate closes. Swap to a different silent pre-fader source with the same device ID. The retained state is near 1; the first silent sample gives a linked peak of 0.99479, above threshold for about 9.61 ms before even counting hold. A fresh silent input gives zero. The Compressor shares the filter. Seek/stop clears edge delays in `engine.rs:648–662`, not this memory. Bypass also freezes the processor while edge delays advance.

Clear incompatible detector history on rebind and define transport reset behavior; preserve compatible edits. Add a guarded silent-rebind test and compare with a same-route swap. Verify bypass/re-enable with nonzero PDC as well; the existing swap tests exercise compatible routes, not those transitions.

## Independent checks

- `git diff --check 95add37..de52e66` → exit 0, no diagnostics.
- `python3 -B -` with the following stdin (analytical check, not Rust execution) → exit 0. The one-pole response is −3.0103 dB at all three cutoffs. At 500 Hz cutoff it gives −33.9842 dB at 10 Hz and −0.2606 dB at 2 kHz. The last line per cutoff models the retained-state transient above.

```python
import math
for fc in (20,80,500):
 g=math.tan(math.pi*fc/48000); pole=(1-g)/(1+g)
 for f in (10,fc,2000):
  w=math.tan(math.pi*f/48000); print(fc,f,round(20*math.log10(w/math.hypot(g,w)),4))
 print('DC to silent key peak, ms above -42',1/(1+g),math.log(10**(-42/20)*(1+g))/math.log(pole)/48)
```

## Other review results

- Detector only: both devices multiply main audio by gain. HP is off by default, per channel before linking, with smoothed cutoff. Internal or absent key uses main. The noise correlation test is backed by exact zero checks on the unused channel. Master scratch is cleared before summation.
- `connect` uses graph predecessors and aligns to the later input per insert before automation and intrinsic latency. Delay lines and shared pre planes are charged at compile time. Both histories advance before bypass; the wet callback receives the whole span, and automated samples borrow matching one-frame slices. No new callback allocation, lock, I/O or unbounded indexing identified under compiled graph and block bounds. Compatible delay swaps check stable identities, tap and length. Worker fixtures explicitly reject keys.
- Session removal and cross-owner move stage unbinding on a controller clone, validate before publication and group undo; failed edits discard the clone. Same-owner reorder preserves the key. Card controls use shared descriptors and help. Check fourth-row Compressor visibility at compact dock heights on native UI. Legacy `check_mix_removal` still reads v1 on every track; track removal with v2 present needs later routing UI integration, separate from insert removal.
- Inspected lead log `/tmp/opencode/nl1-8894eaf/b3-e128b29.log`: routing 11, routing_keys 3, routing_sends 3, routing_time 4, rt_safety 19, transport 10 and engine unit 73 passed, two diagnostic tests ignored. Builder reports 136 DSP passes. These are not my runs. App tests queued per packet; no Cargo, native UI, listening or performance checks by reviewer.

I did not access forbidden sources (§0.2).

## Re-review · `54fa144..b33dc68`

**Approve on static review.** The previous stale HP finding is resolved. The audible handover checks device compatibility, owner and source IDs, tap and both delay lengths. A compatible swap carries both lines and the running detector. Re-enable carries pending audio but resets the built-in. Binding changes or incompatible edges leave new lines fresh and reset the transferred processor. Seek and completed stop set `reset_mix`; before the next processing chunk it clears both lines and resets bound built-ins. This resets the full dynamics state, including envelopes, not only HP. Gate uses fixed state; Compressor fills existing RMS storage. No new RT allocation found.

Both new tests guard rendering across swaps and check the unused output. The first verifies actual onset, settling, compatible carry and silent rebind. The second distinguishes stale onset from lost delayed input after bypass. Independent timing check: `python3 -B -c 'from math import exp; print(64-32, [0.25*(1-exp(-i/96)) for i in (1,481)])'` → frame 32, approximate pad levels 0.00259 and 0.24833 ignoring the tiny closed floor, consistent with the assertions. `git diff --check 54fa144..b33dc68` → exit 0. Transport reset and latency mismatch were reviewed statically; the two new tests do not directly exercise those branches. No builds or Rust tests run by reviewer; lead owns pending results.
