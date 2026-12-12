# Desktop release staging

After the target's checks pass, use `cargo-about` 0.9.3 and the pinned
Rust toolchain on the machine that builds the release. Run from the root:

```powershell
cargo install cargo-about --locked --version 0.9.3
./scripts/package.ps1
```

The script runs `cargo about generate --locked --fail` for the native
Windows x64 MSVC or Linux x64 GNU target. It covers the normal workspace
dependency graph and appends the full Inter, JetBrains Mono and Lucide
notices. The output directory `target/package-rizzdaw` contains both native
release binaries, `THIRD_PARTY_LICENSES.md`, `LICENSE-MIT` and `LICENSE-APACHE`.
It also includes the local MCP bridge, user guides and the Afterglow Mix
media, Moonrise and Radio Walk recipes, and Side Street drum rack. Check
`docs/link.md` from the staged folder using the bundled executables. Only
the optional bridge requires Python 3.10+. Pairing files belong in a private
local directory and must never be shipped or checked in.
Ship these files together. Use a new directory for each build. `-Destination`
selects another directory on the same filesystem with an existing parent.

For a notice preview, `pwsh -NoProfile -File scripts/package.ps1 -NoticesOnly`
omits the binaries. `-Offline` uses cached crates and license data only;
some crates lack complete license files in their published archives. Review
the full output against the shipping lock, feature set and attribution
requirements. Recheck MPL-2.0 source availability and system dependencies
before distribution. The packaging script does not grant release approval.
