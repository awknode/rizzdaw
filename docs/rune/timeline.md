# R-04 · Timeline viewport and waveform queries

[`timeline.rs`](../../experimental/rune/src/timeline.rs) is the UI-side geometry
for the Rune experiment. Its only dependency is `std`. Keep the index next to
the immutable project snapshot; rebuild on track order or clip geometry changes,
reuse across frames, selection, transport, pan and zoom. Never build it on the
audio thread. Snapshot indices are only valid against that snapshot.

## Scene input

Example adapter for `doc: &rizz_core::Document` (illustrative, not compiled by
the standalone tests):

```rust
use timeline::{ClipIndex, ClipSpan, Grid, Viewport};

let index = ClipIndex::new(doc.tracks().iter().enumerate().flat_map(|(track, t)| {
    t.clips().iter().enumerate().map(move |(clip, c)| ClipSpan {
        track, clip, start: c.start().get(), end: c.end().get(),
    })
}));
let mut view = Viewport {
    width: 1280.0, height: 720.0, left_tick: 0.0, px_per_tick: 0.05,
    scroll_y: 0.0, track_height: 72.0,
};
view.zoom_at(320.0, 1.25, 120.0, 48_000);
let seek_tick = Grid::Beat.snap(view.tick_at(320.0));
let visited = index.visible(&view, |rect| {
    let clip = &doc.tracks()[rect.span.track].clips()[rect.span.clip];
    // Paint the cropped rect.x0/y0..rect.x1/y1, using clip's name/color.
});
```

- Use **lane-local logical points** throughout. Subtract header/ruler origins
  before `index.hit(&view, x, y)`; use `view.x_at(tick)` for playhead and
  `view.y_at(row)` for aligned headers. Intersect `visible_tracks()` with the
  document length. Use finite coordinates, positive zoom and a uniform
  track height (host clamps to 32–240 points). Empty viewports yield no clips.
  Apply positions in `f64` before converting local coordinates to `f32`.
- `Grid::{Bar,Beat,Sixteenth,Off}.snap(tick)` rounds half away from zero at
  3840/960/240/1 ticks. For drag, subtract the grab offset before snapping;
  use `Off` for Alt and clamp edits at project zero. `grid_ticks(min_spacing)`
  thins ruler lines independently. `zoom_at` takes a factor and engine rate,
  preserves the tick under x until clamped at zero, and enforces the §6.4
  horizontal limits. The host handles easing and gesture undo.
- `query(track_range, tick_range, callback)` and `visible(&view, callback)`
  use half-open intervals. They return **subtrees examined**, not emitted clip
  counts. `hit` returns the last matching span. Same-track spans are painted
  by ascending start then stable input order, preserving equal-start overlaps.
  Resolve actual IDs from the snapshot before emitting an edit.
- Like `crates/rizz-engine/src/clip_index.rs`, pruning uses conservative interval
  bounds and exact overlap checks. This separate index uses ticks and display
  rows, not the private sample schedule. A stable sort and linear midpoint
  build produce one flat array. Traversal uses logarithmic stack depth, no
  per-query heap allocation. Disjoint subtrees are skipped in both axes;
  worst case is linear. There is no occlusion elimination: avoid drawing
  thousands of stacked waveforms when clips fully cover one another.

## Waveform source

Use the **native** sample rate, offset and exact media length. For a visible
`rect`, a `rizz_media` peak pyramid `peaks`, and device pixels per point `scale`:

```rust
let wave = timeline::Waveform {
    source_offset: clip.source_offset().get() as u64,
    frames: media_frames,
    frames_per_tick: timeline::frames_per_tick(bpm, native_rate),
};
let level = peaks.level_for_samples_per_pixel(wave.frames_per_pixel(&view, scale));
if let Some(l) = peaks.level(level) {
    wave.columns(&view, rect, scale, l.samples_per_pair(),
        |bin| l.min_max(channel, bin),
        |x, low, high| columns.push((x, low, high)));
}
```

`x` is a **local device pixel**; divide by `scale` to get points. The callback
receives raw amplitudes before gain/fades. Clip first and last pixel strips to
the visible rectangle. Compute the vertical waveform center from the **full**
lane before scissoring. The absolute mapping uses the unclipped start, avoiding
a restart at zero when panning. Each column folds all intersecting bins; bad or
absent pairs are skipped. Work scales with visible columns plus bins touched.

`crates/rizz-media/src/peaks.rs` starts at 64 frames/pair and stops at ≤1024
pairs. Disk-loaded `frames()` can include padding. `crates/rizz-ui/src/model/peaks.rs`
starts at 16, with flat atlas offsets. Pass the actual level width, not a
hardcoded base or a guessed width for repeated levels. Coarse bins can include
off-edge transients. For precise detail use width 1 and `(sample, sample)` from
already decoded data when zoomed in. Raw scans at overview zoom are expensive.
The mapping is linear at fixed tempo; split at rate changes for non-linear time.

## Rune rendering handoff

Source inspection at `be41145` in `/tmp/opencode/rune-src`:

1. `crates/rune/src/el.rs`: `canvas_with` supplies `[width, height]` and scale;
   `canvas_with_live` also recycles a cleared `Shape` on resize/scale or
   `LiveRev::bump`. Batch visible geometry into one lane canvas. Keep overlays
   such as the playhead separate so transport need not regenerate peaks.
2. `crates/rune/src/el/shader.rs`: `El::shader` isolates an element subtree and
   runs a fragment shader via `RuneShaderIn`, with 64 user floats and four
   auxiliary textures. The production `widgets/waveform/waveform.wgsl` uses
   its own vertex stage and storage bindings; it cannot be passed directly
   to this API.
3. For custom instancing, `crates/rune/src/{el/effect.rs,compose.rs}` provides
   `effect(mark)` and `App::compositor`. In `Compositor::render`, prepare UI,
   then use `f.ui.draw_with` to draw at the marked slot in painter order inside
   the supplied render pass. Use `rune::wgpu`, `EffectSite` scale, target size,
   origin, format and scissor (including isolated layers). Cache buffers per
   device key and slot, pipeline per compatible format; invalidate on device
   change. Use one slot per timeline, not per peak. `crates/rune-gpu` owns
   backend/device policy. No renderer or shader is installed by this module.

## Standalone verification

From the worktree, with `$HOME/.cargo/bin` first on PATH:

```sh
mkdir -p /tmp/opencode/r04
rustfmt --edition 2024 --check experimental/rune/src/timeline.rs
clippy-driver --edition 2024 --test -D warnings experimental/rune/src/timeline.rs -o /tmp/opencode/r04/lint
rustc --edition 2024 --test -D warnings experimental/rune/src/timeline.rs -o /tmp/opencode/r04/test
/tmp/opencode/r04/test
rustc --edition 2024 --test -D warnings -O experimental/rune/src/timeline.rs -o /tmp/opencode/r04/bench
/tmp/opencode/r04/bench --ignored --nocapture
```

Linux, AMD EPYC 7742, rustc 1.100.1. Formatting and standalone lint clean;
seven tests passed, one diagnostic run separately. One optimized run, 100
warmups and 1,000 timed calls per case (`Instant`, no timing thresholds):

| CPU operation | p50 µs | p95 µs |
|---|---:|---:|
| Build sorted 100 tracks × 100 one-bar clips | 61.594 | 104.103 |
| Linear count of intersections during pan | 8.506 | 10.099 |
| Indexed pan, including cropped rectangle callbacks | 2.746 | 2.915 |
| All 10k overlapping, rectangle callbacks | 90.028 | 112.109 |
| Ten-minute 48 kHz mono peak columns | 56.205 | 65.392 |

Pan covers 12 rows × 8 bars at 1920 × 720 points. Waveform case uses 2,560
pixels and synthetic precomputed float pairs at 8,192 frames/bin. Excludes
decode, peak construction, UI layout, GPU upload, drawing and presentation.
These measurements do not verify R-PERF-02, device behavior or project wiring.
