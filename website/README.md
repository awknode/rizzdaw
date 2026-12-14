# RizzDAW website

The site includes the RizzDAW 0.8.3 feature catalog, tutorials, an illustrated
Inspire tour, ten playable demos and six downloadable packs. The Windows
download stays pinned to v0.8.3. The core preview links to an exact Linux
source revision and its measurements, independently of the release tag.
Everything is served locally. No analytics, external scripts or runtime service.

## Preview

From a checkout that includes the `docs/screenshots` and `examples` folders, run:

```sh
cd website
python3 build.py
python3 -m http.server --bind 127.0.0.1 --directory dist 4188
```

Use Python 3.10+ and open `http://127.0.0.1:4188/`. Publish **only** `dist/`.
For the temporary subdirectory site, use `python3 build.py --base-url
http://daw.rizz.click/rizzdaw/` for matching metadata and sitemap URLs.
Rebuild without that option for the permanent HTTPS site.
The header, FAQ, release dialog and page templates live in `build.py`.
`content/features.json` and `content/guides.json` supply the catalog and tutorials.
`content/preview.json` supplies the feature tour, screenshot captions, exercises
and source guide links for `inspire.html`. `content/songs.json` comes from the
factory render script. See [AUDIO.md](AUDIO.md) before adding new songs.
`content/showcase.json` supplies the session notes, screenshot descriptions
and seek targets on `showcase.html`. `content/masters.json` records the tempo,
track count and playback duration from rendering the three projects. Run
`python3 website/check_showcase.py --cli target/debug/rizzdaw-cli` at the
repository root after building the site to check the packed sessions.
`content/night-market.json` adds the featured lesson, song metadata and playback
cues in seconds. `content/production.json` continues the same project with six
production exercises. The homepage topic links follow their step order. The
`production-*.png` images are Linux desktop captures from `de48e14`, taken
at 1440×960 with null audio and cropped to the relevant controls.
To illustrate a step, give it a PNG basename under `image`,
an `alt` description and a `caption` explaining what to check. The publishing
script reads original dimensions and includes only referenced screenshots in
a clean build. Build in a clean checkout to avoid including local sample files.
The source for each step is the desktop application and its user guides. See
[AUDIO.md](AUDIO.md) for rendering the songs and reproducing the archive.

## Hosting on daw.rizz.click

The intended host is Debian with a running nginx, Certbot, systemd and DNS for
`daw.rizz.click`. From the host shell, after the site has been built:

```sh
sudo bash deploy.sh
```

The script expects host administrator rights. It copies only static files to a
versioned release under `/var/www/daw.rizz.click`, serves an HTTP challenge
for this hostname, uses Certbot's webroot mode, validates nginx, reloads it,
then verifies both local and public HTTPS against the generated HTML. It
refuses to replace an unrelated virtual host. Keep previous releases until
the current one is verified. The preliminary `/rizzdaw/` path on this domain
redirects to `/` after activation. Remove the temporary web-root copy separately
after verifying that no other project uses it.

## Publishing a release

The site links directly to the official `v0.8.3` Windows x64 ZIP and
`SHA256SUMS.txt` on GitHub Releases. Linux users build from the tagged source.
For a new version, verify the public ZIP against both the published checksum
and the packaging evidence. Update `VERSION`, `PACKAGE_INFO`, platform links
and release copy in `build.py`. Update the Windows report and review the
preview section for newly shipped features. Rebuild and verify the homepage and
the Get RizzDAW dialog on both desktop and mobile.

## Assets

Original artwork: waveform mark, signal field, social preview and ten covers.
Self-hosted fonts: Manrope ExtraBold from Google Fonts, Inter and JetBrains Mono
from the desktop assets, subset as WOFF2. The corresponding SIL OFL texts are
in `media/fonts/`.
