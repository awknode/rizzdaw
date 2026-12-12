# Signal — Linux preview evidence

**Task:** T-152–157 and desktop integration, based on `preview/takes` at
`3dac88d`. **Status:** implemented; native Windows acceptance pending.
See [the walkthrough](../signal.md) and task notes for [Export](T-152.md),
[Agent Link](T-153.md), [Ideas](T-154.md), [Sampler](T-155.md),
[Generate](T-156.md) and [Record](T-157.md).

`crates/rizz-ui/src/theme/signal.rs` defines text roles, surfaces, state
tags and contrast tests. Inter headings distinguish context from labels;
JetBrains Mono is reserved for readouts. Design references: [Windows type
hierarchy](https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/typography),
[Fluent typography](https://fluent2.microsoft.design/typography), WCAG
[contrast](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html)
and [labels](https://www.w3.org/WAI/WCAG22/Understanding/labels-or-instructions.html).

## Verification

Linux with pinned Rust, Vulkan/Xvfb and isolated profiles. Inspected the
native interface at 1024×720, 1280×720 and 1440×900. The 1024-wide inspection
caught the CPU meter overlapping tempo. After reserving meter space and
omitting the scope when necessary, checked the compact transport again.
Used Afterglow and Night Market for library search, clip editing, generation,
Ideas and PCM24 export. Captured two 768,068-byte mono WAVs with a virtual
PulseAudio input and visual count-in. Hardware capture remains unverified.

- `cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin` passed.
- `xvfb-run -a bash scripts/check-linux.sh`: formatting, strict Clippy,
  persistence fault tests, dependency policy and clean-room passed. Only
  `rizz-ui --test shell` failed: seven Linux GPU differences against Windows
  references (demo and gallery at both sizes, empty, devices and shortcuts).
  No snapshot baselines or tolerances changed.
- After the compact transport adjustment, `cargo fmt --all -- --check`,
  `cargo clippy --locked --workspace --all-targets -- -D warnings` and
  `cargo test --locked -p rizz-ui -p rizzdaw --lib --test workspace --no-fail-fast`
  passed: 117 UI, 169 desktop, nine workspace; four ignored.
- Generated the local standalone lock via `cargo metadata --manifest-path
  tests/journeys/Cargo.toml --offline --format-version 1 --filter-platform
  x86_64-unknown-linux-gnu` after an initial missing lockfile. `cargo test
  --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui
  --locked -- --nocapture` passed all 16.
- `python3 website/build.py` and `python3 /tmp/opencode/clip-web-qa.py`
  passed locally: 72 files, ten tutorials, 34 screenshot placements, all cues,
  four demos, responsive widths, links, navigation and image viewer.
- `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`:
  unavailable on Linux (exit 127). Next: Windows gate, GPU review, scaled
  displays, screen reader, keyboard and real input/output checks before merge.

No contract changes or dependency requests. I did not access forbidden sources (§0.2).
