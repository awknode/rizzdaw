# Testing the Rune experiment

Use the same fixed project, viewport and virtual time for all three designs.
Compare the pixels, then check the element tree and exercise controls. A screenshot
cannot tell you whether a keyboard user can operate a fader.

These are integration instructions based on reading Rune
`be411453add75cc6c9fae62d627a54d7a4e9a8a3`, not a record of a Rune build or
capture run. Source paths below are relative to that checkout. The **`rune`**
crate supplies the test runtime and `rune::tooling` capture runner.
`rune-headless` supplies unstyled controls and interaction primitives.

## Compare the nine captures

From the repository root, with Python 3.9+ and Pillow 9.1+:

```sh
python3 -B -m unittest discover -s experimental/rune/tools -v
python3 experimental/rune/tools/gallery.py
```

The second command expects these **real single-frame PNGs** under
`docs/rune/screenshots/` and writes `index.html` there. Open it locally. The
three columns always follow the same order. Use the resolution links, expand
to one image per row, or open an original PNG for pixel inspection. The page
uses relative links and needs no server, JavaScript or network assets.

| Precision | Instrument | Minimal |
| --- | --- | --- |
| `precision-1280x720.png` | `instrument-1280x720.png` | `minimal-1280x720.png` |
| `precision-1920x1080.png` | `instrument-1920x1080.png` | `minimal-1920x1080.png` |
| `precision-2560x1440.png` | `instrument-2560x1440.png` | `minimal-2560x1440.png` |

For a new run, keep approved captures separate and render candidates into a
fresh directory. Compare like filenames before replacing anything:

```sh
python3 experimental/rune/tools/gallery.py --screenshots target/rune-candidate --baseline docs/rune/screenshots --check
```

- `--check` validates without writing. Omit it to build the page in the candidate
  directory. Missing, invalid or regressed captures produce a nonzero exit and
  leave any old page in place. The tool never creates or updates PNGs.
- `--components` adds `components/*.png` below the matrix. Use descriptive
  filenames for the widget and state, e.g. `Master gain - keyboard focus.png`.
  At least one is required with this switch. Components may have arbitrary
  dimensions; baseline runs require matching names and dimensions on both sides.
- The tests create patterns in temporary directories. They verify the tool,
  not any design, and are never sources for the gallery.

### What the checks measure

1. **Content:** decode, check workspace dimensions, composite transparency over
   the page's `#0b0d12` image background and sample luma at up to 640 × 360.
   Reject standard deviation below 5 on a 0–255 scale, including invisible artwork.
2. **Layout:** divide each workspace into 6 × 4 cells. A cell counts if at least
   1% of sampled pixels have a local 3 × 3 luma range above 12. Require at least
   eight cells across four or more columns and three or more rows. This catches
   a lone toolbar, small island of content or flat gradient, while allowing
   different panel arrangements. Components skip this coverage test.
3. **Regression:** at full resolution, fail if mean absolute RGB channel error
   exceeds 1.5, more than 0.5% of pixels change by over 16 in any channel, or
   any tile in a 16 × 9 grid exceeds 20% changed pixels. The last check catches
   localized losses hidden by a low global average. The report includes the
   worst tile's zero-based `(column,row)` from the top left.

These are initial review thresholds, not pixel equivalence or a contrast audit.
They can miss tiny labels and cannot identify a wrong scene. Inspect the named
tile and both trees before accepting a baseline change. Record the Rune and app
revisions, renderer/driver, OS, fonts, smoothing, locale, preferences, state,
script, timing and scale with the evidence. Do not mix CPU and GPU baselines.

## Capture from the experimental app

Rune reads development flags in debug builds. For release, enable Rune's
`tooling` feature; otherwise ordinary process arguments go to the application.
If the host owns argument parsing, pass just the Rune flags and values to
`App::args` as strings **without** the program name. `App::try_run_report()`
returns a result containing an optional `HeadlessRun` report; check the result,
expected report and output files. `App::windowless()` by itself is not a capture.

Example Bash recipe for an already-built binary in `$APP` **if** its
`AppSpec::scenes` registers the three lowercase names. Check `"$APP" --list-scenes`
first. Otherwise select each design using the host's own state/selector; the
filenames are a gallery convention, not built-in Rune scenes.

```sh
out=docs/rune/screenshots
mkdir -p "$out" target/rune-trees
for design in precision instrument minimal; do
  for size in 1280x720 1920x1080 2560x1440; do
    name=$design-$size
    "$APP" --scene "$design" --size "$size" --scale 1 --theme dark \
      --fps 60 --at 1 --settle --snap "$out/$name.png" \
      --tree "target/rune-trees/$name.json" || exit 1
  done
done
```

- `--size` is logical points. **Set `--scale 1`** for the matrix: CLI scale
  defaults to 2. Test 150% separately (`--scale 1.5`); 1280 × 720 points then
  produces 1920 × 1080 pixels but exercises a different layout from 1920 points.
- `--at` selects virtual seconds rounded to a frame at `--fps`. Seed clip data,
  playhead, meters, selection and scroll offsets. Drive animation from Rune's
  logical clock, not elapsed wall time, live audio or random background jobs.
  `--settle` permits layout callbacks and `App::settle_ready(timeout, predicate)`
  before capture. It does not freeze looping motion. Avoid `--realtime` for
  repeatable captures. Test a second identical run against the first.
- Eligible non-desktop captures can use `RUNE_CPU_FIRST=only` for `CpuPainter`;
  `RUNE_CPU_FIRST=off` forces the GPU path. Check logs for degraded GPU-only
  features or attempted GPU promotion. Custom compositors, explicit GPU resources,
  GPU frame sinks and HDR may require a GPU. Automatic fallback for missing
  adapters does not imply recovery from shader or device errors.

Source: `crates/rune/Cargo.toml`, `crates/rune/src/app/{run,settle}.rs`,
`crates/rune/src/tooling/{flags,headless_run}.rs` and
`crates/rune/src/tooling/headless/{timeline,frame/cpu}.rs`.

## Trees, accessibility and input

`--tree FILE` includes `viewport`, `scale`, `t`, `anim_t`, `animating`, flat
`elements` (path, optional key, rect, role, opacity, focus flags), `warnings`
and a nested `accessibility` tree built from AccessKit. Inspect the actual app's
keys before scripting. For example, given one of the single-window dumps:

```sh
jq '{viewport,scale,t,warnings,focus:[.elements[] | select(.focused) | {path,rect}]}' target/rune-trees/precision-1280x720.json
jq '.accessibility | .. | objects | select(.role == "button") | {name,actions,bounds}' target/rune-trees/precision-1280x720.json
```

Check each landmark is in the viewport, repeated controls have distinct names
or scope, and intended hit targets aren't covered. Triage warnings: they include
horizontal overflow and key diagnostics, not all vertical clipping or overlap.
Use `.key(...)` for stable targeting and `.role(...)`, `.label(...)`,
`.focusable(true)`, `.range_value(value,min,max)`, `.range_step(...)` and
`.on_a11y_action(...)` as appropriate. A painted graph alone supplies no operable
controls. Verify discrete actions, value changes, units, limits and disabled states.

For fast Rust tests, use a fresh app per scenario. Example test body assuming
`app` is a configured `rune::App` and the Play button is initially enabled:

```rust
use rune::{Env, Key, KeyEvent, Mods, accesskit::Action};

let mut rt = app.headless_runtime((1280.0, 720.0), Env::new(true, 1.0));
rt.frame(0.0);
assert!(rt.overflow_warnings().is_empty());
rt.find_by_role("button", "Play").expect("unique Play control");
rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
rt.frame(1.0 / 60.0);
assert!(rt.elements().iter().any(|e| e.focused));
assert!(rt.accessibility_action_by_role("button", "Play", Action::Click, None).unwrap());
rt.frame(1.0 / 60.0);
// Also assert the app's transport state and updated accessible name/value here.
```

- `headless_runtime` uses app initialization, setup, fonts and hooks without
  reading CLI flags. It skips `on_ready`; `headless_runtime_with_on_ready` runs
  that hook after frame one, and queued updates apply on the next frame.
  `Runtime::new(state, view, size, env)` is a narrower view harness.
- Inspect `elements()`, `presented(key)`, `drawn_above(key)`, `element_at(x,y)`,
  `accessibility_tree()` (AccessKit `TreeUpdate`) or `accessibility_json()`.
  `find_by_role_in(within, role, name)` scopes ambiguous queries. Test physical
  clicks with `try_click(key)` separately from semantic actions. It settles
  animations and advances frames; for in-flight interaction, inject
  `pointer_move`, `pointer_down`, `pointer_up` around explicit `frame(dt)` calls.
- Walk Tab and Shift+Tab in visual order, check `presented_focus_key()` and
  visible focus, activate via keyboard and test Escape/focus restoration. Repeat
  with `--prefer reduce-motion,increase-contrast,reduce-transparency` and
  `--text-scale 1.5` (or runtime setters such as `set_system_reduced_motion`).
  Rune's default `accessibility` feature enables native adapters; the runtime
  and tree remain queryable without it. Test the real platform bridge separately
  with a screen reader. Review text contrast ≥ 4.5:1 and clipping at 100% and
  150% per [SPEC §6.5](../SPEC.md#65-visual-quality-acceptance-rubric-evidence-via-egui_kittest-snapshots-and-manual-review).

Source under `crates/rune/src/`: `playground/testing.rs`, `runtime/api/{a11y,elements,frame,settings}.rs`,
`runtime/input/api.rs`, `runtime/elements/role_query_tests.rs`, `tooling/trace/tree.rs`, `a11y/dump.rs`.

## Replay and motion

Example `target/rune-input.json` (substitute live element keys):

```json
[
  {"t":0.10,"type":"tap","key":"transport-play"},
  {"t":0.35,"type":"drag","key":"master-gain","dy":-24,"dur":0.20},
  {"t":0.75,"type":"key","name":"Tab"},
  {"t":0.90,"type":"key","name":"Tab","shift":true}
]
```

```sh
"$APP" --size 1280x720 --scale 1 --script target/rune-input.json \
  --fps 60 --start 0 --frames 73 --out target/rune-frames \
  --trace target/rune-motion.jsonl --tree target/rune-final.json --tree-at 0.2,0.5,1.2
```

`t` is seconds. `tap` releases after 0.08 s by default; allow time for release.
`down`/`move`/`up` also take coordinates. `type` sends text to current focus;
focus the field first. `cmd` means platform primary shortcut, `ctrl` physical
Control. Verify the resulting state, not just process success. Use `--strip FILE`
for a contact sheet, `--trace-all` to include unkeyed paths in the motion trace.
Compare keyed rects and opacity at start, intermediate and final frames; check
for jumps, overshoot and unrequested motion with reduced motion enabled.

For in-process animation assertions, step `frame(1.0 / 60.0)` a bounded number
of times and inspect `clock()`, `animating()` and `presented(key)`. For a static
endpoint use `settle_all()` then a frame. `frame_snapshot(dt)` provides pre-raster
data, not pixels. For GPU readback, `App::headless_stepper` takes
`rune::tooling::HeadlessStepperConfig` (defaults: scale 1, 60 fps); use
`step_frame()`, `step_by(dt)`, `read_rgba_buffer()` or `step_and_read_rgba()`.
`export_timings_json()` exposes measured timings; these are machine-dependent,
not golden data or proof of native display cadence.

Source under `crates/rune/src/tooling/`: `script.rs`, `flags.rs`,
`headless/{rgba,stepper,timeline}.rs`.
