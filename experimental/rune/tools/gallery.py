"""Validate Rune screenshots and build an offline comparison gallery."""

import argparse
from dataclasses import dataclass
from html import escape
from pathlib import Path
import sys
from urllib.parse import quote

from PIL import Image, ImageChops, ImageFilter, ImageStat


DEFAULT_DIR = Path(__file__).resolve().parents[3] / "docs/rune/screenshots"
DESIGNS = ("Precision", "Instrument", "Minimal")
SIZES = ((1280, 720), (1920, 1080), (2560, 1440))


@dataclass(frozen=True)
class Capture:
    name: str
    title: str
    size: tuple[int, int]


def load(path, expected):
    with Image.open(path) as image:
        if image.format != "PNG" or image.is_animated:
            raise ValueError("expected a single PNG frame")
        if expected and image.size != expected:
            raise ValueError(f"expected {expected[0]}x{expected[1]}, got {image.width}x{image.height}")
        # Match the gallery's image backdrop; invisible RGB must not count as detail.
        rgba = image.convert("RGBA")
        rgb = Image.new("RGB", image.size, "#0b0d12")
        rgb.paste(rgba, mask=rgba.getchannel("A"))
        return rgb


def tiles(image, cols, rows):
    w, h = image.size
    cols, rows = min(cols, w), min(rows, h)
    for y in range(rows):
        for x in range(cols):
            box = (x * w // cols, y * h // rows, (x + 1) * w // cols, (y + 1) * h // rows)
            yield x, y, image.crop(box)


def guard(image, workspace):
    luma = image.convert("L")
    luma.thumbnail((640, 360), Image.Resampling.BOX)
    contrast = ImageStat.Stat(luma).stddev[0]
    if contrast < 5:
        raise ValueError(f"blank or low contrast (luma deviation {contrast:.2f})")
    if not workspace:
        return

    # Look for detail spread across the viewport, not just a bright title or a gradient.
    edges = ImageChops.subtract(luma.filter(ImageFilter.MaxFilter(3)),
                                luma.filter(ImageFilter.MinFilter(3)))
    active = [(x, y) for x, y, tile in tiles(edges, 6, 4)
              if sum(tile.histogram()[13:]) >= tile.width * tile.height * 0.01]
    cols = len({x for x, _ in active})
    rows = len({y for _, y in active})
    if len(active) < 8 or cols < 4 or rows < 3:
        raise ValueError(f"sparse layout: detail in {len(active)}/24 cells, {cols}/6 columns, {rows}/4 rows")


def compare(image, reference):
    """Report broad colour drift, displaced edges and local losses separately."""
    delta = ImageChops.difference(image, reference)
    mean = sum(ImageStat.Stat(delta).mean) / 3
    r, g, b = delta.split()
    changed = ImageChops.lighter(ImageChops.lighter(r, g), b).point(lambda v: int(v > 16))
    fraction = ImageStat.Stat(changed).mean[0]
    worst, x, y = max((ImageStat.Stat(tile).mean[0], x, y)
                      for x, y, tile in tiles(changed, 16, 9))
    report = f"mean RGB error {mean:.3f}, changed {fraction:.3%}, peak tile {worst:.2%} at ({x},{y})"
    if mean > 1.5 or fraction > 0.005 or worst > 0.20:
        raise ValueError(f"visual regression: {report}")
    return report


HEADER = """<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Rune workspace comparison · RizzDAW</title>
<style>
* { box-sizing: border-box }
html { color-scheme: dark; background: #0b0d12; color: #f0f2f9 }
body { margin: auto; max-width: 112rem; padding: clamp(1rem,4vw,4rem); font: 1rem/1.5 system-ui,sans-serif }
header { border-top: 3px solid #ae96ff; border-image: linear-gradient(90deg,#ad95ff,#ff78aa,#61e3c6) 1;
         padding-block: 2rem 1rem }
.brand { font-weight: 750; color: #c7b6ff; letter-spacing: .13em; text-transform: uppercase }
h1 { margin: .5rem 0; font-size: clamp(2rem,4.5vw,4.25rem); letter-spacing: -.04em; line-height: 1.1 }
p { color: #bac4d7; margin: .75rem 0 1.5rem }
a { color: #c7b6ff; text-underline-offset: .2em }
nav { display: flex; flex-wrap: wrap; gap: .5rem }
nav a, label { padding: .65rem .9rem; background: #191e2b; border-radius: .5rem }
label { cursor: pointer; display: inline-block; color: #f0f2f9 }
input { accent-color: #ad95ff; width: 1.2rem; height: 1.2rem; vertical-align: middle }
a:hover, label:hover, section:target h2 { color: #61e3c6 }
:focus-visible { outline: 3px solid #ffcf78; outline-offset: 4px }
.skip:not(:focus) { position: absolute; clip-path: inset(50%) }
section { padding-block: 1.75rem 1rem }
h2 { display: flex; gap: 1rem; margin: 0 0 1rem; font-size: 1.2rem; align-items: center }
h2::after { content: ''; flex: 1; border-top: 1px solid #364054 }
nav, h2, small { font-variant-numeric: tabular-nums }
.grid { display: grid; grid-template-columns: repeat(3,minmax(0,1fr)); gap: 1.25rem }
#large:checked ~ section .grid { grid-template-columns: minmax(0,1fr) }
.shot { --accent: #c7b6ff; display: block; border: 1px solid #364054; border-radius: .8rem;
        text-decoration: none; color: inherit; background: #161b26; overflow-wrap: anywhere }
.shot:nth-child(3n+2) { --accent: #ff97bb }
.shot:nth-child(3n) { --accent: #61e3c6 }
.shot:hover { border-color: var(--accent) }
.caption { display: flex; justify-content: space-between; align-items: baseline; flex-wrap: wrap;
           padding: .85rem 1rem; gap: .25rem; color: var(--accent) }
small { color: #c6d0e3 }
img { display: block; width: 100%; height: auto; background: #0b0d12; border-radius: 0 0 .8rem .8rem }
footer { margin-top: 2rem }
@media (max-width: 60rem) {
  .grid { grid-template-columns: minmax(0,1fr) }
  #large, label { display: none }
}
</style>
</head>
<body id="top">
<a class="skip" href="#captures">Skip to captures</a>
<header>
<div class="brand">RizzDAW / Rune</div>
<h1>Workspace comparison</h1>
<p>Compare the three designs at each resolution. Open any image for the original PNG.</p>
<nav aria-label="Jump to captures">
"""


def gallery(groups):
    links, sections = [], []
    for anchor, heading, captures in groups:
        links.append(f'<a href="#{anchor}">{heading}</a>')
        sections.append(f'<section id="{anchor}"><h2>{heading}</h2><div class="grid">')
        for capture in captures:
            url = quote(capture.name)
            title = escape(capture.title)
            w, h = capture.size
            sections.append(f'''<a class="shot" href="{url}" aria-label="{title}, {w} by {h} pixels · Open PNG">
<span class="caption"><strong>{title}</strong><small>{w} × {h} · Open PNG</small></span>
<img src="{url}" alt="{title} at {w} by {h} pixels" width="{w}" height="{h}" loading="lazy">
</a>''')
        sections.append('</div></section>')
    return "\n".join([
        HEADER, *links, '</nav></header>',
        '<main id="captures" tabindex="-1"><input type="checkbox" id="large">',
        '<label for="large">Expand to one image per row</label>',
        *sections, '</main><footer><a href="#top">Back to top</a></footer>',
        '</body></html>', '',
    ])


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--screenshots", type=Path, default=DEFAULT_DIR,
                        help="capture directory (default: docs/rune/screenshots)")
    parser.add_argument("--baseline", type=Path, help="compare against approved PNGs in DIR", metavar="DIR")
    parser.add_argument("--components", action="store_true", help="also include components/*.png")
    parser.add_argument("--sessions", action="store_true", help="include showcase and stress sessions")
    parser.add_argument("--studio", action="store_true", help="include integrated Studio workspaces")
    parser.add_argument("--check", action="store_true", help="validate without writing index.html")
    args = parser.parse_args(argv)
    root = args.screenshots
    groups = []
    errors = []

    def inspect(name, title, expected=None):
        try:
            image = load(root / name, expected)
            guard(image, workspace=expected is not None)
            if args.baseline:
                report = compare(image, load(args.baseline / name, image.size))
                print(f"{name}: {report}")
            return Capture(name, title, image.size)
        except (OSError, ValueError, SyntaxError, Image.DecompressionBombError) as exc:
            errors.append(f"{name}: {exc}")

    for w, h in SIZES:
        size = f"{w}x{h}"
        captures = [inspect(f"{design.lower()}-{size}.png", design, (w, h)) for design in DESIGNS]
        groups.append((f"size-{size}", f"{w} × {h}", captures))

    if args.studio:
        names = [('edit', 'Clip and track edits'), ('mixer', 'Mixer'), ('devices', 'Device chain'),
                 ('notes', 'MIDI'), ('drums', 'Drum steps'), ('browser', 'Browser'),
                 ('routing', 'Mix Map'), ('sampler', 'Sampler'), ('export', 'WAV mixdown'),
                 ('automation', 'Automation'), ('bounce', 'Bounce and consolidate'),
                 ('stretch', 'Stretch and pitch'), ('comp', 'Comp and crossfade'),
                 ('relink', 'Repair media'), ('record', 'Record audio'),
                 ('plugins', 'Plugin library'), ('tracks', 'Track management'),
                 ('settings', 'Output and display'), ('ideas', 'Ideas'), ('link', 'Agent Link'),
                 ('dock', 'Bottom dock'), ('help', 'Keyboard shortcuts'), ('styles', 'Style gallery'),
                 ('diagnostics', 'Diagnostics'), ('commands', 'Command search')]
        shots = [inspect(f'studio/{name}.png', label) for name, label in names]
        for shot in shots:
            if shot and shot.size != (1440, 900):
                errors.append(f'{shot.name}: expected 1440x900')
        groups.append(('studio', 'Inside Studio', shots))

    if args.sessions:
        for key, title, names in [
            ('songs', 'More sessions', [('afterglow', 'Afterglow Mix'), ('gravity', 'Gravity'),
                                        ('neon-cathedral', 'Neon Cathedral'), ('paper-lanterns', 'Paper Lanterns')]),
            ('stress', 'Stress sessions', [(f'stress-{n}-{c}', f'{n} tracks · {c:,} clips')
                                          for n, c in [(8, 64), (32, 256), (64, 512), (128, 1024), (128, 10000)]])
        ]:
            captures = [inspect(f'sessions/{name}.png', label, (1280, 720)) for name, label in names]
            groups.append((key, title, captures))

    if args.components:
        names = {p.name for p in (root / "components").glob("*.png")}
        if not names:
            errors.append("expected at least one components/*.png")
        if args.baseline:
            names.update(p.name for p in (args.baseline / "components").glob("*.png"))
        captures = [inspect(f"components/{name}", Path(name).stem) for name in sorted(names)]
        groups.append(("components", "Components", captures))

    if errors:
        print(*errors, sep="\n", file=sys.stderr)
        return 1
    print(f"Validated {sum(len(captures) for _, _, captures in groups)} captures")
    if not args.check:
        output = root / "index.html"
        try:
            output.write_text(gallery(groups), encoding="utf-8")
        except OSError as exc:
            print(exc, file=sys.stderr)
            return 1
        print(f"Wrote {output}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
