# RizzDAW website

The homepage introduces the upcoming Studio 0.9.2. The Paper Satellites lesson
requires Studio. The available download is v0.9.0 Classic. `classic.html` keeps
the current feature catalog, eleven lessons, ten demos and six project packs.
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
The Studio pages and four approved screenshots live in `preview-092/`.
`build.py` publishes them at the root, externalizes tutorial styles for the
production CSP, and builds the Classic pages. Use a fresh output directory.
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

## Updating downloads

The site links directly to the official `v0.9.0` Windows x64 ZIP and
`SHA256SUMS.txt` on GitHub Releases. Linux users build from the tagged source.
For a new version, verify the public ZIP against both the published checksum
and the packaging evidence. Update `VERSION`, `PACKAGE_INFO`, platform links
and release copy in `build.py` and `preview-092/`, then rebuild and verify the
homepage, tutorial, upgrade guidance, README and Classic download dialog on
desktop and mobile. Keep Classic instructions paired with their actual binary.

## Assets

Original artwork: waveform mark, signal field, social preview and ten covers.
Self-hosted fonts: Manrope ExtraBold from Google Fonts, Inter and JetBrains Mono
from the desktop assets, subset as WOFF2. The corresponding SIL OFL texts are
in `media/fonts/`.
