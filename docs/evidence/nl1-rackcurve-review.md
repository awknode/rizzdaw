# M5 review of 5749c37

No blocking mismatch found for native rack mappings. The catalog enforces
one curve input and dispatch separates `rack:` from device and legacy lanes.
`macro_lanes::index` checks the one-based address before the zero-based
mapping lookup. `RackStage::descriptors` already excludes host BPM. Like
`modulators::inserts::mappings`, admission requires an enabled stage, valid
continuous descriptor and unequal endpoints, including reversed ranges.
Bypass disables writes. Mute affects audibility, not binding.

Admission checks a configured consumer. `music_rack::expand` skips owners
without eligible clips; actual playback also requires a matching processor
instance and descriptors. An empty rack track can therefore be authored
before it sounds. These runtime checks belong to the compiler.

Both target kinds use the same bounded expansion, with normalized rack
values and plain device values. Replacement changes one point vector. An
empty vector can remove a dormant lane while the rack remains readable;
`Lanes::apply` removes the last key and merges other track fields. Unknown
bank versions fail closed. A missing rack cannot be edited through this API.

I did not access forbidden sources (§0.2).
