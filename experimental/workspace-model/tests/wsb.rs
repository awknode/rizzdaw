use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

const VECTORS: &str = include_str!("../vectors/legacy-layout-v1.json");
const PANELS: [&str; 5] = ["arrange", "browser", "editor", "mixer", "devices"];
const WARNINGS: [&str; 5] = [
    "active-bottom-tab-floated-fallback-editor",
    "inactive-bottom-heights-not-represented",
    "empty-bottom-slot-omitted",
    "os-window-state-not-represented",
    "browser-ratio-clamped-to-9999",
];

fn case<'a>(document: &'a Value, name: &str) -> &'a Value {
    document["cases"]
        .as_array()
        .expect("cases array")
        .iter()
        .find(|case| case["name"] == name)
        .unwrap_or_else(|| panic!("missing vector case {name}"))
}

fn walk_tree(node: &Value, panels: &mut BTreeSet<String>, groups: &mut BTreeSet<u64>, path: &str) {
    if let Some(tabs) = node.get("tabs") {
        let id = tabs["id"].as_u64().expect("tab group id");
        assert!(groups.insert(id), "{path}: duplicate group {id}");
        let members = tabs["members"].as_array().expect("tab members");
        assert!(!members.is_empty(), "{path}: empty tab group");
        let active = tabs["active"].as_str().expect("active panel");
        assert!(
            members.iter().any(|member| member.as_str() == Some(active)),
            "{path}: active tab is not a member"
        );
        for member in members {
            let panel = member.as_str().expect("panel name");
            assert!(PANELS.contains(&panel), "{path}: unknown panel {panel}");
            assert!(
                panels.insert(panel.to_owned()),
                "{path}: repeated panel ownership {panel}"
            );
        }
        return;
    }

    let split = node.get("split").expect("tree node must be tabs or split");
    let id = split["id"].as_u64().expect("split group id");
    assert!(groups.insert(id), "{path}: duplicate group {id}");
    let ratio = split["ratio_bp"].as_u64().expect("split ratio");
    assert!((1..=9999).contains(&ratio), "{path}: invalid ratio {ratio}");
    let axis = split["axis"].as_str().expect("split axis");
    assert!(
        matches!(axis, "horizontal" | "vertical"),
        "{path}: bad axis"
    );
    walk_tree(&split["first"], panels, groups, &format!("{path}/first"));
    walk_tree(&split["second"], panels, groups, &format!("{path}/second"));
}

fn find_tabs(node: &Value, group: u64) -> Option<&Value> {
    if let Some(tabs) = node.get("tabs") {
        return (tabs["id"].as_u64() == Some(group)).then_some(tabs);
    }
    let split = node.get("split")?;
    find_tabs(&split["first"], group).or_else(|| find_tabs(&split["second"], group))
}

fn bool_field(case: &Value, field: &str) -> bool {
    case["legacy"][field]
        .as_bool()
        .unwrap_or_else(|| panic!("legacy field {field} must be bool"))
}

fn validate_expected(case: &Value) {
    let name = case["name"].as_str().expect("case name");
    let expected = &case["expected"];
    let mut panels = BTreeSet::new();
    let mut groups = BTreeSet::new();
    walk_tree(
        &expected["main"],
        &mut panels,
        &mut groups,
        &format!("{name}/main"),
    );

    let canonical_order = ["mixer", "devices", "editor", "browser"];
    let mut last_float_index = 0usize;
    for (index, floating) in expected["floats"]
        .as_array()
        .expect("floats array")
        .iter()
        .enumerate()
    {
        let panel = floating["panel"].as_str().expect("float panel");
        assert!(PANELS.contains(&panel), "{name}: unknown float panel");
        assert!(
            panels.insert(panel.to_owned()),
            "{name}: repeated floating panel ownership {panel}"
        );
        assert!(groups.insert(floating["group"].as_u64().expect("float group")));
        let order = canonical_order
            .iter()
            .position(|candidate| *candidate == panel)
            .expect("canonical float panel");
        if index > 0 {
            assert!(
                order > last_float_index,
                "{name}: floating windows are not in canonical order"
            );
        }
        last_float_index = order;
        let rect = floating["rect"].as_array().expect("float rect");
        assert_eq!(rect.len(), 4, "{name}: rect must have four fields");
        for value in rect {
            assert!(value.as_f64().is_some_and(f64::is_finite));
        }
        assert!(rect[2].as_f64().expect("width") >= 0.0);
        assert!(rect[3].as_f64().expect("height") >= 0.0);
    }

    for closed in expected["closed"].as_array().expect("closed array") {
        if let Some(panel) = closed.get("panel") {
            let panel = panel.as_str().expect("closed panel name");
            assert!(PANELS.contains(&panel), "{name}: unknown closed panel");
            assert!(
                panels.insert(panel.to_owned()),
                "{name}: repeated closed panel ownership {panel}"
            );
        } else {
            walk_tree(
                &closed["group"],
                &mut panels,
                &mut groups,
                &format!("{name}/closed"),
            );
        }
    }

    let collapsed_groups = expected["collapsed"]
        .as_array()
        .expect("collapsed array")
        .iter()
        .map(|group| group.as_u64().expect("collapsed group id"))
        .collect::<BTreeSet<_>>();

    let browser_floating = bool_field(case, "float_browser");
    let browser_open = bool_field(case, "browser_open");
    let browser_group = find_tabs(&expected["main"], 11);
    if browser_floating {
        assert!(
            browser_group.is_none(),
            "{name}: floated browser remains docked"
        );
    } else {
        assert!(
            browser_group.is_some(),
            "{name}: missing docked/collapsed browser"
        );
        assert_eq!(
            collapsed_groups.contains(&11),
            !browser_open,
            "{name}: browser collapsed state does not match browser_open"
        );
    }

    let bottom_panels = ["editor", "mixer", "devices"];
    let docked_bottom = bottom_panels
        .iter()
        .copied()
        .filter(|panel| !bool_field(case, &format!("float_{panel}")))
        .collect::<Vec<_>>();
    let bottom_group = find_tabs(&expected["main"], 12);
    if docked_bottom.is_empty() {
        assert!(bottom_group.is_none(), "{name}: empty bottom group exists");
    } else {
        let bottom_group = bottom_group.expect("docked bottom group");
        let members = bottom_group["members"]
            .as_array()
            .expect("bottom members")
            .iter()
            .map(Value::as_str)
            .collect::<Option<Vec<_>>>()
            .expect("bottom member strings");
        assert_eq!(members, docked_bottom, "{name}: bottom members differ");
        let legacy_active = case["legacy"]["bottom_tab"].as_str().expect("bottom tab");
        let expected_active = if docked_bottom.contains(&legacy_active) {
            legacy_active
        } else {
            docked_bottom[0]
        };
        assert_eq!(
            bottom_group["active"].as_str().expect("active bottom"),
            expected_active,
            "{name}: bottom active fallback differs"
        );
        assert_eq!(
            collapsed_groups.contains(&12),
            !bool_field(case, "bottom_open"),
            "{name}: bottom collapsed state does not match bottom_open"
        );
    }

    let mut collapsed_seen = BTreeSet::new();
    for collapsed in expected["collapsed"].as_array().expect("collapsed array") {
        let group = collapsed.as_u64().expect("collapsed group id");
        assert!(
            groups.contains(&group),
            "{name}: unknown collapsed group {group}"
        );
        assert!(
            collapsed_seen.insert(group),
            "{name}: repeated collapsed group"
        );
    }

    assert_eq!(
        panels,
        PANELS.iter().map(|panel| (*panel).to_owned()).collect(),
        "{name}: vector must account for every canonical panel exactly once"
    );
    for warning in expected["warnings"].as_array().expect("warnings array") {
        let warning = warning.as_str().expect("warning string");
        assert!(
            WARNINGS.contains(&warning),
            "{name}: undocumented warning {warning}"
        );
    }
}

#[test]
fn wsb_legacy_layout_vectors_are_structurally_complete_and_non_overlapping() {
    let document: Value = serde_json::from_str(VECTORS).expect("vector JSON parses");
    assert_eq!(
        document["format"],
        "rizz-workspace-legacy-layout-mapping-vectors"
    );
    assert_eq!(document["version"], 1);
    let cases = document["cases"].as_array().expect("cases array");
    assert_eq!(cases.len(), 12);

    let mut names = BTreeSet::new();
    let mut expected_count = 0usize;
    let mut error_count = 0usize;
    for case in cases {
        let name = case["name"].as_str().expect("case name");
        assert!(names.insert(name.to_owned()), "duplicate case {name}");
        match (case.get("expected"), case.get("expect_error")) {
            (Some(_), None) => {
                expected_count += 1;
                validate_expected(case);
            }
            (None, Some(error)) => {
                error_count += 1;
                assert!(
                    error
                        .as_str()
                        .expect("error string")
                        .starts_with("missing-")
                );
            }
            _ => panic!("{name}: exactly one of expected or expect_error is required"),
        }
    }
    assert_eq!(expected_count, 10);
    assert_eq!(error_count, 2);
}

#[test]
fn wsb_golden_vectors_pin_exact_ratio_and_float_conversion() {
    let document: Value = serde_json::from_str(VECTORS).expect("vector JSON parses");

    let default = case(&document, "default-editor-bottom");
    assert_eq!(
        default["expected"]["main"]["split"]["ratio_bp"], 1_667,
        "320 / 1920 logical width rounds to 1667 bp"
    );
    assert_eq!(
        default["expected"]["main"]["split"]["second"]["split"]["ratio_bp"], 7_222,
        "1080 logical height minus 300 bottom height rounds to 7222 bp arrange share"
    );
    assert_eq!(default["expected"]["collapsed"], serde_json::json!([11]));

    let fractional = case(&document, "browser-docked-mixer-active-fractional-scale");
    assert_eq!(
        fractional["expected"]["main"]["split"]["ratio_bp"], 1_563,
        "320 / 2048 logical width rounds to 1563 bp"
    );
    assert_eq!(
        fractional["expected"]["main"]["split"]["second"]["split"]["ratio_bp"], 7_396,
        "(1152 - 210) / 1152 rounds to 7396 bp"
    );

    let floated_mixer = case(&document, "active-mixer-floated-falls-back-to-editor");
    assert_eq!(
        floated_mixer["expected"]["main"]["split"]["second"]["split"]["ratio_bp"], 6_407,
        "(1080 - 388) / 1080 rounds to 6407 bp"
    );

    let floated_devices = case(&document, "devices-and-browser-floating-in-canonical-order");
    assert_eq!(
        floated_devices["expected"]["main"]["split"]["ratio_bp"], 7_593,
        "(1080 - 260) / 1080 rounds to 7593 bp"
    );

    let scaled_float = case(&document, "bottom-collapsed-with-mixer-floating");
    assert_eq!(
        scaled_float["expected"]["floats"][0]["rect"],
        serde_json::json!([80.0, 64.0, 736.0, 512.0]),
        "100,80 920x640 physical at scale 1.25 maps to 80,64 736x512 logical"
    );

    let clamped = case(
        &document,
        "oversized-browser-ratio-clamps-to-basis-point-bound",
    );
    assert_eq!(clamped["expected"]["main"]["split"]["ratio_bp"], 9_999);
}

#[test]
fn wsb_error_vectors_are_explicitly_named() {
    let document: Value = serde_json::from_str(VECTORS).expect("vector JSON parses");
    let errors = document["cases"]
        .as_array()
        .expect("cases array")
        .iter()
        .filter_map(|case| case.get("expect_error").and_then(Value::as_str))
        .collect::<Vec<_>>();
    assert_eq!(
        errors,
        [
            "missing-main-placement-for-ratio",
            "missing-floating-placement:mixer"
        ]
    );

    let mut warning_frequency = BTreeMap::<&str, usize>::new();
    for case in document["cases"].as_array().expect("cases array") {
        if let Some(expected) = case.get("expected") {
            for warning in expected["warnings"].as_array().expect("warnings") {
                *warning_frequency
                    .entry(warning.as_str().expect("warning"))
                    .or_default() += 1;
            }
        }
    }
    assert_eq!(
        warning_frequency["active-bottom-tab-floated-fallback-editor"],
        4
    );
    assert_eq!(warning_frequency["empty-bottom-slot-omitted"], 1);
    assert_eq!(warning_frequency["os-window-state-not-represented"], 1);
}
