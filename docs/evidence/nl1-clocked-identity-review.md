# X9 `ebe79f9` · hold clocked meter identity

Review against `0d4c223`. Squash and Crush observers are collected by
`DeviceSlot::id`. Pump and Auto Filter observers currently have only an
effect kind at creation. `Factory::bind` in `apps/rizzdaw/src/audio/bass.rs`
assumes `RenderPlan::track_ids()` has the same order as construction.

That is not guaranteed. `plan.rs` creates track devices at the first
`graph.routes` pass, then calls `modulators::inserts::schedule`, which can
swap tracks, routes and RT state for follower dependencies. Only afterwards
does the plan expose its final track order. Two Auto Filters in swapped
tracks look identical to the kind-sequence check; live readings can be
assigned to the wrong card. Mixed kinds can suppress valid readings. The
master chain reorder fixture does not exercise this path.

Required correction after the current plan lease: pass the slot at creation
using a backward-compatible worker factory hook, bind the returned tap by
stable device ID and retain old taps only for truly carried instances.
Regression: two equal-kind clocked devices with different settings and a
follower that forces reverse render order. Exercise fresh and carried plans.
Keep the old factory path and RT allocation guards intact.

Static review only. The earlier panels run did not compile the UI. This
finding is about observer identity; no audio corruption was demonstrated.
I did not access forbidden sources (§0.2).
