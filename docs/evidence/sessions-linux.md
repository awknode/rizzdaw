# Sessions · Linux and public preview · 2026-12-12

Tasks T-117–T-121 build on Workspace `60f3aea`. No desktop code, project
contract or build dependency changes. [Night Market](../../examples/night-market/README.md)
includes an original score, 38 synthesized recordings, its generator and an
editable RizzDAW project. No third-party music or DAW assets were used.

## Decisions

- [Google procedures](https://developers.google.com/style/procedures),
  [screenshot guidance](https://developers.google.com/style/images) and
  [WAI informative images](https://www.w3.org/WAI/tutorials/images/informative/):
  use an observable outcome for a step, put the relevant screenshot beside
  the action and explain the checkpoint in text. The viewer lets readers
  inspect pixels at actual size and navigate between images.
- [Frequency masking](https://izotope.com/community/blog/what-is-frequency-masking)
  and [loudness normalization](https://support.spotify.com/us/artists/article/loudness-normalization/):
  leave space for the kick in the bass and upper textures, vary the density
  between sections and measure the original and encoded mix for headroom.

## Checks

- `rizzdaw-cli validate` accepted Night Market. `python3 website/encode_session.py
  --cli ../workspace/target/debug/rizzdaw-cli` rendered 2,688,000 frames at
  48 kHz. Native analysis: −15.53 LUFS, −1.97 dBFS sample peak, zero clipped
  samples. FFmpeg `ebur128=peak=true` on the encoded song: −15.7 LUFS and
  −2.1 dBTP. The MP3 decodes to 56 seconds. The generator reproduced the
  original project and WAVs byte for byte on the composer's setup.
- Captured the Workspace binary under Xvfb using null audio. Checked the
  Night Market timeline, individual melody, beat, texture and routing views,
  Afterglow edits, beat entry, six-note melody and PCM24 export. This is
  software verification, not a hardware listening test.
- `python3 website/build.py`, `node --check website/site.js`, `bash -n
  website/deploy.sh` passed. Extracted both archives to a fresh directory,
  verified ZIP integrity and validated and rendered all four projects with
  the CLI. Rebuilt after updating documentation and adding the Mix Map step.
- Compared all 70 static build files with the public HTTP responses. Playwright
  Chromium verified all ten lessons, 32 tutorial images including repeats,
  four tracks, five cue buttons, the image viewer, feature panels and dialogs.
  Checked widths from 320 to 1440 pixels. The release links remain marked
  coming soon. `git diff --check 60f3aea` and the clean-room scan passed.
- `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`
  returned 127 (Windows PowerShell unavailable). No merge. The public copy
  is at `http://daw.rizz.click/rizzdaw/`. HTTPS still presents a mismatched
  certificate; `bash website/deploy.sh` refused to proceed without host
  nginx write access. See [deployment](../../website/README.md).
