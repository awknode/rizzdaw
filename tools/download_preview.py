#!/usr/bin/env python3
"""Generate a local, static download page from the approved release receipt only."""
import argparse
from html import escape
import json
from pathlib import Path
import sys

REPO = 'https://github.com/mojomast/rizzdaw'
TAG = 'v0.9.2'
RELEASE = 491603601
ZIP = 'rizzdaw-0.9.2-windows-x64.zip'
SUMS = 'SHA256SUMS.txt'
ASSETS = {
    ZIP: (89326901, '7f3bbf1c3b880ff3817e20a7ad33da2bc1e08051b0a373f8d6972b0755965c33'),
    SUMS: (96, 'c123bce4de4ed72ffcf44f73f118d7375a3c9262294db1badb13d9e89fd6204c'),
}


def url(name):
    return f'{REPO}/releases/download/{TAG}/{name}'


def validate(release):
    if (release['id'] != RELEASE or release['tag_name'] != TAG or release['draft'] is not False
            or release['prerelease'] is not False or not release['published_at']):
        raise ValueError('release is not the approved stable release')
    assets = release['assets']
    if len(assets) != len(ASSETS) or {a['name'] for a in assets} != ASSETS.keys():
        raise ValueError('unexpected asset set')
    for asset in assets:
        name = asset['name']
        size, digest = ASSETS[name]
        if (asset['state'] != 'uploaded' or asset['size'] != size or asset['digest'] != 'sha256:' + digest
                or asset['browser_download_url'] != url(name)):
            raise ValueError('asset does not match release receipt: ' + name)


def render(release):
    validate(release)
    # Never interpolate remote names, descriptions, links, or private build records.
    rows = [('Windows x64', 'Windows 10 or 11 · WASAPI', 'Download Studio 0.9.2', url(ZIP)),
            ('Linux x86-64', 'Build from source', 'View source', f'{REPO}/tree/{TAG}'),
            ('macOS', 'Apple silicon and Intel', 'No public build', None)]
    cards = []
    for platform, detail, action, target in rows:
        link = f'<a href="{target}">{escape(action)}</a>' if target else f'<span>{escape(action)}</span>'
        cards.append(f'<article><h3>{escape(platform)}</h3><p>{escape(detail)}</p>{link}</article>')
    return f'''<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="robots" content="noindex"><title>RizzDAW · Downloads</title>
<style>
*{{box-sizing:border-box}}body{{margin:0;background:#090a0c;color:#c2c5ce;font:1rem/1.6 system-ui,sans-serif}}
main{{max-width:68rem;margin:auto;padding:clamp(1rem,5vw,4rem);overflow-wrap:anywhere}}
h1,h2,h3,strong{{color:#f7f5f3;line-height:1.15}}h1{{font-size:clamp(2.3rem,7vw,5rem);letter-spacing:-.05em}}
section{{margin:3rem 0}}.cards{{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,16rem),1fr));gap:1rem}}
article{{background:#16181d;border:1px solid #373940;padding:1.4rem;border-radius:1rem}}h3{{margin-top:0}}
a,b{{color:#ff8056}}a:focus-visible{{outline:3px solid white;outline-offset:4px}}code{{white-space:normal}}
</style></head><body><main><b>RizzDAW / Downloads</b><h1>RizzDAW Studio</h1>
<p>Record, arrange and mix. Studio includes the Forge instrument.</p>
<div class="cards">{''.join(cards)}</div>
<section><h2>Install on Windows</h2>
<p>Check the ZIP with <code>Get-FileHash .\\{ZIP} -Algorithm SHA256</code>. Compare the full result with the
<a href="{url(SUMS)}">checksum</a> before extracting.</p><code>{ASSETS[ZIP][1]}</code>
<p>Extract everything to a new writable folder. Start <strong>studio.exe</strong>, select an output in Settings
and try Afterglow at low volume. Keep your previous installation and projects with their media.</p>
<a href="{REPO}/releases/tag/{TAG}">Release notes</a> · <a href="tutorial.html">Make your first song</a></section>
<section><h2>Forge VST3</h2><p>The separate instrument for VST3 hosts has no public download yet.
To play Forge in Studio, open the instrument in your project. No plug-in installation is required.</p></section>
</main></body></html>'''


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path, help='new preview HTML file; release JSON comes from stdin')
    args = parser.parse_args()
    try:
        page = render(json.load(sys.stdin))
        with args.output.open('x', encoding='utf-8') as handle:
            handle.write(page)
    except (KeyError, ValueError, OSError, TypeError) as exc:
        parser.error(str(exc))
