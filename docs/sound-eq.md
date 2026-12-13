# Eight-band equalizer

Add the equalizer to a track or the master and play a loop. The default setting
passes the signal unchanged. Try **Presets → Voice • clear** for a low cut and
a gentle presence lift, or **Flat** to reset all eight bands. A preset is one
undo step and clears any solos.

1. Select a number above the plot or click its matching handle. The numbered
   buttons also let you reach bands whose handles overlap.
2. Drag left or right for frequency (20 Hz–20 kHz). Drag up or down for gain
   (±18 dB) on bells and shelves. For precise settings, click a numeric readout
   and type a value, or drag the number.
3. Roll the wheel over a handle to change **Q** (0.1–18). Higher Q narrows
   a bell or notch and increases resonance at a shelf or pass-filter corner.
   Start low when boosting: resonances and overlapping boosts can add up.
4. Use **Solo** to find a problem frequency. Solo plays a band-pass region of
   the incoming audio centred at the selected frequency, even if the band is
   set to notch. Multiple solos are averaged. Turn solo off to hear the EQ
   again. **On/Off** bypasses one band, including its solo; the device header
   bypasses the full EQ.

The white curve is the combined target response, clipped to the graph range.
Numbered handles show individual settings. The filled **MASTER FFT** trace
shows the master mix on a separate −84 to 0 dBFS scale, even while editing a
track. It needs live master samples; **FFT idle** indicates no spectrum data.

The stereo processor adds zero latency. Frequency ramps take 30 ms in the log
domain; gain and Q take 20 ms. Band bypass and solo fade over 5 ms. A shape
change fades to dry before switching and fading back in.
