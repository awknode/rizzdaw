"""Check a settled Studio --tree dump against the Night Market review criteria."""

import argparse
from collections import defaultdict
from dataclasses import dataclass, field
import json
import math
from pathlib import Path


@dataclass
class Report:
    errors: list[str] = field(default_factory=list)
    review: list[str] = field(default_factory=list)
    summary: list[str] = field(default_factory=list)


def walk(node):
    yield node
    for child in node.get("children", []):
        yield from walk(child)


def index(items, field, report):
    result = {}
    for item in items:
        key = item.get(field)
        if key is not None:
            if key in result:
                report.errors.append(f"duplicate {field}: {key}")
            result[key] = item
    return result


def check_controls(elements, root, report, max_stops, selected, focused):
    keyed = index(elements, "key", report)
    ax = index(walk(root), "key", report)
    arrangement = keyed["arrangement"]
    box = ax["arrangement"]
    subtree = arrangement["path"] + "/"
    # Rune's flat roles are authored strings. The nested tree names AccessKit roles.
    if box["role"] != "list-box" or not box.get("name", "").strip():
        report.errors.append("arrangement must be a named list-box")
    stops = [e for e in elements if e["focusable"] and not e["inert"]]
    extra = [e for e in stops if e["path"].startswith(subtree)]
    report.summary.append(f"{len(stops)} focusable, {len(extra)} inside arrangement")
    if len(stops) > max_stops:
        report.errors.append(f"focus budget exceeded: {len(stops)} > {max_stops}")
    if arrangement not in stops or extra:
        report.errors.append("expected exactly one arrangement stop on the container")

    active = [e for e in elements if e["focused"]]
    if len(active) > 1 or any(e not in stops for e in active):
        report.errors.append("multiple or ineligible focused elements")
    if focused and (len(active) != 1 or active[0].get("key") != focused
                    or not active[0]["focusVisible"]
                    or "focused" not in ax.get(focused, {}).get("states", [])):
        report.errors.append(f"expected visible keyboard and accessibility focus on {focused}")

    for e in stops:
        node = ax.get(e.get("key"), {})
        if not node.get("name", "").strip() or "focus" not in node.get("actions", []):
            report.errors.append(f"unnamed or inaccessible focus stop: {e['path']}")
    composite_roles = {"listbox", "grid", "tree", "menu", "menubar", "toolbar"}
    composite_subtrees = [
        e["path"] + "/"
        for e in elements
        if e["focusable"] and not e["inert"] and e["role"] in composite_roles
    ]
    for key, e in keyed.items():
        in_composite = any(e["path"].startswith(prefix) for prefix in composite_subtrees)
        if (e["role"] == "button" and not e["inert"] and not in_composite
                and "disabled" not in ax.get(key, {}).get("states", []) and not e["focusable"]):
            report.errors.append(f"button lost keyboard stop: {key}")

    clips = {key for key in keyed if key.startswith("clip-")}
    options = {n["key"]: n for n in walk(box) if n.get("key", "").startswith("clip-")}
    if not clips or clips != options.keys():
        report.errors.append(f"clip keys differ or missing: {len(clips)} drawn, {len(options)} accessible")
    wrong = [k for k, n in options.items() if n["role"] != "list-box-option"]
    if wrong:
        report.errors.append(f"{len(wrong)} clips lack option semantics, e.g. {wrong[0]}")
    chosen = [k for k, n in options.items() if "selected" in n.get("states", [])]
    report.summary.append(f"{len(options)} clips, selected: {', '.join(chosen) or 'none'}")
    if selected == "none":
        if chosen:
            report.errors.append("expected no selected clip")
    elif len(chosen) != 1 or (selected and chosen != [selected]):
        report.errors.append(f"expected selected clip: {selected or 'exactly one'}")

    names = defaultdict(list)
    for key, node in ax.items():
        if key not in clips and node["role"] != "button":
            continue
        name = " ".join(node.get("name", "").split()).casefold()
        if not name:
            report.errors.append(f"unnamed control: {key}")
        else:
            names[node["role"], name].append(key)
    duplicates = [(name, keys) for (_, name), keys in names.items() if len(keys) > 1]
    if duplicates:
        name, keys = duplicates[0]
        report.errors.append(f"{len(duplicates)} duplicate control names, e.g. {name!r}: {keys[:2]}")


def luminance(rgb):
    def linear(byte):
        c = byte / 255
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

    return sum(linear(c) * weight for c, weight in zip(rgb, (0.2126, 0.7152, 0.0722)))


def contrast(fg, bg):
    light, dark = sorted((luminance(fg), luminance(bg)), reverse=True)
    return (light + 0.05) / (dark + 0.05)


def ancestors(element, paths):
    path = element["path"]
    while path:
        if path in paths:
            yield paths[path]
        path = path.rpartition("/")[0]


def outside(rect, bounds):
    x, y, w, h = rect
    left, top, width, height = bounds
    return (x < left - 1 or y < top - 1 or x + w > left + width + 1
            or y + h > top + height + 1)



def intersects(a, b):
    ax, ay, aw, ah = a
    bx, by, bw, bh = b
    return (min(ax + aw, bx + bw) - max(ax, bx) > 0
            and min(ay + ah, by + bh) - max(ay, by) > 0)


def active_descendant_keys(node):
    """All activeDescendant element keys anywhere in the accessibility tree."""
    keys = []
    if isinstance(node, dict):
        active = node.get("activeDescendant")
        if isinstance(active, str):
            keys.append(active)
        for child in node.get("children", []):
            keys.extend(active_descendant_keys(child))
    return keys


def check_layout(tree, paths, report, accessibility=None):
    width, height = tree["viewport"]
    if not all(math.isfinite(v) and v > 0 for v in (width, height)):
        raise ValueError("invalid viewport")
    for message in tree["warnings"]:
        target = report.errors if message.startswith("overflow:") else report.review
        target.append(f"Rune: {message}")
    # The keyboard-focused node and every composite's active descendant must
    # stay at least partly visible no matter what clips them: focus on fully
    # clipped content strands the keyboard user on invisible controls. These
    # are checked regardless of role and of the ordinary scroll exemption.
    attention_keys = set(active_descendant_keys(accessibility)) if accessibility else set()
    by_key = {}
    for e in paths.values():
        key = e.get("key")
        if key is not None:
            by_key.setdefault(key, e)
    attention = [e for e in paths.values() if e.get("focused")]
    attention.extend(by_key[key] for key in attention_keys if key in by_key)
    for e in attention:
        rect = e["rect"]
        if len(rect) != 4 or not all(math.isfinite(v) for v in rect):
            continue
        visible = rect
        clip_chain = [(0.0, 0.0, width, height)]
        clip_chain.extend(a["rect"] for a in ancestors(e, paths) if a.get("clips"))
        hidden = False
        for bounds in clip_chain:
            if not intersects(visible, bounds):
                hidden = True
                break
            x, y, w, h = visible
            bx, by, bw, bh = bounds
            nx, ny = max(x, bx), max(y, by)
            visible = (nx, ny, min(x + w, bx + bw) - nx, min(y + h, by + bh) - ny)
        if hidden or min(visible[2:]) <= 0:
            report.errors.append(
                f"focused or active content fully clipped: {e['path']} {rect}")
    ratios = []
    for path, e in paths.items():
        text = e.get("text", "").strip()
        if not (text or e["focusable"] or e["role"] in ("button", "option")):
            continue
        rect = e["rect"]
        if len(rect) != 4 or not all(math.isfinite(v) for v in rect):
            raise ValueError(f"invalid rect: {path}")
        layers = list(ancestors(e, paths))
        # A clipping ancestor whose own rect stays inside the viewport bounds
        # the element's visible pixels to the viewport, however far the layout
        # rect extends: scrolled-off content is the intent, not an overflow.
        bounded = any(
            a.get("clips") and not outside(a["rect"], (0, 0, width, height))
            for a in layers[1:]
        )
        if min(rect[2:]) <= 0 or (outside(rect, (0, 0, width, height)) and not bounded):
            report.errors.append(f"viewport overflow or empty rect: {path} {rect}")
        elif any(a.get("clips") and outside(rect, a["rect"]) for a in layers[1:]):
            report.review.append(f"check clipped content: {path} {rect}")
        if not text:
            continue
        # Only infer backgrounds with a solid backing on the same path. Sibling
        # fills and raster images cannot reliably be reconstructed from the dump.
        fg = e.get("color", "")
        bg = next((a["fill"] for a in layers if not a["fill"].endswith("00")), "")
        if (not all(len(c) == 9 and c.endswith("ff") for c in (fg, bg))
                or any(a["opacity"] != 1 or a["layerOpacity"] != 1 for a in layers)):
            report.review.append(f"unresolved contrast: {path} {text!r}")
            continue
        ratio = contrast(bytes.fromhex(fg[1:7]), bytes.fromhex(bg[1:7]))
        ratios.append(ratio)
        if ratio < 4.5:
            report.errors.append(f"contrast {ratio:.3f}:1 {fg} on {bg}: {path} {text!r}")
    if not ratios:
        report.errors.append("no measurable text contrast")
    else:
        report.summary.append(f"{len(ratios)} text samples, minimum {min(ratios):.3f}:1")


def check(tree, max_stops=24, selected=None, focused=None):
    report = Report()
    elements = tree["elements"]
    paths = index(elements, "path", report)
    check_controls(elements, tree["accessibility"], report, max_stops, selected, focused)
    check_layout(tree, paths, report, tree["accessibility"])
    return report


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trees", nargs="+", type=Path)
    parser.add_argument("--max-stops", type=int, default=24, help="focusable element budget (default 24)")
    parser.add_argument("--selected", help="expected clip key or 'none' (default: exactly one)")
    parser.add_argument("--focused", help="require keyboard-visible and semantic focus on KEY")
    parser.add_argument("--strict", action="store_true", help="fail on review items too")
    args = parser.parse_args(argv)
    status = 0
    for path in args.trees:
        try:
            report = check(json.loads(path.read_text(encoding="utf-8")), args.max_stops,
                           args.selected, args.focused)
        except (OSError, ValueError, KeyError, TypeError, AttributeError) as exc:
            print(f"{path}: invalid Studio tree: {exc}")
            status = 2
            continue
        print(f"{path}: {'; '.join(report.summary)}")
        for label, items in [("FAIL", report.errors), ("REVIEW", report.review)]:
            for message in items[:12]:
                print(f"  {label}: {message}")
            if len(items) > 12:
                print(f"  {label}: {len(items) - 12} more")
        if report.errors or (args.strict and report.review):
            status = max(status, 1)
    return status


if __name__ == "__main__":
    raise SystemExit(main())
