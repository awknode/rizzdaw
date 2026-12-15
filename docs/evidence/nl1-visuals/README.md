# Next Level · Linux development screenshots

## Large mixer · 1920 × 1080

![Eight Bass sends, a kick detector, three inserts and separate track and Return overviews](mixer-large-a3f241a.png)

This is the W2 GPU-rendered kittest fixture at `a3f241a`. It uses 16
source tracks, eight Returns and simulated stereo meters. Click **L** to
show all eight sends on Bass, its Kick detector and the Auto Filter,
Shaper and Squash inserts. Both overview bars fit below the faders.
The test scrolls the source bank and checks that the first Return and
Master keep their screen positions. Native mixed-DPI tracking is part of J8.

To reproduce, set `RIZZ_W2_CAPTURE` to a fresh directory name and run
`cargo test --locked -p rizz-ui --lib -- detached_1920_bank --test-threads=1`.

## Detachable mixer · Night Market

![Detached mixer during playback, with Bring back visible in the dock](mixer-pop-out-78c2363.png)

**Ctrl+Shift+M** opened a separate `Mixer — Night Market` window during
playback. We [moved and resized it](mixer-detached-78c2363.png), then used
the shortcut again from the mixer to [return it to the dock](mixer-return-78c2363.png).
The transport advanced from bar 3 to bar 7. The capture used the W1 Linux
debug executable at `78c2363`, X11/Xvfb (1536 × 1000) and `--null-audio`.
Windows multi-monitor and per-monitor scaling checks are still due in J8.

## Compressor sidechain controls

The bottom row selects the internal or external detector, switches its high-pass
filter on or off, and sets the cutoff. The screenshot shows the default
internal detector with the filter off and cutoff set to 80 Hz.

![Compressor controls](compressor-sidechain-365bc45.png)

[Full 1280 × 720 Devices dock](devices-sidechain-365bc45.png) · Linux UI
fixture, `365bc45`. The dock begins at y=326. The sidechain controls fit the
third row without shrinking the arrangement. Both `snapshot_devices_dock_1280x720`
and `compressor_key_controls_fit_one_row_and_keep_accessible_titles` passed
under Xvfb, serialized. Use the Windows handoff for native scaling checks.
