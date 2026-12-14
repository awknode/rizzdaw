# RizzDAW · Rune experiment

`preview/rune` is an independent frontend experiment. **R1 / R2 prototype**.
The reference application is the released egui desktop. Use `cargo run --locked
-p rizzdaw -- --null-audio "examples/night-market/Night Market.rizz.json"`
at the repository root for the reference. Run experimental Cargo commands
only against the separate `experimental/rune` workspace.

## Try it

From the checkout root, with [the platform prerequisites](platform.md):

```sh
cargo run --locked --manifest-path experimental/rune/Cargo.toml --bin studio
python3 experimental/rune/tools/capture.py
```

The first command opens **Night Market**. Use `RIZZ_PROJECT` to point to a
trusted local `.rizz` or `.rizz.json` file. The default driver renders on a
clock without speakers. Set `RIZZ_AUDIO=1` to request the default hardware
device. Start with a low monitor level. Click a bar number to seek. Select a
clip, change its gain, undo or redo, then **Save copy** to write a new sibling.
Set `RIZZ_PROJECT` to that sibling to reopen. Keep the source WAVs nearby.
The current loader uses resident media, rejects external plugins, and loads
and saves synchronously. Open disposable copies of trusted material only.

The arrangement has initial focus. Left/right select clips, up/down find the
containing or nearest clip at the same time, Enter seeks, and Escape returns
from the inspector. Space plays or pauses. In either dB row, focus a stepper
and use arrows for 1 dB, Shift+arrows for 0.1 dB. Wheel scrolls tracks,
Shift+wheel pans, and Ctrl+wheel zooms at the pointer. Drag the inspector
divider or use its arrow keys. The top-right View button cycles appearances.

Zoom in to reveal the **song overview** between Save copy and Zoom out.
The bars show clip density. Drag the highlighted window to pan, click outside
it to jump, or use arrows and Home/End when focused. Selection and transport
stay put. [Night Market at 4×](screenshots/overview.png) · [10,000 clips at 2×](screenshots/dense-overview.png).

For faster painting in dev, run `cargo --config experimental/rune/paint.toml
run --locked --manifest-path experimental/rune/Cargo.toml --bin studio`.
Allow extra time for the first Rune compile. See [measurements](performance.md).

The second command needs Pillow and creates the [offline comparison](screenshots/index.html),
including a [semantic tree check](tree.md) for all nine studio captures.
Select `--bin mixer`, `--bin gallery`, `--bin device` or `--bin review` in place
of `--bin studio` to try the channel mixer, component stories, offline synth
and filter lab or simulated decision flow. Each process has its own session.

![Night Market in Precision Studio](screenshots/precision-1280x720.png)

[Modern Instrument](screenshots/instrument-1920x1080.png) · [Technical Minimal](screenshots/minimal-1920x1080.png) · [Mixer](screenshots/components/mixer.png) · [Device lab](screenshots/components/device.png)

[Integration ledger](integration-status.md) · [Architecture](architecture.md) ·
[Feasibility](feasibility.md) · [Risks](risks.md) · [Migration](migration-matrix.md) ·
[Measurements](performance.md) · [Windows](windows-handoff.md)

The Rune runtime test edits, saves and reopens a copy of Night Market.
Afterglow Mix, Gravity, Neon Cathedral and Paper Lanterns have load and
display coverage; full musical round trips are still needed. No adoption
decision before independent review and comparative measurement. Rollback:
close the experimental process, keep the original song and launch the
reference desktop. No install step or global preferences migration.
