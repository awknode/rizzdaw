# T-296 · Explicit group processing in style packs

NL2 draft. Extends the authoring input in [CR-017](CR-017.md). Review the
extension before merging it into a shared preview.

## Reason and old behaviour

[G5](../next-level/g-genres.md#g5--lo-fi-hip-hop-synthwave-and-ambient-flash)
needs one Crush → Saturation chain on the Keys bus. A v1 group previously
accepted just `name` and `role`. The closest available sound put both
devices on `chords`, ahead of its fader. Adding a second feed to the group
would bypass those inserts.

## New behaviour

A group in `mix.buses` may specify `chain`, using the existing factory name
or ordered stage list. Omitted and empty chains add no devices. Room and
echo returns keep their old closed fields. Each group chain is installed
once in bus declaration order, after feed chains. Neither the pack name,
bus name nor number of feeds determines where a stage belongs. The existing
pack, stage count, action and recipe size limits still apply.

## Affected consumers and compatibility

`rizzdaw-cli` G0 validation and recipe generation, G6 native arrangement
and section insertion, the directory builder and G5 Receipt Drawer. The
recipe uses existing `bus` and `insert` actions. Native insertion resolves
the newly created group by ID. The project format, core interfaces and
existing packs without group chains retain their semantics. Older closed
validators reject the new authoring field. The Lo-fi master must be
measured again because the feed fader now precedes both nonlinear effects.

## Verification plan

Check renamed groups with two feeds, missing chains, invalid stages and
return-bus rejection. Check section insertion beside an existing group and
master chain. Run `check_g5.py <cli> --compare --seed 7` and repeat with
seed 8. Independently bypass each stage in bar 8 and compare the saved
feed and group levels. Retain both generators' routing, backing and master
comparisons. Recheck other packs before combined integration.
