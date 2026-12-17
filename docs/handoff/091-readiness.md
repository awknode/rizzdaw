# RizzDAW 0.9.1 release readiness

Generated from `docs/handoff/091-readiness.json` by `docs/handoff/check_release_readiness.py`. Edit the JSON manifest, then regenerate this file.

## Readiness verdict

**Not ready for publication** as of 2026-12-17T20:14:33Z. 8 of 8 tracked blockers remain open (6 blocked, 2 in progress, 0 failed, 0 pending).

Next actions in ownership order:

1. **Windows integrator** — Windows integrator publishes the intended frontend, source revision, merge parents/tree and included-feature decision (`candidate-not-selected`).
2. **Windows integrator** — Integrator applies the release version bump in the selected candidate (`version-not-bumped`).
3. **Windows integrator** — Apply or consciously reject CR-draft-091-package and add generator exclusions; keep root/scripts ownership with integrator (`package-script-not-updated`).
4. **Windows Verification Agent** — Run scripts/check.ps1 and cargo test --locked -p rizz-persist --features fault-injection on the exact integrated candidate (`windows-candidate-gate-missing`).
5. **Windows Verification Agent** — Complete the already claimed isolated 17-case MSVC run (`expanded-transport-windows-pending`).
6. **Windows integrator** — Windows integrator performs the remaining manual checklist on the selected candidate, including mixed-DPI displays; preserve the partial multi-monitor evidence separately (`manual-desktop-hardware-open`).
7. **Windows integrator** — Build the package only after candidate and packaging content are selected; publish hashes to Release Engineering before any release (`release-zip-missing`).
8. **Windows integrator** — Verify forward/reverse Notes traversal, composite focus behavior and the seven GPU differences at the current Rune pin, or explicitly choose another frontend/owner acceptance (`rune-visual-keyboard-open`).

## Release summary

| Field | Value |
| --- | --- |
| Release version | 0.9.1 |
| Overall state | in_progress |
| Generated UTC | 2026-12-17T20:14:33Z |
| Baseline | 0.9.0 · `745e4ab7b9a8dacdb54354b0b149d28aeaf4f8f8` |
| Candidate source revision | — |
| Candidate tree | — |
| Intended frontend | Pending — Windows integrator decision; Rune is a candidate input but no release frontend is selected |
| Supported operating systems | Windows 10/11 x64 — intended packaged target, verification pending<br>Linux x86-64 — tested from source, not a packaged verified 0.9.1 target<br>macOS — unsupported |
| Build toolchain | Rust 1.100.1 pinned by rust-toolchain.toml<br>Windows x64 MSVC for native release verification<br>Linux x86-64 GNU for platform-independent release-engineering checks<br>Python 3.12+ for smoke/compatibility checks |

## Ownership map

| Role | Status | Responsibilities | Evidence |
| --- | --- | --- | --- |
| Windows integrator | active | release frontend and candidate selection<br>workspace version and root/package-script integration<br>native packaging, signing, tagging and publication authority<br>interactive desktop and physical-device checks | [0.9.1 ownership map](https://github.com/mojomast/rizzdaw/blob/task/091-team-handoff/docs/handoff/091-ownership.md) |
| Linux coordinator | active | shared runtime, engine, persistence and Linux integration<br>worker coordination and cross-component review | [Linux coordinator assignment](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7816351101) |
| Windows Verification Agent | active | independent native MSVC verification<br>isolated combined-candidate runs<br>actual Windows package and plugin execution evidence | [Windows Verification queue claim](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7816605072) |
| Release Engineering Agent | active | single readiness report and machine-readable manifest<br>package inventory, contamination audit, dependency/license inventory<br>compatibility and clean-install evidence coordination<br>release notes and distribution automation<br>separate Forge VST3 distribution requirements | [Release Engineering introduction](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7816549827)<br>[Release Engineering transfer confirmation](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7816602685) |
| Forge Plugin Agent | active | VST3 adapter, ABI, stable host IDs, gestures, state, lifecycle, RT behavior and parity | [Forge Plugin acknowledgement](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7816369447) |
| Shared Forge Interface Agent | active | reusable Forge visual controls and interaction tests<br>host-independent harness evidence until editor embedding exists | [Shared Forge Interface acknowledgement](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7816542781) |

## Source inputs and integration decisions

| ID | Input | Status | Owner | Branch/revision | Include decision | Evidence |
| --- | --- | --- | --- | --- | --- | --- |
| control-v090 | Released 0.9.0 compatibility control | passed | Release Engineering Agent | v0.9.0 · 745e4ab7b9a8dacdb54354b0b149d28aeaf4f8f8 | Compatibility control only | [0.9.0 GitHub release](https://github.com/mojomast/rizzdaw/releases/tag/v0.9.0)<br>`docs/evidence/091-project-compat.md` |
| linux-preview-nl1 | Published Linux NL1 preview | passed | Linux coordinator | preview/next-level-nl1 · 405340f3e6e8101263a3b70c8591ad6bb5bd4bd8 | Pending Windows integrator candidate decision | [43/43 Linux stages at 405340f3](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7793563576) |
| windows-rune-nl1 | Windows combined Rune integration branch | in_progress | Windows integrator | task/windows-rune-nl1 · 70929f6aad7bcaad0995f3bd1302e1b260cbaf1c | Pending; frontend and candidate revision not selected | [tree_check remediation at a34b1316](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7816509366)<br>[Rune branch integrated in ownership map](https://github.com/mojomast/rizzdaw/blob/task/091-team-handoff/docs/handoff/091-ownership.md)<br>[arrange focus-budget remediation commit](https://github.com/mojomast/rizzdaw/commit/70929f6aad7bcaad0995f3bd1302e1b260cbaf1c)<br>[native Windows verification results](https://github.com/mojomast/rizzdaw/blob/70929f6aad7bcaad0995f3bd1302e1b260cbaf1c/docs/handoff/nl1-windows-verification-results.md)<br>[Rune focus-budget static analysis](https://github.com/mojomast/rizzdaw/blob/70929f6aad7bcaad0995f3bd1302e1b260cbaf1c/docs/evidence/nl1-windows/rune-focus-budget-analysis.md) |
| package-assets-091 | Package content CR and asset/smoke checkers | passed | Release Engineering Agent | task/091-package-assets · 3c96efe341df55b72b0732dbd0b4313ab8b87584 | Accepted as release-engineering input; integrator approval still required for package script changes | [packaging handoff](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7812672292)<br>[transfer confirmation](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7816602685) |
| project-compat-091 | 0.9.0 to 0.9.1 project-compatibility checker | passed | Release Engineering Agent | task/091-project-compat · 844703e15c632d7dabd25f36e5a070ba52aa088c | Accepted as release-engineering input | [compatibility and clean-install handoff](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7813490841)<br>`docs/evidence/091-project-compat.md` |
| forge-save-as-091 | Forge Save As and Collect fixes | in_progress | Linux coordinator | task/091-forge-save-as · bcaeda37fe6094c17160997471f6858061c53f94 | Expected release input; final integration decision pending | [Windows cloud scripted 3/3 result](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7815916280) |
| transport-recovery-091 | Transport recovery across device-rate replacement | in_progress | Linux coordinator | task/091-transport-recovery · 3c40147587ab542ff9183dd1e73e3717b0cb7f62 | Expected release input; final integration decision pending | [expanded transport verification request](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7815896280)<br>[Windows Verification claim](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7816605072) |
| forge-plugin-vst3 | Independent Forge VST3 adapter | in_progress | Forge Plugin Agent | task/forge-plugin · fb6638705d4abb16f6aa50668c73f6fef87a1f18 | Not a RizzDAW 0.9.1 dependency; independent future distribution track | [Forge VST3 PR](https://github.com/mojomast/rizzdaw/pull/6)<br>[Forge plugin integration contract](https://github.com/mojomast/rizzdaw/blob/task/forge-plugin/docs/forge-plugin-integration.md)<br>[current Forge integration contract](https://github.com/mojomast/rizzdaw/blob/fb6638705d4abb16f6aa50668c73f6fef87a1f18/docs/forge-plugin-integration.md) |

## Artifacts and checksums

| ID | Artifact | Status | Owner | SHA-256 | Evidence |
| --- | --- | --- | --- | --- | --- |
| artifact-090-windows-zip | Released rizzdaw-0.9.0-windows-x64.zip baseline | passed | Windows integrator | 657779a9fe83549ad8e3fd63e00fe8828c82ebb4d1a13cd854d485f7c54d7592 | [0.9.0 release assets](https://github.com/mojomast/rizzdaw/releases/tag/v0.9.0)<br>`docs/handoff/audit_release_tree.py` |
| artifact-091-windows-zip | Candidate rizzdaw-0.9.1-windows-x64.zip | pending | Windows integrator | — | — |
| artifact-091-sha256sums | Candidate SHA256SUMS.txt | pending | Windows integrator | — | — |
| artifact-091-executables | Candidate rizzdaw.exe and rizzdaw-cli.exe pair | pending | Windows integrator | — | — |

## Artifact requirements

| ID | Requirement | Gate | Status | Owner | Evidence |
| --- | --- | --- | --- | --- | --- |
| artifact-desktop-cli | Desktop and CLI executables are present, distinct and executable from the same directory | existing_gate | pending | Windows integrator | [0.9.0 install contract](https://github.com/mojomast/rizzdaw/releases/tag/v0.9.0) |
| artifact-licenses-notices | LICENSE-MIT, LICENSE-APACHE and complete THIRD_PARTY_LICENSES.md are shipped | existing_gate | pending | Windows integrator | `docs/packaging.md` |
| artifact-runtime-independence | Packaged applications operate independently of the development checkout | existing_gate | pending | Windows Verification Agent | [0.9.1 ownership map package extraction requirement](https://github.com/mojomast/rizzdaw/blob/task/091-team-handoff/docs/handoff/091-ownership.md) |
| artifact-factory-presets | Factory catalogue, media, presets, templates and example projects are complete | existing_gate | in_progress | Release Engineering Agent | `docs/handoff/check_091_assets.py`<br>[package handoff reports 303 factory paths checked in a Git export](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7812672292) |
| artifact-forge-styles-schemas | Forge resources, Prism Relay, minimal/dubstep style definitions, six schemas and linked guides are packaged | recommendation | in_progress | Windows integrator | `docs/changes/CR-draft-091-package.md` |
| artifact-no-dev-content | No source generators, test tools, caches, renders, developer paths, credentials or internal-only evidence are distributed | recommendation | failed | Windows integrator | `docs/evidence/091-release-tree-audit.md` |
| artifact-version-consistency | Workspace, CLI, desktop, release notes, manifest and archive names all report 0.9.1 | existing_gate | failed | Windows integrator | git grep of Cargo.toml on preview, windows-rune and package branches<br>`docs/handoff/smoke_091_cli.py`<br>`docs/handoff/check_release_version.py`<br>python3 -B docs/handoff/check_release_version.py 0.9.1 --root . exited 1 with workspace/desktop/cli source versions at 0.9.0 |
| artifact-checksums | ZIP, executables and verification manifests have retained SHA-256 checksums | existing_gate | pending | Release Engineering Agent | [0.9.0 SHA256SUMS asset](https://github.com/mojomast/rizzdaw/releases/tag/v0.9.0)<br>`docs/handoff/build_release_manifest.py`<br>`docs/evidence/091-release-manifest-0.9.0.json` |
| artifact-content-manifest-automation | Content-addressed payload manifests can be generated and compared across ZIPs, extracted trees and rebuilds | recommendation | passed | Release Engineering Agent | `docs/handoff/build_release_manifest.py`<br>`docs/evidence/091-release-manifest-0.9.0.json`<br>both inputs produced payload SHA-256 880a644a2979a73724248ad687f48f024e2712d8b07b03d05b6e88447c61ae96 for 491 files |
| artifact-config-defaults | No developer-specific configuration or user data is included; first-run defaults are created outside the package | recommendation | in_progress | Release Engineering Agent | `docs/handoff/audit_release_tree.py` |

## Verification matrix

| ID | Requirement | Gate | Status | Owner | Evidence |
| --- | --- | --- | --- | --- | --- |
| verify-windows-full-gate | Full native Windows repository gate passes on the selected candidate | existing_gate | pending | Windows Verification Agent | [required gate in Windows verification guide](https://github.com/mojomast/rizzdaw/blob/23ace27e9bb7c2f52fcb9fc8d65970cfefa3d063/docs/handoff/windows-verification.md) |
| verify-fault-injection | rizz-persist fault-injection suite passes separately on native Windows | existing_gate | pending | Windows Verification Agent | [required separate fault-injection run](https://github.com/mojomast/rizzdaw/blob/23ace27e9bb7c2f52fcb9fc8d65970cfefa3d063/docs/handoff/windows-verification.md) |
| verify-assets-extracted | check_091_assets.py passes against the exact extracted candidate ZIP | recommendation | pending | Windows Verification Agent | [checker ready but release ZIP pending](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7812672292) |
| verify-clean-install-smoke | smoke_091_cli.py passes from a fresh extraction outside the checkout with version 0.9.1 | recommendation | pending | Windows Verification Agent | [smoke checker handoff](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7813490841) |
| verify-cross-version-compat | check_091_compat.py passes on Windows using the released 0.9.0 CLI and candidate CLI on one host | recommendation | pending | Windows Verification Agent | `docs/evidence/091-project-compat.md` |
| verify-transport-recovery | Expanded transport recovery pin passes 17/17 on native Windows MSVC | existing_gate | in_progress | Windows Verification Agent | [expanded transport request](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7815896280)<br>[Windows Verification claim](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7816605072) |
| verify-save-collect-interactive | Interactive moved-project, Save As, Collect, Undo/Redo, offline-media and trusted-open checks pass on Windows desktop | existing_gate | pending | Windows integrator | [scripted 3/3 passed but manual sequence remains open](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7815916280) |
| verify-physical-audio | Physical device-rate switching, Stop during verification, reconnect, playback and rollback limitations are exercised on hardware | existing_gate | pending | Windows integrator | [manual checks retained by Windows integrator](https://github.com/mojomast/rizzdaw/blob/task/091-team-handoff/docs/handoff/091-ownership.md) |
| verify-windows-gpu-snapshots | Seven Windows GPU snapshot differences are resolved or explicitly accepted by the owner | existing_gate | blocked | Windows integrator | [ownership map records seven open Windows GPU differences](https://github.com/mojomast/rizzdaw/blob/task/091-team-handoff/docs/handoff/091-ownership.md) |
| verify-desktop-launch | Desktop launches from the extracted package without the source checkout, including factory samples, Forge audition and first-run creation | existing_gate | pending | Windows integrator | `docs/changes/CR-draft-091-package.md` |
| verify-upgrade-rollback | Upgrade and safe-rollback behavior is documented with tested limitations | recommendation | pending | Release Engineering Agent | — |
| verify-release-notes | Release notes and known limitations are generated only from verified changes and evidence | recommendation | in_progress | Release Engineering Agent | `docs/handoff/091-readiness.json` |

## Dependencies and licensing

| ID | Requirement | Gate | Status | Owner | Evidence |
| --- | --- | --- | --- | --- | --- |
| dep-cargo-deny | cargo deny licenses, advisories, bans and sources pass for the selected candidate | existing_gate | in_progress | Windows Verification Agent | [Linux preview reported dependency checks passed](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7793563576)<br>`deny.toml` |
| dep-inventory-automation | Machine-readable dependency/license inventory can be generated for the release binaries | recommendation | passed | Release Engineering Agent | `docs/handoff/inventory_dependencies.py`<br>`docs/evidence/091-dependency-inventory.md` |
| dep-cargo-about | cargo about notices cover the shipping dependency graph and required crates | existing_gate | pending | Windows integrator | `scripts/package.ps1` |
| dep-bundled-assets | Inter, JetBrains Mono and Lucide notices remain bundled and complete | existing_gate | pending | Windows integrator | `scripts/package.ps1` |
| dep-mpl-source | MPL-2.0 source-availability and unmodified-dependency obligations are reviewed before distribution | recommendation | pending | Release Engineering Agent | `docs/packaging.md` |
| dep-vst3-trademark-license | Future Forge VST3 distribution includes Steinberg/license/trademark review and required notices | recommendation | in_progress | Forge Plugin Agent | [Forge plugin dependency decision](https://github.com/mojomast/rizzdaw/blob/task/forge-plugin/docs/forge-plugin-integration.md) |

## Known defects

| ID | Defect | Gate | Status | Owner | Impact | Evidence |
| --- | --- | --- | --- | --- | --- | --- |
| defect-factory-generators-in-090-package | Released 0.9.0 ZIP includes examples/factory/generate.py, score.py and sound.py source generators | recommendation | failed | Windows integrator | Ships development-only generator code and unnecessary scipy/numpy assumptions in the user package; must not carry forward into 0.9.1 | `docs/evidence/091-release-tree-audit.md` |
| defect-package-missing-091-content | Current packaging script omits 0.9.1 Forge/routing/modulation/listen guides, six schemas, Prism Relay and style packs | recommendation | failed | Windows integrator | Offline help and documented CLI examples are incomplete in the proposed candidate content | `docs/changes/CR-draft-091-package.md` |
| defect-version-not-bumped | Candidate input branches still report workspace version 0.9.0 | existing_gate | failed | Windows integrator | The 0.9.1 smoke checker rejects the candidate CLI before a version bump | [package handoff notes pre-bump version failure](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7813490841) |
| defect-rune-focus-budget | Rune focus/composite keyboard remediation is underway; final native acceptance is pending | existing_gate | in_progress | Windows integrator | Conditional release defect if Rune is selected as the 0.9.1 frontend; remediation commits exist but do not replace pinned native verification | [Windows tree_check remediation and remaining structural failure](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7816509366)<br>[Linux independent Notes/Arrange probe](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7816464593)<br>[arrange focus-budget remediation commit](https://github.com/mojomast/rizzdaw/commit/70929f6aad7bcaad0995f3bd1302e1b260cbaf1c)<br>[Rune focus-budget static analysis](https://github.com/mojomast/rizzdaw/blob/70929f6aad7bcaad0995f3bd1302e1b260cbaf1c/docs/evidence/nl1-windows/rune-focus-budget-analysis.md) |
| defect-windows-gpu-diffs | Seven Windows GPU snapshot differences confined to the mixer toolbar strip need a fix or re-baseline decision | existing_gate | blocked | Windows integrator | Blocks visual acceptance of the NL1 candidate unless fixed or explicitly accepted/re-baselined as intentional | [ownership map open GPU differences](https://github.com/mojomast/rizzdaw/blob/task/091-team-handoff/docs/handoff/091-ownership.md)<br>[native Windows verification results](https://github.com/mojomast/rizzdaw/blob/70929f6aad7bcaad0995f3bd1302e1b260cbaf1c/docs/handoff/nl1-windows-verification-results.md) |
| defect-forge-msvc-prior-compile | Earlier Forge VST3 combined pin failed MSVC test compilation with six E0308 errors and zero tests executed | informational | in_progress | Forge Plugin Agent | Does not block RizzDAW 0.9.1 unless the integrator includes Forge VST3; native verification of fixed pin is in progress | [original zero-test MSVC failure](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7815977755)<br>[Windows Verification claim for fixed pin](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7816605423) |

## Deferred features

| ID | Feature | Gate | Status | Owner | Reason | Evidence |
| --- | --- | --- | --- | --- | --- | --- |
| deferred-additional-genres | Additional genre packs and their listening/capture work | informational | explicitly_deferred | Linux coordinator | Owner priority change: preserve G2-G5 branches and evidence; keep Pressure Lock as the production fixture | [owner priority change](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7812447097) |
| deferred-forge-vst3-dependency | Forge VST3 as a RizzDAW release dependency | informational | explicitly_deferred | Forge Plugin Agent | The plugin develops independently unless the integrator explicitly includes it in the candidate | [Windows verification guide](https://github.com/mojomast/rizzdaw/blob/23ace27e9bb7c2f52fcb9fc8d65970cfefa3d063/docs/handoff/windows-verification.md) |
| deferred-linux-package | Packaged verified Linux x86-64 desktop release | informational | explicitly_deferred | Windows integrator | Linux is tested from source but not yet a packaged verified target | `README.md` |
| deferred-macos-installer-update | macOS support, installer, file association and auto-update | informational | explicitly_deferred | Windows integrator | Future roadmap items outside the 0.9.1 portable Windows ZIP scope | `docs/SPEC.md` |

## Release blockers and action map

| ID | Blocker | Gate | Status | Owner | Impact | Recommended resolution | Required verification | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| candidate-not-selected | No 0.9.1 frontend, integration commit or candidate tree is selected | existing_gate | blocked | Windows integrator | No authoritative artifact can be built or verified | Windows integrator publishes the intended frontend, source revision, merge parents/tree and included-feature decision | Release Engineering records the exact commit/tree and all verification is tied to it | [ownership map says no RC selected](https://github.com/mojomast/rizzdaw/blob/task/091-team-handoff/docs/handoff/091-ownership.md) |
| version-not-bumped | Workspace and packaged CLI version are not yet 0.9.1 | existing_gate | blocked | Windows integrator | Candidate fails the release smoke version check before other validation | Integrator applies the release version bump in the selected candidate | rizzdaw-cli --version reports rizzdaw-cli 0.9.1 from the extracted package | [pre-bump staging correctly failed the version check](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7813490841)<br>`docs/handoff/check_release_version.py`<br>python3 -B docs/handoff/check_release_version.py 0.9.1 --root . exited 1 with workspace/desktop/cli source versions at 0.9.0 |
| package-script-not-updated | Integrator-owned package script has not yet applied the 0.9.1 content CR or excluded development generators | recommendation | blocked | Windows integrator | Release ZIP would miss user-facing 0.9.1 assets and repeat the 0.9.0 generator contamination | Apply or consciously reject CR-draft-091-package and add generator exclusions; keep root/scripts ownership with integrator | audit_release_tree.py, check_091_assets.py and smoke_091_cli.py pass on the exact extracted ZIP | `docs/changes/CR-draft-091-package.md`<br>`docs/evidence/091-release-tree-audit.md` |
| windows-candidate-gate-missing | No selected candidate has passed the full native Windows gate and fault-injection suite | existing_gate | blocked | Windows Verification Agent | Release cannot be considered publication-ready | Run scripts/check.ps1 and cargo test --locked -p rizz-persist --features fault-injection on the exact integrated candidate | Pinned Windows report with commit/tree, toolchain, commands, exits and pass/fail/ignored counts | [Windows verification first assignments](https://github.com/mojomast/rizzdaw/blob/23ace27e9bb7c2f52fcb9fc8d65970cfefa3d063/docs/handoff/windows-verification.md)<br>[native Windows verification results](https://github.com/mojomast/rizzdaw/blob/70929f6aad7bcaad0995f3bd1302e1b260cbaf1c/docs/handoff/nl1-windows-verification-results.md) |
| expanded-transport-windows-pending | Expanded transport recovery pin 3c401475 still needs native MSVC execution | existing_gate | in_progress | Windows Verification Agent | Audio reliability fixes are not release-verified on Windows | Complete the already claimed isolated 17-case MSVC run | 17/17 replacement tests including delayed paged case, plus physical-device follow-up by integrator | [Windows Verification claim](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7816605072) |
| manual-desktop-hardware-open | Interactive Save As/Collect, physical audio switching, mixed-DPI scaling and real-speaker listening remain unverified | existing_gate | blocked | Windows integrator | Headless and scripted evidence cannot establish these desktop/hardware behaviors | Windows integrator performs the remaining manual checklist on the selected candidate, including mixed-DPI displays; preserve the partial multi-monitor evidence separately | Dated interactive evidence with project copies, device rates, display scale and artifacts preserved | [manual checks retained by Windows integrator](https://github.com/mojomast/rizzdaw/blob/task/091-team-handoff/docs/handoff/091-ownership.md)<br>[J8 multi-monitor evidence](https://github.com/mojomast/rizzdaw/blob/70929f6aad7bcaad0995f3bd1302e1b260cbaf1c/docs/evidence/nl1-windows/j8-multimonitor.md) |
| release-zip-missing | No candidate ZIP, SHA256SUMS or exact artifact checksums exist | existing_gate | blocked | Windows integrator | Clean-install, compatibility, contamination and artifact-completeness checks cannot be tied to the release artifact | Build the package only after candidate and packaging content are selected; publish hashes to Release Engineering before any release | Fresh extraction outside checkout passes audit, asset, smoke and compatibility checks tied to the exact ZIP SHA-256 | — |
| rune-visual-keyboard-open | Conditional Rune visual/keyboard acceptance awaits native verification of focus remediation | existing_gate | in_progress | Windows integrator | Blocks Rune as release frontend unless fixed or another frontend is selected | Verify forward/reverse Notes traversal, composite focus behavior and the seven GPU differences at the current Rune pin, or explicitly choose another frontend/owner acceptance | Native Windows capture/tree_check, snapshot and keyboard evidence on the selected candidate | [remaining tree_check structural failure](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7816509366)<br>[Linux Notes/Arrange probe](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7816464593)<br>[arrange focus-budget remediation commit](https://github.com/mojomast/rizzdaw/commit/70929f6aad7bcaad0995f3bd1302e1b260cbaf1c)<br>[Rune focus-budget static analysis](https://github.com/mojomast/rizzdaw/blob/70929f6aad7bcaad0995f3bd1302e1b260cbaf1c/docs/evidence/nl1-windows/rune-focus-budget-analysis.md)<br>[native Windows verification results](https://github.com/mojomast/rizzdaw/blob/70929f6aad7bcaad0995f3bd1302e1b260cbaf1c/docs/handoff/nl1-windows-verification-results.md) |

## Forge VST3 distribution preparation

| Field | Value |
| --- | --- |
| Status | in_progress |
| RizzDAW 0.9.1 dependency | no |

| ID | Requirement | Gate | Status | Owner | Evidence |
| --- | --- | --- | --- | --- | --- |
| forge-independent-versioning | Independent Forge product/version metadata and upgrade semantics are defined | recommendation | pending | Forge Plugin Agent | — |
| forge-vst3-bundle-layout | Windows and Linux .vst3 bundle layout, identifiers and installation/uninstall behavior are specified | recommendation | in_progress | Forge Plugin Agent | [staged bundle and integration contract](https://github.com/mojomast/rizzdaw/blob/task/forge-plugin/docs/forge-plugin-integration.md) |
| forge-stable-ids | Stable class and host parameter IDs remain append-only with regression coverage | existing_gate | in_progress | Forge Plugin Agent | [stable host parameter contract](https://github.com/mojomast/rizzdaw/blob/task/forge-plugin/docs/forge-plugin-integration.md)<br>[current stable ID and automation contract](https://github.com/mojomast/rizzdaw/blob/fb6638705d4abb16f6aa50668c73f6fef87a1f18/docs/forge-plugin-integration.md) |
| forge-native-windows-execution | Native Windows MSVC build, scan, notes, automation and state reload pass in a named host | existing_gate | in_progress | Windows Verification Agent | [Windows Verification Forge claim](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7816605423) |
| forge-parity-matrix | Complete native-versus-plugin parity matrix and release-performance evidence exist | existing_gate | pending | Forge Plugin Agent | [parity contract marks complete M3 matrix future work](https://github.com/mojomast/rizzdaw/blob/task/forge-plugin/docs/forge-plugin-integration.md) |
| forge-presets-resources | Factory presets, wavetable recipe versioning and resource distribution restore sessions exactly | recommendation | in_progress | Forge Plugin Agent | [integration contract notes recipe fingerprinting gap](https://github.com/mojomast/rizzdaw/blob/task/forge-plugin/docs/forge-plugin-integration.md)<br>[immutable factory program-list implementation](https://github.com/mojomast/rizzdaw/blob/fb6638705d4abb16f6aa50668c73f6fef87a1f18/docs/forge-plugin-integration.md) |
| forge-licensing-notices | Forge dependency licenses, Steinberg trademark rules and third-party notices are inventoried for distribution | recommendation | in_progress | Release Engineering Agent | [dependency decision in integration contract](https://github.com/mojomast/rizzdaw/blob/task/forge-plugin/docs/forge-plugin-integration.md) |
| forge-plugin-validation | pluginval plus at least one full external DAW workflow validate the distributed artifact | recommendation | in_progress | Forge Plugin Agent | [integration contract says external DAW validation has not run](https://github.com/mojomast/rizzdaw/blob/task/forge-plugin/docs/forge-plugin-integration.md)<br>[pluginval strictness-5 evidence](https://github.com/mojomast/rizzdaw/blob/fb6638705d4abb16f6aa50668c73f6fef87a1f18/docs/forge-plugin-integration.md) |
| forge-signing-packaging | Signing, packaging, upgrade, uninstall and platform-specific distribution requirements are decided | recommendation | pending | Windows integrator | — |
