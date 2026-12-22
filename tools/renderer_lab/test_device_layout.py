"""Synthetic schema-1 nodes only; no catalog export, device, or project needed."""
from copy import deepcopy
import unittest

if __package__:
    from .device_layout import migrate, present
else:
    from device_layout import migrate, present


def node():
    freq = dict(id=9, key="freq", label="Frequency", min=20, max=20000, default=440,
                unit="Hz", scale=None, step=None, choices=None, smoothingMs=None,
                automatable=True, discrete=False)
    mode = dict(freq, id=0, key="mode", label="Mode", min=0, max=2, default=0,
                discrete=True, scale="stepped", unit=None, choices=[
                    dict(value=0, token="dry", label="Dry"),
                    dict(value=2, token="wet", label="Wet")])
    return dict(typeId="lab/filter", version="1", displayName="Filter",
                inputs=[dict(index=0, direction="input", label="parameter:9",
                             signal="control", parameterId=9)],
                outputs=[], parameters=[mode, freq])


def layout():
    rows = [dict(key="mode", widget="choice"), dict(key="freq", widget="knob", label="Tone")]
    return dict(pages=[dict(label="Main", sections=[dict(label="Filter", rows=rows)])])


class Presentation(unittest.TestCase):
    def test_page_order_controls_focus_not_identity(self):
        proposal = layout()
        rows = proposal["pages"][0]["sections"][0]["rows"]
        proposal["pages"].insert(0, dict(label="Tone", sections=[dict(label="A", rows=[rows.pop()])]))
        panel = present(node(), proposal)
        self.assertFalse(panel["fallback"])
        self.assertEqual([(c["page"], c["key"], c["focus"]) for c in panel["controls"]],
                         [("Tone", "freq", 0), ("Main", "mode", 1)])

    def test_key_binding_and_unknown_metadata(self):
        source = node()
        source["parameters"][1]["automatable"] = None
        panel = present(source, layout())
        self.assertFalse(panel["fallback"])
        mode, freq = panel["controls"]
        self.assertEqual((mode["focus"], freq["focus"], freq["key"], freq["id"]), (0, 1, "freq", 9))
        self.assertEqual((freq["page"], freq["section"], freq["label"]), ("Main", "Filter", "Tone"))
        self.assertTrue(mode["readOnly"] and freq["readOnly"])
        for field in ("scale", "step", "choices", "smoothingMs", "automatable"):
            self.assertIsNone(freq[field])
        source["parameters"].reverse()
        self.assertEqual(present(source, layout()), panel)
        mode["choices"].clear()
        self.assertEqual(len(source["parameters"][1]["choices"]), 2)

    def test_whole_layout_fallback(self):
        source = node()
        expected = present(source, None)
        self.assertTrue(expected["fallback"])
        self.assertEqual([c["key"] for c in expected["controls"]], ["freq", "mode"])
        self.assertTrue(all(c["readOnly"] and c["widget"] == "text" for c in expected["controls"]))
        for patch in [dict(key="mode"), dict(key="unknown"), dict(key=[]), dict(focus=0),
                      dict(widget="choice"), dict(widget="script"), dict(label="x" * 129),
                      dict(label="\n"), dict(onChange="call()"), dict(max=3), dict(rows=[])]:
            with self.subTest(patch=patch):
                proposal = layout()
                proposal["pages"][0]["sections"][0]["rows"][1].update(patch)
                self.assertEqual(present(source, proposal), expected)
        proposal = layout()
        proposal["pages"][0]["sections"][0]["rows"].pop()
        self.assertEqual(present(source, proposal), expected)
        self.assertEqual(present(source, dict(pages=layout()["pages"] * 9)), expected)

    def test_ambiguous_or_invalid_catalog_never_falls_back(self):
        for patch in [dict(key="mode"), dict(id=0), dict(id=True), dict(max=float("inf")),
                      dict(default=float("nan")), dict(step=0), dict(automatable=1),
                      dict(unit=""), dict(scale="guess"), dict(smoothingMs=-1)]:
            with self.subTest(patch=patch), self.assertRaises(ValueError):
                source = node()
                source["parameters"][1].update(patch)
                present(source, None)
        for patch in [dict(value=0), dict(token="dry"), dict(value=3), dict(token=" ")]:
            with self.subTest(patch=patch), self.assertRaises(ValueError):
                source = node()
                source["parameters"][0]["choices"][1].update(patch)
                present(source, layout())
        source = node()
        source["inputs"].append(dict(source["inputs"][0], index=1))
        with self.assertRaises(ValueError):
            present(source, layout())


class Migration(unittest.TestCase):
    def setUp(self):
        self.old, self.new = node(), node()
        self.new["version"] = "2"
        mode, freq = self.new["parameters"]
        freq.update(key="tone", max=24000)
        mode["choices"].reverse()
        mode["choices"][0].update(value=0, label="Processed")
        mode["choices"][1].update(value=2)
        mode["default"] = 2
        self.mapping = dict(freq="tone", mode="mode")
        self.state = dict(typeId="lab/filter", version="1", base=dict(mode=2, freq=880),
                          future={"opaque": [3]}, automation=[
                              dict(key="mode", points=[dict(tick=9, value=0, extra=True)]),
                              dict(key="freq", color="blue", points=[dict(tick=20, value=220)]),
                              dict(key="freq", points=[])])

    def preview(self):
        return migrate(self.old, self.new, self.state, self.mapping)

    def test_token_remap_and_detached_preview(self):
        original = deepcopy(self.state)
        preview = self.preview()
        self.assertTrue(preview["requiresApproval"])
        result = preview["candidate"]
        self.assertEqual(result["version"], "2")
        self.assertEqual(result["base"], dict(mode=0, tone=880))
        self.assertEqual(result["automation"], [
            dict(key="mode", points=[dict(tick=9, value=2, extra=True)]),
            dict(key="tone", color="blue", points=[dict(tick=20, value=220)]),
            dict(key="tone", points=[])])
        changes = preview["diff"]["changes"]
        self.assertEqual(changes[0]["fields"]["max"], {"before": 20000, "after": 24000})
        self.assertEqual(changes[1]["fields"]["choices"]["after"]["wet"]["value"], 0)
        self.assertEqual(result["future"], original["future"])
        result["future"]["opaque"].append(1)
        self.assertEqual(self.state, original)

    def test_pure_reordering_is_not_a_semantic_change(self):
        self.new = node()
        self.new["parameters"][0]["choices"].reverse()
        self.new["parameters"].reverse()
        self.mapping["freq"] = "freq"
        preview = self.preview()
        self.assertEqual(preview["diff"]["changes"], [])
        self.assertEqual(preview["candidate"], self.state)

    def test_reject_incompatible_targets(self):
        for patch in [dict(unit="kHz"), dict(unit=None), dict(max=19000), dict(step=1),
                      dict(automatable=None), dict(automatable=False)]:
            with self.subTest(patch=patch), self.assertRaises(ValueError):
                target = deepcopy(self.new)
                target["parameters"][1].update(patch)
                migrate(self.old, target, self.state, self.mapping)
        self.new["parameters"][0]["choices"][0]["token"] = "other"
        with self.assertRaisesRegex(ValueError, "token"):
            self.preview()

    def test_no_guessing_units_or_rounding_points(self):
        for descriptor in (self.old, self.new):
            descriptor["parameters"][1]["unit"] = None
        with self.assertRaisesRegex(ValueError, "unknown numeric"):
            self.preview()
        for descriptor in (self.old, self.new):
            descriptor["parameters"][1].update(unit="Hz", step=0.1)
        point = self.state["automation"][1]["points"][0]
        point["value"] = 220.1
        self.assertEqual(self.preview()["candidate"]["automation"][1]["points"][0], point)
        point["value"] = 220.15
        with self.assertRaisesRegex(ValueError, "off step"):
            self.preview()

    def test_failures_leave_original_readable(self):
        for value in [False, 20001, float("inf"), None]:
            self.state["automation"][-1]["points"] = [dict(value=value)]
            original = deepcopy(self.state)
            with self.subTest(value=value), self.assertRaises(ValueError):
                self.preview()
            self.assertEqual(self.state, original)
        self.state["automation"][-1]["points"] = []
        self.state["base"]["mode"] = 1
        with self.assertRaisesRegex(ValueError, "choice"):
            self.preview()

    def test_no_implicit_mapping_or_version_guess(self):
        for mapping in [{}, dict(freq="tone", mode="tone"), dict(freq="freq", mode="mode")]:
            with self.subTest(mapping=mapping), self.assertRaises(ValueError):
                migrate(self.old, self.new, self.state, mapping)
        self.state["version"] = "stale"
        with self.assertRaises(ValueError):
            self.preview()
