use rizz_workspace_model::{
    Axis, CodecError, GroupId, LayoutNode, MAX_WORKSPACE_CODEC_BYTES, PanelAvailability,
    PanelCatalog, PanelDecodeFact, PanelId, PanelSanitizeAction, PanelSpec, Size, SplitGroup,
    TabGroup, ValidationError, Workspace, WorkspaceRestoreStage, drop_unavailable_panel_policy,
    encode_workspace, restore_workspace_with_report, strict_panel_policy,
};

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("valid size")
}

fn spec(id: u64) -> PanelSpec {
    PanelSpec {
        id: PanelId(id),
        kind: format!("panel-{id}"),
        min_size: size(10.0, 10.0),
    }
}

fn catalog() -> PanelCatalog {
    PanelCatalog::new(vec![spec(1), spec(2)]).expect("catalog")
}

fn tab(id: u64, panel: u64) -> LayoutNode {
    LayoutNode::Tabs(TabGroup {
        id: GroupId(id),
        members: vec![PanelId(panel)],
        active: PanelId(panel),
    })
}

fn simple_workspace() -> Workspace {
    Workspace::new(tab(1, 1), Vec::new())
}

fn split_workspace() -> Workspace {
    Workspace::new(
        LayoutNode::Split(SplitGroup {
            id: GroupId(100),
            axis: Axis::Horizontal,
            ratio_bp: 5_000,
            first: Box::new(tab(1, 1)),
            second: Box::new(tab(2, 2)),
        }),
        Vec::new(),
    )
}

fn encoded(workspace: &Workspace) -> String {
    String::from_utf8(encode_workspace(workspace, &catalog()).expect("encode")).expect("utf8")
}

fn report(bytes: &[u8]) -> rizz_workspace_model::WorkspaceRestoreReport {
    restore_workspace_with_report(bytes, &catalog(), &strict_panel_policy)
        .expect_err("payload should reject")
}

fn payload(
    main: String,
    panels: String,
    floats: String,
    collapsed: String,
    maximized: String,
) -> String {
    format!(
        "{{\"format\":\"rizz-workspace-model\",\"version\":1,\"revision\":0,\"panels\":{panels},\"main\":{main},\"floats\":{floats},\"closed\":[],\"collapsed\":{collapsed},\"maximized\":{maximized}}}"
    )
}

fn simple_main() -> String {
    "{\"node\":\"tabs\",\"group\":1,\"members\":[1],\"active\":1}".to_owned()
}

fn simple_bindings() -> String {
    "[{\"panel\":1,\"kind\":\"panel-1\"}]".to_owned()
}

#[test]
fn ws25_boundary_and_json_failures_have_exact_stages_and_lengths() {
    let empty = restore_workspace_with_report(&[], &catalog(), &strict_panel_policy)
        .expect_err("empty input");
    assert_eq!(empty.stage, WorkspaceRestoreStage::EmptyInput);
    assert_eq!(empty.input_len, 0);
    assert_eq!(empty.error, CodecError::EmptyInput);

    let oversized = vec![b' '; MAX_WORKSPACE_CODEC_BYTES + 1];
    let large = restore_workspace_with_report(&oversized, &catalog(), &strict_panel_policy)
        .expect_err("oversized input");
    assert_eq!(large.stage, WorkspaceRestoreStage::InputLengthBoundary);
    assert_eq!(large.input_len, MAX_WORKSPACE_CODEC_BYTES + 1);

    let malformed = report(b"{not json");
    assert_eq!(malformed.stage, WorkspaceRestoreStage::JsonSyntaxOrSchema);
    assert!(matches!(malformed.error, CodecError::Malformed { .. }));
}

#[test]
fn ws25_format_version_and_collection_duplicates_are_distinct() {
    let valid = encoded(&simple_workspace());
    let wrong_format = valid.replacen("rizz-workspace-model", "wrong-format", 1);
    assert_eq!(
        report(wrong_format.as_bytes()).stage,
        WorkspaceRestoreStage::FormatTag
    );

    let wrong_version = valid.replacen("\"version\":1", "\"version\":99", 1);
    let version_report = report(wrong_version.as_bytes());
    assert_eq!(version_report.stage, WorkspaceRestoreStage::Version);
    assert_eq!(
        version_report.error,
        CodecError::UnsupportedVersion { version: 99 }
    );

    let duplicate_collapsed = valid.replacen("\"collapsed\":[]", "\"collapsed\":[99,99]", 1);
    let duplicate = report(duplicate_collapsed.as_bytes());
    assert_eq!(duplicate.stage, WorkspaceRestoreStage::CollectionDuplicate);
    assert_eq!(
        duplicate.error,
        CodecError::DuplicateCodecEntry { field: "collapsed" }
    );
}

#[test]
fn ws25_serialized_negative_geometry_is_geometry_stage_before_topology() {
    let floating = "{\"window\":1,\"rect\":{\"x\":0.0,\"y\":0.0,\"width\":-1.0,\"height\":100.0},\"root\":{\"node\":\"tabs\",\"group\":2,\"members\":[2],\"active\":2}}";
    let json = payload(
        simple_main(),
        "[{\"panel\":1,\"kind\":\"panel-1\"},{\"panel\":2,\"kind\":\"panel-2\"}]".to_owned(),
        format!("[{floating}]"),
        "[]".to_owned(),
        "[]".to_owned(),
    );
    let report = report(json.as_bytes());
    assert_eq!(report.stage, WorkspaceRestoreStage::SerializedGeometry);
    assert!(matches!(report.error, CodecError::Geometry(_)));
}

#[test]
fn ws25_out_of_range_ratio_and_depth_map_to_precise_validation_stages() {
    let split = encoded(&split_workspace());
    let bad_ratio = split.replacen("\"ratio_bp\":5000", "\"ratio_bp\":10000", 1);
    let ratio_report = report(bad_ratio.as_bytes());
    assert_eq!(ratio_report.stage, WorkspaceRestoreStage::SplitRatioBounds);
    assert!(matches!(
        ratio_report.error,
        CodecError::Validation(ValidationError::InvalidSplitRatio {
            ratio_bp: 10_000,
            ..
        })
    ));

    let leaf = "{\"node\":\"tabs\",\"group\":100,\"members\":[1],\"active\":1}".to_owned();
    let mut deep = leaf.clone();
    for group in (1..=8).rev() {
        let second = format!(
            "{{\"node\":\"tabs\",\"group\":{},\"members\":[1],\"active\":1}}",
            200 + group
        );
        deep = format!(
            "{{\"node\":\"split\",\"group\":{group},\"axis\":\"horizontal\",\"ratio_bp\":5000,\"first\":{deep},\"second\":{second}}}"
        );
    }
    let json = payload(
        deep,
        simple_bindings(),
        "[]".to_owned(),
        "[]".to_owned(),
        "[]".to_owned(),
    );
    let depth_report = report(json.as_bytes());
    assert_eq!(depth_report.stage, WorkspaceRestoreStage::DepthBounds);
    assert!(matches!(
        depth_report.error,
        CodecError::Validation(ValidationError::MaxDepthExceeded { depth: 9, .. })
    ));
}

#[test]
fn ws25_group_ownership_and_projection_stages_are_precise() {
    let valid = encoded(&simple_workspace());
    let empty_group = valid.replacen("\"members\":[1]", "\"members\":[]", 1);
    assert_eq!(
        report(empty_group.as_bytes()).stage,
        WorkspaceRestoreStage::GroupTopology
    );

    let repeated = valid.replacen("\"members\":[1]", "\"members\":[1,1]", 1);
    assert_eq!(
        report(repeated.as_bytes()).stage,
        WorkspaceRestoreStage::OwnershipUniqueness
    );

    let unknown_collapsed = valid.replacen("\"collapsed\":[]", "\"collapsed\":[99]", 1);
    assert_eq!(
        report(unknown_collapsed.as_bytes()).stage,
        WorkspaceRestoreStage::CollapsedProjection
    );

    let unknown_maximized = valid.replacen(
        "\"maximized\":[]",
        "\"maximized\":[{\"window\":0,\"group\":99}]",
        1,
    );
    assert_eq!(
        report(unknown_maximized.as_bytes()).stage,
        WorkspaceRestoreStage::MaximizedProjection
    );
}

#[test]
fn ws25_binding_provider_and_sanitization_stages_are_distinct() {
    let valid = encoded(&simple_workspace());
    let no_binding = valid.replacen(&simple_bindings(), "[]", 1);
    let missing = report(no_binding.as_bytes());
    assert_eq!(missing.stage, WorkspaceRestoreStage::PanelBinding);
    assert_eq!(
        missing.error,
        CodecError::MissingPanelBinding { panel: PanelId(1) }
    );

    let empty_catalog = PanelCatalog::new(Vec::new()).expect("empty catalog");
    let rejected =
        restore_workspace_with_report(valid.as_bytes(), &empty_catalog, &strict_panel_policy)
            .expect_err("strict missing provider");
    assert_eq!(rejected.stage, WorkspaceRestoreStage::ProviderPolicy);
    assert!(matches!(
        rejected.error,
        CodecError::ProviderRejected {
            panel: PanelId(1),
            availability: PanelAvailability::MissingSpec
        }
    ));

    let sanitized = restore_workspace_with_report(
        valid.as_bytes(),
        &empty_catalog,
        &drop_unavailable_panel_policy,
    )
    .expect_err("sanitized empty");
    assert_eq!(sanitized.stage, WorkspaceRestoreStage::Sanitization);
    assert_eq!(sanitized.error, CodecError::EmptyAfterSanitization);
}

#[test]
fn ws25_reports_are_repeatable_and_valid_payload_still_decodes() {
    let valid = encoded(&simple_workspace());
    let decoded = restore_workspace_with_report(valid.as_bytes(), &catalog(), &strict_panel_policy)
        .expect("valid payload");
    assert_eq!(decoded.workspace, simple_workspace());
    assert!(decoded.report.is_clean());

    let corrupt = valid.replacen("\"version\":1", "\"version\":99", 1);
    let first = report(corrupt.as_bytes());
    let second = report(corrupt.as_bytes());
    assert_eq!(first, second);
}

#[test]
fn ws25_provider_policy_is_consulted_before_final_validation_but_not_for_unknown_bindings() {
    let valid = encoded(&simple_workspace());
    let calls = std::cell::RefCell::new(Vec::new());
    let policy = |fact: &PanelDecodeFact| {
        calls.borrow_mut().push(fact.panel);
        PanelSanitizeAction::Keep
    };
    let decoded = restore_workspace_with_report(valid.as_bytes(), &catalog(), &policy)
        .expect("valid with recording policy");
    assert_eq!(decoded.workspace, simple_workspace());
    assert_eq!(calls.borrow().as_slice(), &[PanelId(1)]);
}
