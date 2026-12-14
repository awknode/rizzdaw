# RizzDAW · Rune experiment

`preview/rune` is an independent frontend experiment. **R0 in progress**.
The reference application is the released egui desktop. Use `cargo run --locked
-p rizzdaw -- --null-audio "examples/night-market/Night Market.rizz.json"`
at the repository root for the reference. Run experimental Cargo commands
only against the separate `experimental/rune` workspace.

[Integration ledger](integration-status.md) · [Architecture](architecture.md) ·
[Feasibility](feasibility.md) · [Risks](risks.md) · [Migration](migration-matrix.md) ·
[Measurements](performance.md) · [Windows](windows-handoff.md)

The experiment must prove a musical round trip on a copy of Night Market,
then Afterglow Mix, Gravity, Neon Cathedral and Paper Lanterns. No adoption
decision before independent review and comparative measurement. Rollback:
close the experimental process, keep the original song and launch the
reference desktop. No install step or global preferences migration.
