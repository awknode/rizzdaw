"""V0 wire fixtures only. Run with python3 -B; V9 must repeat against Rust."""

import json
from pathlib import Path
import unittest

from jsonschema import Draft202012Validator


SCHEMA = Path(__file__).resolve().parents[4] / "docs/schema/forge-patch.schema.json"
ROUTE = dict(slot=1, source="lfo2", via="wheel", dest="filter1.cutoff", depth=-0.5)
PATCH = dict(version=1, set={"lfo2.sync": "1/8T"}, route=[ROUTE])


class PatchSchema(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        schema = json.loads(SCHEMA.read_text(encoding="utf-8"))
        Draft202012Validator.check_schema(schema)
        cls.validator = Draft202012Validator(schema)

    def test_exact_tokens(self):
        self.validator.validate(PATCH)
        for ending in ("\n", "\r", "\r\n", "\u2028", "\u2029"):
            for key in ("filter1.cutoff", "osc2.unison", "lfo2.sync"):
                value = {"filter1.cutoff": 0.5, "osc2.unison": 16, "lfo2.sync": "1/8T"}[key]
                self.validator.validate(PATCH | {"set": {key: value}})
                self.assertFalse(self.validator.is_valid(PATCH | {"set": {key + ending: value}}))
            self.assertFalse(self.validator.is_valid(PATCH | {"set": {"lfo2.sync": "1/8T" + ending}}))
            for field in ("source", "via", "dest"):
                route = ROUTE | {field: ROUTE[field] + ending}
                self.assertFalse(self.validator.is_valid(PATCH | {"route": [route]}))

    def test_pattern(self):
        step = dict(length="1/4", rate="hold")
        for n in range(1, 5):
            key = f"lfo{n}.pattern"
            self.validator.validate(PATCH | {"set": {key: dict(steps=[step]*32)}})
            for steps in ([], [step]*33, [step | dict(rate="free")], [step | dict(extra=0)]):
                self.assertFalse(self.validator.is_valid(PATCH | {"set": {key: dict(steps=steps)}}))

    def test_closed_and_bounded(self):
        for override in (
            {"version": 2}, {"extra": None}, {"set": {"lfo1.pattern": {}}},
            {"set": {"osc1.unison": 17}}, {"set": {"lfo4.step.33.glide": 0.5}},
            {"route": [ROUTE] * 17}, {"route": [ROUTE | {"extra": 1}]},
            {"route": [ROUTE | {"dest": "polyphony"}]},
        ):
            self.assertFalse(self.validator.is_valid(PATCH | override), override)


if __name__ == "__main__":
    unittest.main()
