# Receipt Drawer · 80 BPM · D minor

Start with seed 7. Listen to the rough edge on the keys alone with the
hiss in bars 1–2. At bar 3 the bass leans behind the beat; the drum rack
swings its sixteenths separately (16% delay gives a 58:42 pair). Take out
the quiet snare on step 10 to hear how it pulls toward the next kick.
Bars 7–8 expose the keys. Let the last `fx` notes ring out and use bar 8
as the clean comparison. At bar 9 the beat returns without the noise part;
the bass and keys now move through Gm, Dm, C and Am. Try seed 8 for a
different turnaround.

Bypass Crush first, then tape Saturation. Crush blends 42% of a 9-bit,
9.2 kHz signal. Jitter is zero because it follows the track ID, which
changes on each new generation even with the same style seed.
Both inserts are on `chords`, the only
feed to the `Keys` group. Style v1 buses accept only name and role. For
shared processing, move both inserts in order to the group after generation
and rebalance the drive before adding other feeds. Native bus chains need
schema, recipe and native arranger support.

`fx` plays a low fixed cluster through Forge's noise-family Library Air
table with the pitched helper oscillator muted. This is pitched, repeating
surface grain. Forge v1 rejects `noise.level`; a true stochastic crackle
layer needs V6 noise controls exposed in patch validation and rendering.
Then replace the table with crackle and check its level across note releases.
