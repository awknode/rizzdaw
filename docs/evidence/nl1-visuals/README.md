# Next Level · Linux development screenshots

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
