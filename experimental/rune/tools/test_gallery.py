"""Run with python3 -B -m unittest discover -s experimental/rune/tools."""

from contextlib import redirect_stderr, redirect_stdout
from html.parser import HTMLParser
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from PIL import Image, ImageChops, ImageDraw

if __package__:
    from . import gallery
else:
    import gallery


def pattern(size, colour="#80cdba"):
    image = Image.new("RGB", size, "#181921")
    draw = ImageDraw.Draw(image)
    for y in range(10, size[1], 60):
        for x in range(10, size[0], 120):
            draw.rectangle((x, y, x + 80, y + 24), fill=colour)
    return image


class Page(HTMLParser):
    def __init__(self, html):
        super().__init__()
        self.images = []
        self.links = []
        self.ids = set()
        self.feed(html)

    def handle_starttag(self, tag, attrs):
        values = dict(attrs)
        if "id" in values:
            self.ids.add(values["id"])
        if tag == "img":
            self.images.append(values)
        if tag == "a":
            self.links.append(values["href"])


class GalleryTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temporary = TemporaryDirectory()
        cls.addClassCleanup(temporary.cleanup)
        cls.root = Path(temporary.name)
        cls.names = []
        for w, h in [(1280, 720), (1920, 1080), (2560, 1440)]:
            for design, colour in [("precision", "teal"), ("instrument", "orange"), ("minimal", "white")]:
                name = f"{design}-{w}x{h}.png"
                cls.names.append(name)
                pattern((w, h), colour).save(cls.root / name)

    def run_tool(self, root, *args):
        log = StringIO()
        with redirect_stderr(log), redirect_stdout(log):
            code = gallery.main(["--screenshots", str(root), *map(str, args)])
        return code, log.getvalue()

    def test_full_gallery(self):
        code, log = self.run_tool(self.root)
        self.assertEqual(code, 0, log)
        page = Page((self.root / "index.html").read_text(encoding="utf-8"))
        self.assertEqual([img["src"] for img in page.images], self.names)
        self.assertEqual([url for url in page.links if not url.startswith("#")], self.names)
        for url in page.links:
            if url.startswith("#"):
                self.assertIn(url[1:], page.ids)
        for img in page.images:
            self.assertTrue(img["alt"])
            self.assertIn(f'{img["width"]}x{img["height"]}', img["src"])

    def test_invalid_matrix_does_not_replace_page(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "index.html").write_text("previous")
            (root / self.names[0]).write_bytes(b"bad png")
            pattern((1279, 720)).save(root / self.names[1])
            pattern((1280, 720)).save(root / self.names[2], format="JPEG")
            hidden = pattern((1920, 1080))
            hidden.putalpha(0)
            hidden.save(root / self.names[3])
            code, log = self.run_tool(root)
            self.assertEqual(code, 1)
            for name in self.names:
                self.assertIn(name, log)
            for reason in ("expected 1280x720", "expected a single PNG", "blank"):
                self.assertIn(reason, log)
            self.assertEqual((root / "index.html").read_text(), "previous")

    def test_component_escaping_and_missing_baseline_component(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in self.names:
                (root / name).write_bytes((self.root / name).read_bytes())
            (root / "components").mkdir()
            pattern((180, 70)).save(root / "components/knob #1 & pan.png")
            code, log = self.run_tool(root, "--components")
            self.assertEqual(code, 0, log)
            html = (root / "index.html").read_text(encoding="utf-8")
            self.assertIn("knob #1 &amp; pan", html)
            self.assertIn("components/knob%20%231%20%26%20pan.png", Page(html).links)
            code, log = self.run_tool(self.root, "--components", "--baseline", root, "--check")
            self.assertEqual(code, 1)
            self.assertIn("components/knob #1 & pan.png", log)

    def test_baseline_check(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in self.names:
                (root / name).write_bytes((self.root / name).read_bytes())
            code, log = self.run_tool(root, "--baseline", self.root, "--check")
            self.assertEqual(code, 0, log)
            self.assertFalse((root / "index.html").exists())
            pattern((1280, 720), "yellow").save(root / self.names[0])
            code, log = self.run_tool(root, "--baseline", self.root)
            self.assertEqual(code, 1)
            self.assertIn(f"{self.names[0]}: visual regression", log)
            self.assertFalse((root / "index.html").exists())


class GuardTests(unittest.TestCase):
    def test_partial_layout_and_gradient(self):
        image = Image.new("RGB", (1280, 720))
        image.paste(pattern((1280, 140)))
        gradient = Image.linear_gradient("L").resize(image.size).convert("RGB")
        for sample in [image, gradient]:
            with self.assertRaisesRegex(ValueError, "sparse layout"):
                gallery.guard(sample, workspace=True)

    def test_noise_and_pervasive_colour_drift(self):
        image = pattern((640, 360))
        gallery.compare(image, ImageChops.add(image, Image.new("RGB", image.size, (1, 1, 1))))
        with self.assertRaisesRegex(ValueError, "mean RGB error 2.000"):
            gallery.compare(image, ImageChops.add(image, Image.new("RGB", image.size, (2, 2, 2))))

    def test_local_change_below_global_tolerance(self):
        image = pattern((1280, 720))
        changed = image.copy()
        changed.paste("red", (0, 0, 40, 40))
        with self.assertRaisesRegex(ValueError, "peak tile 25.00% at \\(0,0\\)"):
            gallery.compare(changed, image)

    def test_distributed_edge_change(self):
        image = pattern((1280, 720))
        changed = image.copy()
        for y in range(0, 720, 80):
            changed.paste((50, 25, 33), (0, y, 1280, y + 1))
        with self.assertRaisesRegex(ValueError, "changed 1.250%"):
            gallery.compare(changed, image)
