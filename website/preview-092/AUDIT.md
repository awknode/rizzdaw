# 0.9.2 website preview · review notes

Open `index.html` directly from this folder. Keep the parent `website/mark.svg`, `website/media/signal.webp`, `website/media/audio/gravity.mp3` and `website/media/fonts/` in place. No publisher step is needed. The production generator writes `website/dist/` and does not include this directory.

## Live read-only audit · 21 December

`https://daw.rizz.click/` returned “RizzDAW — Free, open-source music production” with a 0.8.3 Windows x64 GitHub ZIP link. `https://daw.rizz.click/night-market.html` returned “Take apart Night Market”, a six-step song deconstruction. Paper Satellites teaches a different journey from Empty to four stems. The new Forge walk uses the Studio Browser and direct MIDI, replacing the older frontend’s CLI-backed print instructions. Retain old lessons with version labels pending validation.

## Source audit at `05c1b29b`

- `website/README.md` still describes 0.1.0. `website/build.py` targets 0.8.3 (58 MB), references Signal evidence and describes the earlier Inspire tour as a newer preview. The root `README.md` and `docs/STATUS.md` identify a Windows-verified 0.9.0 release. None establishes 0.9.2 package metadata. This audit covers the checked-in source, not the live site.
- `website/content/night-market.json` plus nine `guides.json` entries drive ten lessons. They teach useful tasks with listening cues, project packs and older captures. The six `features.json` categories omit Forge. The generated `wobble.html` in `build.py` does teach Forge and Pressure Lock, but as an NL1 development lesson, separate from the main tutorial list. Its four-speed diagram describes one beat per speed; the starter uses a whole bar per speed. The new landing page starts with one fixed pulse and distinguishes audition, Apply, playback and trusted reopening.
- The preview uses the website’s brand mark, decorative signal field, locally licensed fonts and one previously published archive recording. Its inline rhythm illustration is instructional, not a capture. No approved, version-identified 0.9.2 Studio screenshots were established. Evidence snapshots and legacy lesson images are not substitutes.

## Claim checks and open items

- [Rune walkthrough](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7914069667) at `5662eda3`, verified running dev-profile `studio` SHA-256 `732da9ba7cb3e0c72ea4111c73caa1b195a0a5c69922269bf4ce0ab1df3eeb18`. Native GUI from Empty through reopen and five aligned 48 kHz PCM24 files, 768,000 frames each, no CLI repair. Use Apply to track after selection, menu fallback for Ctrl+7, zoom-out instead of counting Bar presses, exact ticks and approximate pan. 1920×1080 walkthrough; compact 1000-pixel controls present but smaller. No listening or final Windows certification. Captures are held privately for clearance.
- [Round 8](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7913404410) is a separate exercise at `05c1b29b` on silent Linux. Only measured workflow facts are used. No private media is included.

- The embedded archive demo reuses the existing `website/media/audio/gravity.mp3` in place. `examples/showcase/gravity/README.md` documents the listening map and CC0 1.0 dedication for the composition, arrangement, patches and audio. No evaluation material is used.
- The candidate setup follows `scripts/package.ps1` and `scripts/package-readme.md` in the integrated Desktop tree `5662eda3`, which explicitly distinguish `studio.exe` from the earlier frontend. Verify clean extraction against the finished package.
- Forge: `docs/forge.md`, `docs/forge-playback.md`, `docs/modulation.md`, `apps/rizzdaw/src/app/library/actions/tests.rs`, `crates/rizz-ui/src/views/forge/tests.rs`. The historical preset figures are from `docs/evidence/T-282-review-linux.md` at `0d377bf`. They describe measured renders, not a promise of real-time performance.
- The production baseline comes from `docs/STATUS.md`, `docs/flow-print.md`, `docs/evidence/windows-production-083.md` and `docs/evidence/windows-core-090.md`. `docs/handoff/nl1-windows-verification-results.md` records work on an earlier preview with a local fix and open issues. It is not 0.9.2 release evidence.
- The Windows requirements baseline comes from the root `README.md` for 0.9.0. The 1920×1080 recommendation is guidance for the workspace. Before publication, check the actual 0.9.2 release notes, target systems, archive layout, signing, filename, byte size and checksum, then exercise the extracted desktop app and its matching CLI on Windows. Verify the Forge steps and tutorial against that build. Obtain explicit approval for any new media or screenshots.
- Offline Chromium on both pages at widths 320, 390, 768, 900, 1440 and 1920: no document-level horizontal overflow or page errors; tutorial navigation worked and the archive track reported 113.333333 seconds. Strict html5lib parsing and local asset and fragment checks passed. These are browser checks only.
