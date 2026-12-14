# RizzDAW · Rune experiment

`preview/rune` is an independent frontend experiment. **Integrated Studio test build — partial desktop parity**.
The reference application is the released egui desktop. Use `cargo run --locked
-p rizzdaw -- --null-audio "examples/night-market/Night Market.rizz.json"`
at the repository root for the reference. Run experimental Cargo commands
only against the separate `experimental/rune` workspace.

## Try it

Windows, from the root of a separate `preview/rune` checkout with the Rust and
MSVC prerequisites installed:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File experimental/rune/tools/studio.ps1 -Audio
```

This stages Night Market and its WAVs in a fresh temporary directory, prints
the path, then builds and launches Studio. Omit `-Audio` for silent testing.
Add `-Song 'Gravity'` to choose a different example. The temporary session is
kept for inspection; copy the entire directory elsewhere to keep the work.
Native Windows verification is pending. See the [test route and feature limits](studio-parity.md).

From the checkout root, with [the platform prerequisites](platform.md):

```sh
cargo run --locked --manifest-path experimental/rune/Cargo.toml --bin studio
python3 experimental/rune/tools/capture.py
```

The first command opens **Night Market**. Use `RIZZ_PROJECT` to point to a
trusted local `.rizz` or `.rizz.json` file. The default driver renders on a
clock without speakers. Set `RIZZ_AUDIO=1` to request the default hardware
device. Start with a low monitor level. Click a bar number to seek. Select a
clip, change its gain, undo or redo, then **Save as** to write a new sibling.
Use **Open** to reopen. Keep the source WAVs nearby. **Ctrl+K** searches commands.
Click **Tools ›** to reach automation, stretch, bounce, comping, media repair,
recording, plugins, tracks, output setup and Ideas. **‹ Studio** returns to
the main tabs. The loader uses resident media and opens external inserts
offline. Scan a trusted folder and explicitly activate supported stereo
effects or MIDI instruments in Plugins. Use **Open editor** on a compatible
instance. Loading and saving are synchronous. Use disposable copies.

The arrangement has initial focus. Left/right select clips, up/down find the
containing or nearest clip at the same time, Enter seeks, and Escape returns
from the inspector. Space plays/stops, Shift+Space plays/pauses. Tab on the
timeline toggles the bottom dock. In either dB row, focus a stepper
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
Use Studio's tabs to mix, edit inserts, sequence notes and drums, route audio,
sample and export in one session. The other binaries (`mixer`, `gallery`,
`device`, `review`) are standalone component labs, including offline fixtures.

![Night Market in Precision Studio](screenshots/precision-1280x720.png)

[Modern Instrument](screenshots/instrument-1920x1080.png) · [Technical Minimal](screenshots/minimal-1920x1080.png) · [Mixer](screenshots/studio/mixer.png) · [MIDI](screenshots/studio/notes.png) · [Drums](screenshots/studio/drums.png)

[Integration ledger](integration-status.md) · [Architecture](architecture.md) ·
[Feasibility](feasibility.md) · [Risks](risks.md) · [Migration](migration-matrix.md) ·
[Measurements](performance.md) · [Windows](windows-handoff.md)

Rune runtime tests edit, save and reopen copies of Night Market,
Afterglow Mix, Gravity, Neon Cathedral and Paper Lanterns. These check
document state, not audible equivalence or every editing route. No adoption
decision before independent review and comparative measurement. Rollback:
close the experimental process, keep the original song and launch the
reference desktop. No install step or global preferences migration.
