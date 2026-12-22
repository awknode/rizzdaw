use rizz_workspace_model::{
    FloatingRoot, GeometryRecoveryPolicy, GroupId, LayoutNode, MonitorWorkArea, PanelCatalog,
    PanelId, PanelSpec, Rect, Size, TabGroup, WindowId, Workspace, decode_workspace,
    encode_workspace, relocate_window_proportionally, strict_panel_policy,
};

fn rect_from_json(value: &serde_json::Value) -> Rect {
    Rect::new(
        value["x"].as_f64().expect("rect x"),
        value["y"].as_f64().expect("rect y"),
        value["width"].as_f64().expect("rect width"),
        value["height"].as_f64().expect("rect height"),
    )
    .expect("vector rect")
}

fn monitor_from_json(value: &serde_json::Value) -> MonitorWorkArea {
    MonitorWorkArea {
        key: value["key"].as_str().map(str::to_owned),
        physical_work_area: rect_from_json(value),
        scale_percent: value["scale_percent"].as_f64().expect("scale"),
    }
}

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("size")
}

fn catalog() -> PanelCatalog {
    PanelCatalog::new(
        [1, 11, 12, 13, 14]
            .into_iter()
            .map(|id| PanelSpec {
                id: PanelId(id),
                kind: format!("kind-{id}"),
                min_size: size(10.0, 10.0),
            })
            .collect::<Vec<_>>(),
    )
    .expect("catalog")
}

fn workspace_from_case(case: &serde_json::Value) -> Workspace {
    let main = LayoutNode::Tabs(TabGroup {
        id: GroupId(1),
        members: vec![PanelId(1)],
        active: PanelId(1),
    });
    let floats = case["windows"]
        .as_array()
        .expect("windows")
        .iter()
        .map(|window| {
            let window_id = window["window"].as_u64().expect("window id");
            FloatingRoot {
                window: WindowId(window_id),
                rect: rect_from_json(&window["rect"]),
                root: LayoutNode::Tabs(TabGroup {
                    id: GroupId(100 + window_id),
                    members: window["members"]
                        .as_array()
                        .expect("members")
                        .iter()
                        .map(|panel| PanelId(panel.as_u64().expect("panel")))
                        .collect(),
                    active: PanelId(window["active"].as_u64().expect("active")),
                }),
            }
        })
        .collect();
    Workspace::new(main, floats)
}

fn assert_rect_exact(actual: Rect, expected: &serde_json::Value, label: &str) {
    assert_eq!(actual, rect_from_json(expected), "{label}");
}

#[test]
fn ws29_multiwindow_restore_vectors_roundtrip_and_relocate_deterministically() {
    let vectors: serde_json::Value =
        serde_json::from_str(include_str!("../vectors/multiwindow-restore-v1.json"))
            .expect("vector json");
    assert_eq!(
        vectors["format"].as_str(),
        Some("rizz-workspace-multiwindow-restore-vectors")
    );
    assert_eq!(vectors["version"].as_u64(), Some(1));
    let policy = GeometryRecoveryPolicy {
        title_height: vectors["policy"]["title_height"].as_f64().expect("title"),
        minimum_title_width: vectors["policy"]["minimum_title_width"]
            .as_f64()
            .expect("width"),
        minimum_title_height: vectors["policy"]["minimum_title_height"]
            .as_f64()
            .expect("height"),
    };
    let cases = vectors["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 3);
    let panels = catalog();

    for case in cases {
        let name = case["name"].as_str().expect("case name");
        let workspace = workspace_from_case(case);
        workspace
            .validate(&panels)
            .expect("vector workspace validates");

        let encoded = encode_workspace(&workspace, &panels).expect("encode");
        let decoded = decode_workspace(&encoded, &panels, &strict_panel_policy).expect("decode");
        assert_eq!(decoded.workspace, workspace, "{name}: codec workspace");
        assert!(decoded.report.is_clean());
        assert_eq!(
            encode_workspace(&decoded.workspace, &panels).expect("reencode"),
            encoded,
            "{name}: codec bytes"
        );
        assert_eq!(
            decoded
                .workspace
                .floats()
                .iter()
                .map(|floating| floating.window)
                .collect::<Vec<_>>(),
            workspace
                .floats()
                .iter()
                .map(|floating| floating.window)
                .collect::<Vec<_>>(),
            "{name}: back-to-front float order"
        );

        let old_monitor = monitor_from_json(&case["old_monitor"]);
        let new_monitors = case["new_monitors"]
            .as_array()
            .expect("new monitors")
            .iter()
            .map(monitor_from_json)
            .collect::<Vec<_>>();
        let mut recovered_rects = Vec::new();
        for (floating, window_vector) in workspace
            .floats()
            .iter()
            .zip(case["windows"].as_array().expect("windows"))
        {
            let result =
                relocate_window_proportionally(floating.rect, &old_monitor, &new_monitors, policy)
                    .unwrap_or_else(|error| panic!("{name}: relocation failed: {error}"));
            let expect = &window_vector["expect"];
            assert_eq!(
                result.reference_monitor_index,
                expect["reference_monitor_index"]
                    .as_u64()
                    .expect("reference index") as usize,
                "{name}: reference index"
            );
            assert_eq!(
                result.reference_monitor_key.as_deref(),
                expect["reference_monitor_key"].as_str(),
                "{name}: reference key"
            );
            assert_rect_exact(
                result.proportional_rect,
                &expect["proportional"],
                "proportional rect",
            );
            assert_rect_exact(result.recovery.rect, &expect["recovered"], "recovered rect");
            assert_eq!(
                result.recovery.monitor_index,
                expect["monitor_index"].as_u64().expect("monitor index") as usize
            );
            assert_eq!(
                result.recovery.monitor_key.as_deref(),
                expect["monitor_key"].as_str()
            );
            assert_eq!(
                result.recovery.diagnostics.preferred_key_matched,
                expect["preferred_key_matched"].as_bool().expect("matched")
            );
            assert_eq!(
                result.recovery.diagnostics.preferred_monitor_disconnected,
                expect["preferred_monitor_disconnected"]
                    .as_bool()
                    .expect("disconnected")
            );
            assert_eq!(
                result.recovery.diagnostics.desired_was_reachable,
                expect["desired_was_reachable"]
                    .as_bool()
                    .expect("reachable")
            );
            assert_eq!(
                result.recovery.diagnostics.moved,
                expect["moved"].as_bool().expect("moved")
            );
            assert_eq!(
                result.recovery.diagnostics.resized,
                expect["resized"].as_bool().expect("resized")
            );
            recovered_rects.push(result.recovery.rect);
        }

        if name == "stacked-unplugged-monitor" {
            assert_eq!(recovered_rects.len(), 2);
            let x_overlap = (recovered_rects[0].right().min(recovered_rects[1].right())
                - recovered_rects[0].x().max(recovered_rects[1].x()))
            .max(0.0);
            let y_overlap = (recovered_rects[0].bottom().min(recovered_rects[1].bottom())
                - recovered_rects[0].y().max(recovered_rects[1].y()))
            .max(0.0);
            assert_eq!(x_overlap, 100.0, "stacked recovered overlap width");
            assert_eq!(y_overlap, 200.0, "stacked recovered overlap height");
        }
    }
}
