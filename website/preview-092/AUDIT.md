# 0.9.2 website preview · review notes

Open `index.html` directly from this folder. Keep the parent `website/mark.svg`, `website/media/signal.webp` and `website/media/fonts/` in place. The companion `tutorial.html` is a separate contribution. No publisher step is needed. The production generator writes `website/dist/` and does not include this directory.

## Live read-only audit · 21 December

`https://daw.rizz.click/` returned “RizzDAW — Free, open-source music production” with a 0.8.3 Windows x64 GitHub ZIP link. `https://daw.rizz.click/night-market.html` returned “Take apart Night Market”, a six-step song deconstruction. Paper Satellites teaches a different journey from Empty to four stems. The new Forge walk uses the Studio Browser and direct MIDI, replacing the older frontend’s CLI-backed print instructions. Retain old lessons with version labels pending validation.

## Source audit at `05c1b29b`

- `website/README.md` still describes 0.1.0. `website/build.py` targets 0.8.3 (58 MB), references Signal evidence and describes the earlier Inspire tour as a newer preview. The root `README.md` and `docs/STATUS.md` identify a Windows-verified 0.9.0 release. None establishes 0.9.2 package metadata. This audit covers the checked-in source, not the live site.
- `website/content/night-market.json` plus nine `guides.json` entries drive ten lessons. They teach useful tasks with listening cues, project packs and older captures. The six `features.json` categories omit Forge. The generated `wobble.html` in `build.py` does teach Forge and Pressure Lock, but as an NL1 development lesson, separate from the main tutorial list. Its four-speed diagram describes one beat per speed; the starter uses a whole bar per speed. The new landing page starts with one fixed pulse and distinguishes audition, Apply, playback and trusted reopening.
- Existing song players, archived packs and artwork are a separate catalog. The preview uses the website’s brand mark, decorative signal field and locally licensed fonts only. Its inline rhythm illustration is instructional, not a capture. No approved, version-identified 0.9.2 Studio screenshots were established. Evidence snapshots and legacy lesson images are not substitutes.

## Claim checks and open items

- Forge: `docs/forge.md`, `docs/forge-playback.md`, `docs/modulation.md`, `apps/rizzdaw/src/app/library/actions/tests.rs`, `crates/rizz-ui/src/views/forge/tests.rs`. The historical preset figures are from `docs/evidence/T-282-review-linux.md` at `0d377bf`. They describe measured renders, not a promise of real-time performance.
- The production baseline comes from `docs/STATUS.md`, `docs/flow-print.md`, `docs/evidence/windows-production-083.md` and `docs/evidence/windows-core-090.md`. `docs/handoff/nl1-windows-verification-results.md` records work on an earlier preview with a local fix and open issues. It is not 0.9.2 release evidence.
- Windows requirements and portable setup are from the root `README.md` for 0.9.0. The 1920×1080 recommendation is guidance for the workspace. Before publication, check the actual 0.9.2 release notes, target systems, archive layout, signing, filename, byte size and checksum, then exercise the extracted desktop app and its matching CLI on Windows. Verify the Forge steps, starter bar cues and tutorial against that build. Obtain explicit approval for any new media or screenshots.
