"""Report text contrast on the native PNGs. Run with Python 3 + Pillow."""

from collections import Counter
from pathlib import Path

from PIL import Image


def luminance(rgb):
    def linear(channel):
        s = channel / 255
        return s / 12.92 if s <= 0.04045 else ((s + 0.055) / 1.055) ** 2.4

    r, g, b = map(linear, rgb)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def report(filename, scale, boxes):
    with Image.open(Path(__file__).with_name(filename)) as image:
        for label, rect in boxes.items():
            pixels = image.crop(tuple(round(x * scale) for x in rect))
            colors = Counter(pixels.getdata())
            # These crops contain only light glyphs and their flat background.
            # Use the brightest glyph interior, not the antialiased fringe.
            fg = max(colors, key=luminance)
            bg = colors.most_common(1)[0][0]
            ratio = (luminance(fg) + 0.05) / (luminance(bg) + 0.05)
            print(filename, label, fg, bg, f"{ratio:.2f}:1", "FAIL" if ratio < 4.5 else "pass")


if __name__ == "__main__":
    search = (39, 152, 95, 171)
    report("before.png", 1, {"search": search, "master": (149, 465, 379, 483)})
    for percent in (100, 150):
        report(f"{percent}-1280-mix.png", percent / 100, {
            "search": search, "master": (149, 427, 379, 445), "pan": (21, 493, 90, 507),
        })
        for width, dy in ((1280, 0), (2560, 720)):
            report(f"{percent}-{width}-devices.png", percent / 100, {
                "search": search, "master": (380, dy + 348, 590, dy + 365),
                "values": (74, dy + 579, 250, dy + 597),
                "latency": (73, dy + 605, 167, dy + 620),
            })
    for percent in (100, 150):
        report(f"after-devices-{percent}.png", percent / 100, {
            "latency": (73, 605, 167, 620),
        })
