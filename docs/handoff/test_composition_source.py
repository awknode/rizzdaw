"""Focused static-helper fixtures for check_composition_source.py (Python 3.10+)."""

import importlib.util
from pathlib import Path
import sys

MODULE_PATH = Path(__file__).resolve().parent / "check_composition_source.py"
spec = importlib.util.spec_from_file_location("check_composition_source", MODULE_PATH)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


def expect(name, condition):
    if not condition:
        raise AssertionError(name)
    print(f"PASS {name}")


def main():
    cases = [
        ("direct-offer-open", "s.request(Transition::Open(offer.checkpoint.clone()), tx);", True),
        ("assigned-offer-open", "let path = offer.checkpoint.clone(); s.request(Transition::Open(path.clone()), tx);", True),
        ("candidate-open", "let selected = recent_candidate(&paths)?; s.request(Transition::Open(selected), tx);", True),
        ("if-let-candidate-open", "if let Some(path) = recent_candidate(&paths) { s.request(Transition::Open(path), tx); }", True),
        ("if-let-first-offer-open", "let offers = recent_offers(&paths); if let Some(path) = offers.first() { s.request(Transition::Open(path.clone()), tx); }", True),
        ("unused-discovery-reference", "let offers = recent_offers(&paths); s.request(Transition::Open(path.clone()), tx);", False),
    ]
    for name, source, expected in cases:
        expect(name, module.opens_selected_checkpoint(source) is expected)
    print("composition-source helper fixtures: 6 passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
