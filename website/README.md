# RizzDAW website

The site is a static build of the RizzDAW 0.1.0 feature catalog, ten tutorials,
native screenshots, an original audio player and two downloadable project packs.
Everything is served locally. No analytics, external scripts or runtime service.

## Preview

From a checkout that includes the `docs/screenshots` and `examples` folders, run:

```sh
cd website
python3 build.py
python3 -m http.server --bind 127.0.0.1 --directory dist 4188
```

Use Python 3.10+ and open `http://127.0.0.1:4188/`. Publish **only** `dist/`.
The header, FAQ, release dialog and page templates live in `build.py`.
`content/features.json` and `content/guides.json` supply the catalog and tutorials.
`content/night-market.json` adds the featured lesson, song metadata and playback
cues in seconds. To illustrate a step, give it a PNG basename under `image`,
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

## Publishing 0.1.0

The site links to the `v0.1.0` source archive, versioned build instructions
and Windows verification report. The packaging report documents a local
Windows build; the public tag currently provides only source archives.
Before adding a binary, download the public asset and verify its checksum
against the packaging evidence. Update the release dialog, FAQ and homepage
in `build.py`, rebuild and verify both the homepage and a tutorial on mobile.
For future releases, change `VERSION` and review all version-specific copy.

## Assets

Original artwork: waveform mark, signal field, social preview and four covers.
Self-hosted fonts: Manrope ExtraBold from Google Fonts, Inter and JetBrains Mono
from the desktop assets, subset as WOFF2. The corresponding SIL OFL texts are
in `media/fonts/`.
