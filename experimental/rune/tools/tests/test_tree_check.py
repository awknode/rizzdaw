"""Small Studio-shaped trees; the external review dumps are not test fixtures."""

from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import tree_check


def element(path, role, **attrs):
    return dict({
        "path": path, "role": role, "rect": [0, 0, 320, 180],
        "focusable": False, "focused": False, "focusVisible": False, "inert": False,
        "fill": "#00000000", "opacity": 1.0, "layerOpacity": 1.0,
    }, **attrs)


class TreeTests(unittest.TestCase):
    def setUp(self):
        self.box = element("studio/arrangement", "listbox", key="arrangement",
                           focusable=True, clips=True, fill="#0b0d12ff")
        self.clip = element("studio/arrangement/clip-a", "option", key="clip-a",
                            rect=[10, 20, 120, 38], fill="#855a30ff", clips=True)
        self.title = element("studio/arrangement/clip-a/#0", "text", text="Lantern call",
                             rect=[14, 22, 60, 14], color="#e6e9efff")
        self.option = {"key": "clip-a", "role": "list-box-option", "states": ["selected"],
                       "name": "Lanterns: Lantern call, bar 5", "actions": ["click"]}
        self.other = {"key": "clip-b", "role": "list-box-option",
                      "name": "Lanterns: Lantern call, bar 17", "actions": ["click"]}
        self.ax = {"key": "arrangement", "name": "Arrangement", "role": "list-box",
                   "actions": ["focus"], "children": [self.option, self.other]}
        self.tree = {
            "viewport": [320, 180], "warnings": [],
            "accessibility": {"role": "window", "children": [self.ax, {"role": "status"}]},
            "elements": [self.box, self.clip, self.title,
                         element("studio/arrangement/clip-b", "option", key="clip-b",
                                 rect=[150, 20, 120, 38])],
        }

    def assertError(self, message, **args):
        self.assertIn(message, "\n".join(tree_check.check(self.tree, **args).errors))

    def test_single_stop_and_selected_option_are_independent(self):
        self.box.update(focused=True, focusVisible=True)
        self.ax["states"] = ["focused"]
        report = tree_check.check(self.tree, focused="arrangement", selected="clip-a", max_stops=1)
        self.assertEqual(report.errors + report.review, [])
        self.assertIn("minimum 4.930:1", report.summary[-1])
        self.box["focusVisible"] = False
        self.assertError("visible keyboard", focused="arrangement")

    def test_focus_explosion_and_lost_stop(self):
        self.clip["focusable"] = True
        self.assertError("focus budget", max_stops=1)
        self.assertError("one arrangement stop")
        self.clip["focusable"] = False
        self.ax["actions"] = ["click"]
        self.assertError("inaccessible focus stop")

    def test_selection_must_use_accesskit_states(self):
        self.option["states"] = ["checked"]
        self.assertError("expected selected clip")
        self.assertEqual(tree_check.check(self.tree, selected="none").errors, [])
        self.other["states"] = ["selected"]
        self.assertError("expected selected clip", selected="clip-a")
        self.option["states"] = ["selected"]
        self.assertError("exactly one")

    def test_missing_and_duplicate_options(self):
        self.other["key"] = "clip-a"
        self.assertError("duplicate key")
        self.assertError("clip keys differ")

    def test_names_use_semantic_text_even_if_drawn_label_is_short(self):
        self.title["text"] = "Lantern…"
        self.other["name"] = "  Lanterns:  Lantern CALL, bar 5 "
        self.assertError("duplicate control names")
        self.other["name"] = " "
        self.assertError("unnamed control")

    def add_composite_button(self, role, composite_focusable=True):
        composite_key = f"{role}-composite"
        button_key = f"{role}-action"
        composite_path = f"studio/{composite_key}"
        self.tree["elements"].extend([
            element(composite_path, role, key=composite_key,
                    focusable=composite_focusable, rect=[0, 130, 180, 45]),
            element(composite_path + "/action", "button", key=button_key,
                    rect=[8, 138, 80, 24]),
        ])
        self.tree["accessibility"]["children"].extend([
            {"key": composite_key, "role": role, "name": f"{role} composite", "actions": ["focus"]},
            {"key": button_key, "role": "button", "name": f"{role} action", "actions": ["click"]},
        ])
        return button_key

    def test_buttons_inside_focusable_composites_keep_roving_exemption(self):
        for role in ("grid", "tree", "menu", "menubar", "toolbar"):
            with self.subTest(role=role):
                self.setUp()
                self.add_composite_button(role)
                self.assertEqual(tree_check.check(self.tree).errors, [])

    def test_button_composite_exemption_requires_a_focusable_composite(self):
        self.add_composite_button("grid", composite_focusable=False)
        self.assertError("button lost keyboard stop: grid-action")

    def test_plain_groups_do_not_receive_the_composite_exemption(self):
        self.add_composite_button("group")
        self.assertError("button lost keyboard stop: group-action")

    def test_real_selection_contrast_regression_through_transparent_wrapper(self):
        wrapper = self.clip["path"] + "/#1"
        self.tree["elements"].append(element(wrapper, "group"))
        self.title.update(path=wrapper + "/#0", color="#fabd8bff")
        self.assertError("3.631:1")
        self.title.update(color="#aab4c7ff", fill="#5f4127ff")
        self.assertError("4.429:1")

    def test_overflow_distinguishes_clipping_and_ignores_art(self):
        self.tree["elements"].append(element("studio/art", "image", rect=[-50, 0, 500, 300]))
        self.title["rect"][0] = 72
        report = tree_check.check(self.tree)
        self.assertEqual(report.errors, [])
        self.assertIn("clipped", report.review[0])
        # Past the viewport edge but bounded by a clipping ancestor that is
        # itself inside the viewport: scrolled-off or clipped-away content is
        # the intent of the container, not a viewport overflow.
        self.title["rect"][0] = 270
        report = tree_check.check(self.tree)
        self.assertEqual(report.errors, [])
        self.assertIn("clipped", "\n".join(report.review))
        # Remove the ancestor's clipping and the same rect really does paint
        # to the viewport edge: the overflow error must fire.
        self.box.pop("clips")
        self.clip.pop("clips")
        self.assertError("viewport overflow")
        self.tree["warnings"] = ["overflow: studio/title 3.2pt unwrapped text past its box"]
        self.assertError("Rune: overflow:")


    def test_focused_content_must_stay_partly_visible_through_clipping(self):
        # Linux review probe: at 320x180, a control laid out at [400,20,80,30]
        # inside a viewport-sized clipping toolbar is entirely invisible. The
        # ordinary scroll exemption must not cover keyboard focus or composite
        # activation — a focused or active control fully clipped away strands
        # the keyboard user on invisible content.
        toolbar = element("studio/toolbar", "group", key="toolbar", clips=True)
        button = element("studio/toolbar/save", "button", key="save",
                         rect=[400, 20, 80, 30], focusable=True, focused=True,
                         focusVisible=True)
        self.tree["elements"].extend([toolbar, button])
        report = tree_check.check(self.tree)
        self.assertIn("focused or active content fully clipped",
                      "\n".join(report.errors))

        # The same rect without focus stays the ordinary review note: scrolled
        # or clipped-away unfocused content is the container intent.
        button["focused"] = False
        button["focusVisible"] = False
        report = tree_check.check(self.tree)
        self.assertNotIn("fully clipped", "\n".join(report.errors))

        # An active descendant of a composite is checked regardless of role —
        # roving items are not themselves focusable and carry no text.
        slider = element("studio/toolbar/mix-bank/item", "slider", key="level-1",
                         rect=[400, 20, 80, 30])
        self.tree["elements"].append(slider)
        self.ax["activeDescendant"] = "level-1"
        report = tree_check.check(self.tree)
        self.assertIn("focused or active content fully clipped",
                      "\n".join(report.errors))

        # Partly visible is fine: the user can scroll a focused control half
        # off deliberately, and one visible pixel is enough to orient by.
        slider["rect"] = [300, 20, 80, 30]
        report = tree_check.check(self.tree)
        self.assertNotIn("fully clipped", "\n".join(report.errors))

        # Nested active descendants count too.
        slider["rect"] = [400, 20, 80, 30]
        self.ax.pop("activeDescendant")
        self.ax["children"][0]["activeDescendant"] = "level-1"
        report = tree_check.check(self.tree)
        self.assertIn("focused or active content fully clipped",
                      "\n".join(report.errors))

    def test_cli_review_strict_and_invalid_input(self):
        with TemporaryDirectory() as tmp, redirect_stdout(StringIO()):
            path = Path(tmp) / "tree.json"
            self.tree["warnings"] = ["manual review"]
            path.write_text(json.dumps(self.tree))
            self.assertEqual(tree_check.main([str(path)]), 0)
            self.assertEqual(tree_check.main(["--strict", str(path)]), 1)
            self.title["color"] = "#ffffffaa"
            path.write_text(json.dumps(self.tree))
            self.assertEqual(tree_check.main([str(path)]), 1)
            path.write_text("{}")
            self.assertEqual(tree_check.main([str(path)]), 2)
