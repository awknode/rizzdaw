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
        ("direct-offer-checkpoint-open", "s.request(Transition::Open(offer.checkpoint.clone()), tx);", True),
        ("assigned-offer-checkpoint-open", "let path = offer.checkpoint.clone(); s.request(Transition::Open(path.clone()), tx);", True),
        ("candidate-open", "let selected = recent_candidate(&paths)?; s.request(Transition::Open(selected), tx);", True),
        ("if-let-candidate-open", "if let Some(path) = recent_candidate(&paths) { s.request(Transition::Open(path), tx); }", True),
        ("multiline-candidate-open", "let path = recent_candidate(\n    &paths,\n)?;\ns.request(Transition::Open(path.clone()), tx);", True),
        ("first-offer-checkpoint-open", "if let Some(offer) = offers.first() { s.request(Transition::Open(offer.checkpoint.clone()), tx); }", True),
        ("mapped-first-offer-open", "if let Some(path) = offers.first().map(|offer| offer.checkpoint.clone()) { s.request(Transition::Open(path.clone()), tx); }", True),
        ("stored-candidate-unwrap-open", "let selected = recent_candidate(&paths); if let Some(path) = selected { s.request(Transition::Open(path), tx); }", True),
        ("same-name-candidate-unwrap-open", "let selected = recent_candidate(&paths); if let Some(selected) = selected { s.request(Transition::Open(selected), tx); }", True),
        ("stored-candidate-clone-open", "let selected = recent_candidate(&paths); let path = selected.clone(); s.request(Transition::Open(path), tx);", True),
        ("unused-discovery-reference", "let offers = recent_offers(&paths); s.request(Transition::Open(path.clone()), tx);", False),
        ("offer-source-open", "let offers = recent_offers(&paths); s.request(Transition::Open(offer.source.clone()), tx);", False),
        ("unrelated-selected-name", "let offers = recent_offers(&paths); s.request(Transition::Open(selected_original), tx);", False),
        ("offer-object-open", "if let Some(offer) = offers.first() { s.request(Transition::Open(offer.source.clone()), tx); }", False),
        ("existence-check-open", "let has_recovery = !recent_offers(&paths).is_empty(); s.request(Transition::Open(has_recovery), tx);", False),
        ("unrelated-unwrap-open", "let selected_original = original_project(); if let Some(path) = selected_original { s.request(Transition::Open(path), tx); }", False),
        ("shadowed-checkpoint-open", "let path = original_project(); if let Some(path) = recent_candidate(&paths) { log(path); } s.request(Transition::Open(path), tx);", False),
        ("shadowed-checkpoint-open-inside", "let path = original_project(); if let Some(path) = recent_candidate(&paths) { s.request(Transition::Open(path), tx); }", True),
        ("tainted-shared-source-alias", "let source = original_project(); let selected = source.clone(); if let Some(source) = recent_candidate(&paths) { log(source); } s.request(Transition::Open(selected), tx);", False),
        ("transformed-checkpoint-open", "let selected = recent_candidate(&paths); let path = selected.with_file_name(\"other.rizz\"); s.request(Transition::Open(path), tx);", False),
        ("module-qualified-candidate-open", "if let Some(path) = recovery::recent_candidate(&paths) { s.request(Transition::Open(path), tx); }", True),
        ("char-literal-before-candidate-open", 'let quote = \'\\"\'; if let Some(path) = recent_candidate(&paths) { s.request(Transition::Open(path), tx); }', True),
        ("grouped-checkpoint-open", "s.request(Transition::Open((offer.checkpoint).clone()), tx);", True),
        ("mapped-away-candidate-open", "let path = recovery::recent_candidate(&paths).map(|_| original_project()); s.request(Transition::Open(path), tx);", False),
    ]
    for name, source, expected in cases:
        expect(name, module.opens_selected_checkpoint(source) is expected)
    print("composition-source helper fixtures: 24 passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
