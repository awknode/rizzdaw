# Independent Linux static review: bass inserts and composition host

## X2 and X3 · 1e2ae52..a5414ef

**Accept host changes.** Checked the frozen diff, not the earlier DSP work.
The registry now returns actual descriptors and constructors. Shaper goes
through the normal factory. The default Crush hook delegates to custom
`create` (including rejection); the native override checks slot kind and
derives a stable nonzero seed from UUID bytes, reserving zero for master.
Both compiler reuse and renderer transfer compare owner for Crush; other
kinds retain previous semantics. No new allocation in the callback path.

The impulse at 2000 must emerge at 2120 with 120 frames of compensation;
tests check wet drive and exact delayed bypass across three modes and five
partitions. Crush's periodic 256-frame fixture makes frame 4096 a valid
fresh-start reference; tests distinguish continued state, track move and
master move, and compare reopening and slot replacement. Nonblocking gap:
no explicit rejecting custom factory or reverse master-to-track case in the
new suite. No reviewer builds or runtime claims.

## K7 · 66c0c3b, 486e0ab, 80c8171

**Accept lead's reader and pickup changes.** Reviewed only the three frozen
diffs, excluding my own generator implementation. The common 64-bar bound
now covers synth admission, recipe reader and desktop including import;
note budget stays separate. Bar 64 ends at tick 245760; the final 240-tick
note starts at 245520. Trimmed silent backing tests isolate actual synth
playback at 17 and 64 bars versus rejection at 65. Recipe tests retain the
mismatched-length error and check reopen. Shortening the Reese build gate
to step seven leaves room before the same-key pickup at 3360 or 3648
ticks (60% swing adds 288). No blocker found by static inspection.
