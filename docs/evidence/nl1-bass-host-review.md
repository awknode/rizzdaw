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
