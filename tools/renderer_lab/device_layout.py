"""G7 lab: inert Rune controls and a copy-only parameter migration preview."""
from fractions import Fraction
from math import isfinite


def _require(condition, message):
    if not condition:
        raise ValueError(message)


def _fields(obj, required, optional=()):
    _require(type(obj) is dict and len(obj) <= len(required) + len(optional)
             and obj.keys() >= set(required) and obj.keys() <= set(required).union(optional),
             "unexpected or missing fields")


def _array(items, limit, minimum=0):
    _require(type(items) is list and minimum <= len(items) <= limit, "invalid array size")
    return items


def _text(value):
    _require(type(value) is str and 0 < len(value) <= 128 and value.strip()
             and value.isprintable(), "invalid text")
    return value


def _number(value):
    _require((type(value) is int and abs(value) <= 2**53 - 1)
             or (type(value) is float and isfinite(value)), "expected finite number")
    return value


def _in_range(p, value):
    _require(p["min"] <= _number(value) <= p["max"], f"out of range: {p['key']}")
    if p["step"] is not None:
        # Test the decimal grid without rounding an off-grid value onto it.
        delta = Fraction(str(value)) - Fraction(str(p["min"]))
        _require(delta % Fraction(str(p["step"])) == 0, f"off step: {p['key']}")


def _parameter(p):
    _fields(p, ("id", "key", "label", "min", "max", "default", "unit", "scale",
                "step", "choices", "smoothingMs", "automatable", "discrete"))
    _text(p["key"])
    _text(p["label"])
    _require(type(p["id"]) is int and 0 <= p["id"] < 2**32, "invalid id")
    _require(type(p["discrete"]) is bool and type(p["automatable"]) in (bool, type(None)),
             "invalid flags")
    if p["unit"] is not None:
        _text(p["unit"])
    _require(p["scale"] in (None, "linear", "logarithmic", "stepped"), "invalid scale")
    _require(_number(p["min"]) <= _number(p["max"]), "inverted range")
    if p["step"] is not None:
        _require(_number(p["step"]) > 0, "invalid step")
    if p["smoothingMs"] is not None:
        _require(_number(p["smoothingMs"]) >= 0, "invalid smoothing")
    _in_range(p, p["default"])
    if p["choices"] is not None:
        _require(p["discrete"], "continuous choices")
        tokens, values = set(), set()
        for choice in _array(p["choices"], 256, 1):
            _fields(choice, ("value", "token", "label"))
            _text(choice["label"])
            token = _text(choice["token"])
            _in_range(p, choice["value"])
            _require(token not in tokens and choice["value"] not in values, "ambiguous choice")
            tokens.add(token)
            values.add(choice["value"])
        _require(p["default"] in values, "default is not a choice")


def _parameters(node):
    _fields(node, ("typeId", "version", "displayName", "inputs", "outputs", "parameters"),
            ("alwaysActive", "capabilities"))
    for field in ("typeId", "version", "displayName"):
        _text(node[field])
    _require(type(node.get("alwaysActive", False)) is bool
             and type(node.get("capabilities", {})) is dict, "invalid node flags")
    params, ids = {}, set()
    for p in _array(node["parameters"], 256):
        _parameter(p)
        _require(p["id"] not in ids and p["key"] not in params, "duplicate id or key")
        params[p["key"]] = p
        ids.add(p["id"])
    for direction in ("input", "output"):
        labels = set()
        for index, port in enumerate(_array(node[direction + "s"], 512)):
            _fields(port, ("index", "direction", "label", "signal"), ("parameterId",))
            label = _text(port["label"])
            _require(type(port["index"]) is int and port["index"] == index
                     and port["direction"] == direction and label not in labels
                     and port["signal"] in ("audio", "control", "midi", "partials", "ambisonics"),
                     "invalid or duplicate port")
            labels.add(label)
            if "parameterId" in port:
                _require(direction == "input" and port["signal"] == "control"
                         and type(port["parameterId"]) is int and port["parameterId"] in ids,
                         "invalid parameter port")
    return params


def _rows(layout, params):
    _fields(layout, ("pages",))
    seen = set()
    for page in _array(layout["pages"], 8, 1):
        _fields(page, ("label", "sections"))
        title = _text(page["label"])
        for section in _array(page["sections"], 16, 1):
            _fields(section, ("label", "rows"))
            heading = _text(section["label"])
            for row in _array(section["rows"], 64, 1):
                _fields(row, ("key", "widget"), ("label",))
                key = _text(row["key"])
                _require(key in params and key not in seen, "bad control binding")
                seen.add(key)
                widget = row["widget"]
                _require(widget in ("text", "knob", "slider") or
                         (widget == "choice" and params[key]["choices"] is not None), "bad widget")
                yield key, widget, title, heading, _text(row.get("label", params[key]["label"]))
    _require(seen == params.keys(), "incomplete layout")


def present(node, layout):
    """Validate one catalog node; reject bad descriptors, replace bad layouts wholesale."""
    params = _parameters(node)
    try:
        rows = list(_rows(layout, params))
        fallback = False
    except ValueError:
        rows = [(k, "text", "Parameters", "All", params[k]["label"]) for k in sorted(params)]
        fallback = True
    controls = []
    for focus, (key, widget, page, section, label) in enumerate(rows):
        control = dict(params[key], page=page, section=section, label=label,
                       widget=widget, focus=focus, readOnly=True)
        if control["choices"] is not None:
            control["choices"] = [dict(c) for c in control["choices"]]
        controls.append(control)
    return {"typeId": node["typeId"], "version": node["version"],
            "fallback": fallback, "controls": controls}


def _copy_state(state):
    # Copy JSON trees only. Do not invoke extension-defined deepcopy hooks.
    remaining = 100_000

    def visit(value, depth):
        nonlocal remaining
        remaining -= 1
        _require(depth <= 16 and remaining >= 0, "state budget exceeded")
        if type(value) is list:
            return [visit(item, depth + 1) for item in value]
        if type(value) is dict:
            _require(all(type(k) is str for k in value), "invalid state key")
            return {k: visit(v, depth + 1) for k, v in value.items()}
        _require(type(value) in (str, int, bool, type(None)) or
                 (type(value) is float and isfinite(value)), "non-JSON state")
        return value

    return visit(state, 0)


def _conversion(old, new):
    _require(old["discrete"] == new["discrete"] and old["unit"] == new["unit"],
             "changed kind or unit")
    if old["choices"] is not None:
        targets = {c["token"]: c["value"] for c in new["choices"] or []}
        _require(all(c["token"] in targets for c in old["choices"]), "missing choice token")
        return {c["value"]: targets[c["token"]] for c in old["choices"]}
    _require(new["choices"] is None and old["unit"] is not None, "unknown numeric semantics")
    _require(not old["discrete"] or old["step"] is not None, "unknown discrete domain")
    _require(old["step"] == new["step"] and new["min"] <= old["min"] <= old["max"] <= new["max"],
             "changed step or narrowed range")
    _in_range(new, old["min"])
    return None


def migrate(old_node, new_node, state, mapping):
    """Preview one explicit key migration. ValueError means no candidate is available."""
    old, new = _parameters(old_node), _parameters(new_node)
    _require(old_node["typeId"] == new_node["typeId"], "changed node type")
    _require(type(mapping) is dict and mapping.keys() == old.keys()
             and all(type(k) is str and k in new for k in mapping.values())
             and len(set(mapping.values())) == len(mapping), "mapping must be total and injective")
    candidate = _copy_state(state)
    _require(type(candidate) is dict and candidate.get("typeId") == old_node["typeId"]
             and candidate.get("version") == old_node["version"], "wrong source state")
    base = candidate.get("base")
    _require(type(base) is dict and base.keys() <= old.keys(), "unknown base key")
    conversions, changes = {}, []
    for key in sorted(old):
        target = mapping[key]
        before, after = old[key], new[target]
        conversions[key] = _conversion(before, after)
        fields = {}
        for name in sorted(before):
            left, right = before[name], after[name]
            if name == "choices" and left is not None:
                left = {c["token"]: dict(c) for c in left}
                right = {c["token"]: dict(c) for c in right}
            if left != right:
                fields[name] = {"before": left, "after": right}
        if fields:
            changes.append({"from": key, "to": target, "fields": fields})

    def convert(key, value):
        _in_range(old[key], value)
        choices = conversions[key]
        if choices is not None:
            _require(value in choices, "unknown saved choice")
            value = choices[value]
        _in_range(new[mapping[key]], value)
        return value

    candidate["base"] = {mapping[k]: convert(k, v) for k, v in base.items()}
    for lane in _array(candidate.get("automation"), 1024):
        _require(type(lane) is dict, "invalid lane")
        key = _text(lane.get("key"))
        _require(key in old and old[key]["automatable"] is True
                 and new[mapping[key]]["automatable"] is True, "unresolved automation")
        lane["key"] = mapping[key]
        for point in _array(lane.get("points"), 100_000):
            _require(type(point) is dict, "invalid point")
            point["value"] = convert(key, point.get("value"))
    candidate["version"] = new_node["version"]
    diff = {"from": old_node["version"], "to": new_node["version"], "changes": changes,
            "added": sorted(new.keys() - set(mapping.values()))}
    return {"candidate": candidate, "diff": diff, "requiresApproval": True}
