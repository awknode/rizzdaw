use rizz_workspace_model::{
    Axis, CodecError, FloatingRoot, GroupId, LayoutNode, PanelAvailability, PanelCatalog, PanelId,
    PanelSpec, PresetError, PresetTier, Rect, Size, SplitGroup, TabGroup, WindowId, Workspace,
    WorkspacePresetLibrary, decode_preset_library, decode_workspace, drop_unavailable_panel_policy,
    encode_preset_library, encode_workspace, strict_panel_policy,
};

const ARRANGE: PanelId = PanelId(1);
const NOTES: PanelId = PanelId(2);
const AUTOMATION: PanelId = PanelId(3);
const FORGE: PanelId = PanelId(4);
const MIXER: PanelId = PanelId(5);
const DEVICES: PanelId = PanelId(6);

fn size(width: f64, height: f64) -> Size {
    Size::new(width, height).expect("test size must be valid")
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, width, height).expect("test rect must be valid")
}

fn spec(id: PanelId, kind: &str, width: f64, height: f64) -> PanelSpec {
    PanelSpec {
        id,
        kind: kind.to_owned(),
        min_size: size(width, height),
    }
}

fn catalog() -> PanelCatalog {
    PanelCatalog::new(vec![
        spec(ARRANGE, "arrange", 960.0, 300.0),
        spec(NOTES, "notes", 720.0, 420.0),
        spec(AUTOMATION, "automation", 680.0, 360.0),
        spec(FORGE, "forge", 640.0, 480.0),
        spec(MIXER, "mixer", 360.0, 240.0),
        spec(DEVICES, "devices", 400.0, 260.0),
    ])
    .expect("fixture catalog")
}

fn catalog_without(panel: PanelId) -> PanelCatalog {
    PanelCatalog::new(
        catalog()
            .iter()
            .filter(|(_, spec)| spec.id != panel)
            .map(|(_, spec)| spec.clone()),
    )
    .expect("filtered catalog")
}

fn catalog_with_kind(panel: PanelId, kind: &str) -> PanelCatalog {
    PanelCatalog::new(catalog().iter().map(|(_, spec)| {
        let mut spec = spec.clone();
        if spec.id == panel {
            spec.kind = kind.to_owned();
        }
        spec
    }))
    .expect("kind catalog")
}

fn tabs(id: u64, members: &[PanelId], active: PanelId) -> LayoutNode {
    LayoutNode::Tabs(TabGroup {
        id: GroupId(id),
        members: members.to_vec(),
        active,
    })
}

fn split(id: u64, axis: Axis, ratio_bp: u16, first: LayoutNode, second: LayoutNode) -> LayoutNode {
    LayoutNode::Split(SplitGroup {
        id: GroupId(id),
        axis,
        ratio_bp,
        first: Box::new(first),
        second: Box::new(second),
    })
}

fn fixture() -> (Workspace, PanelCatalog) {
    let arrange = tabs(10, &[ARRANGE], ARRANGE);
    let notes_and_automation = tabs(12, &[NOTES, AUTOMATION], NOTES);
    let forge = tabs(13, &[FORGE], FORGE);
    let bottom = split(11, Axis::Horizontal, 5_000, notes_and_automation, forge);
    let main = split(9, Axis::Vertical, 3_500, arrange, bottom);
    let floating_split = split(
        20,
        Axis::Horizontal,
        4_500,
        tabs(21, &[MIXER], MIXER),
        tabs(22, &[DEVICES], DEVICES),
    );
    let floating = FloatingRoot {
        window: WindowId(1),
        rect: rect(64.0, 72.0, 1800.0, 800.0),
        root: floating_split,
    };
    (Workspace::new(main, vec![floating]), catalog())
}

fn lifecycle_fixture() -> (Workspace, PanelCatalog) {
    let (mut workspace, panels) = fixture();
    let mut close = workspace.begin_transaction();
    close.close_panel(&panels, DEVICES).expect("stage close");
    close.commit(&mut workspace, &panels).expect("commit close");
    let mut maximize = workspace.begin_transaction();
    maximize
        .maximize_group(&panels, WindowId::MAIN, GroupId(12))
        .expect("stage maximize");
    maximize
        .commit(&mut workspace, &panels)
        .expect("commit maximize");
    (workspace, panels)
}

fn json_with_version(bytes: &[u8], version: u16) -> Vec<u8> {
    let mut value: serde_json::Value = serde_json::from_slice(bytes).expect("valid source json");
    value["version"] = serde_json::json!(version);
    serde_json::to_vec(&value).expect("json")
}

#[test]
fn ws04_workspace_roundtrip_is_exact_and_byte_stable() {
    let (workspace, panels) = lifecycle_fixture();
    let bytes = encode_workspace(&workspace, &panels).expect("encode workspace");
    assert!(bytes.len() < 4 * 1024, "fixture encoding stays compact");

    let decoded = decode_workspace(&bytes, &panels, &strict_panel_policy).expect("decode strict");
    assert_eq!(decoded.workspace, workspace);
    assert!(decoded.report.is_clean());

    let reencoded = encode_workspace(&decoded.workspace, &panels).expect("re-encode");
    assert_eq!(reencoded, bytes, "load/save/load is byte stable");
}

#[test]
fn ws04_codec_rejects_empty_truncated_oversize_bad_format_and_version() {
    let (workspace, panels) = fixture();
    let bytes = encode_workspace(&workspace, &panels).expect("encode");

    assert_eq!(
        decode_workspace(&[], &panels, &strict_panel_policy).unwrap_err(),
        CodecError::EmptyInput
    );
    assert!(matches!(
        decode_workspace(&bytes[..bytes.len() / 2], &panels, &strict_panel_policy).unwrap_err(),
        CodecError::Malformed { .. }
    ));
    let oversize = vec![b' '; 64 * 1024 + 1];
    assert_eq!(
        decode_workspace(&oversize, &panels, &strict_panel_policy).unwrap_err(),
        CodecError::InputTooLarge {
            len: 64 * 1024 + 1,
            max: 64 * 1024
        }
    );

    let unsupported_version = json_with_version(&bytes, 99);
    assert_eq!(
        decode_workspace(&unsupported_version, &panels, &strict_panel_policy).unwrap_err(),
        CodecError::UnsupportedVersion { version: 99 }
    );

    let mut value: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    value["format"] = serde_json::json!("other-format");
    let bad_format = serde_json::to_vec(&value).expect("json");
    assert_eq!(
        decode_workspace(&bad_format, &panels, &strict_panel_policy).unwrap_err(),
        CodecError::UnsupportedFormat
    );
}

#[test]
fn ws04_strict_policy_rejects_missing_and_mismatched_provider_bindings() {
    let (workspace, _) = fixture();
    let full_catalog = catalog();
    let bytes = encode_workspace(&workspace, &full_catalog).expect("encode");

    let missing = catalog_without(DEVICES);
    assert_eq!(
        decode_workspace(&bytes, &missing, &strict_panel_policy).unwrap_err(),
        CodecError::ProviderRejected {
            panel: DEVICES,
            availability: PanelAvailability::MissingSpec
        }
    );

    let mismatched = catalog_with_kind(DEVICES, "foreign-devices");
    assert_eq!(
        decode_workspace(&bytes, &mismatched, &strict_panel_policy).unwrap_err(),
        CodecError::ProviderRejected {
            panel: DEVICES,
            availability: PanelAvailability::KindMismatch
        }
    );
}

#[test]
fn ws04_drop_policy_deterministically_prunes_unavailable_panel() {
    let (workspace, _) = fixture();
    let full_catalog = catalog();
    let bytes = encode_workspace(&workspace, &full_catalog).expect("encode");
    let missing = catalog_without(DEVICES);

    let decoded = decode_workspace(&bytes, &missing, &drop_unavailable_panel_policy)
        .expect("drop unavailable decode");
    assert_eq!(decoded.report.dropped_panels, vec![DEVICES]);
    assert!(decoded.report.ignored_bindings.is_empty());
    decoded
        .workspace
        .validate(&missing)
        .expect("valid after drop");
    assert!(
        rizz_workspace_model::validate_workspace(&decoded.workspace, &missing)
            .expect("metrics")
            .panel_count
            == 5
    );
    assert!(decoded.workspace.floats()[0].root.group_id() == GroupId(21));

    let reencoded = encode_workspace(&decoded.workspace, &missing).expect("encode repaired");
    let reparsed =
        decode_workspace(&reencoded, &missing, &strict_panel_policy).expect("strict repaired");
    assert_eq!(reparsed.workspace, decoded.workspace);
}

#[test]
fn ws04_drop_policy_removes_closed_panel_inventory() {
    let (workspace, _) = lifecycle_fixture();
    let full_catalog = catalog();
    let bytes = encode_workspace(&workspace, &full_catalog).expect("encode");
    let missing = catalog_without(DEVICES);

    let decoded = decode_workspace(&bytes, &missing, &drop_unavailable_panel_policy)
        .expect("drop closed panel");
    assert_eq!(decoded.report.dropped_panels, vec![DEVICES]);
    assert!(decoded.workspace.closed_items().is_empty());
    decoded
        .workspace
        .validate(&missing)
        .expect("valid after drop");
    assert_eq!(
        decoded.workspace.maximized_groups().get(&WindowId::MAIN),
        Some(&GroupId(12)),
        "unrelated projection state survives sanitization"
    );
}

#[test]
fn ws04_extra_unused_bindings_are_reported_not_fatal() {
    let (workspace, panels) = fixture();
    let bytes = encode_workspace(&workspace, &panels).expect("encode");
    let mut value: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    value["panels"]
        .as_array_mut()
        .expect("bindings array")
        .push(serde_json::json!({ "panel": 999, "kind": "foreign" }));
    let bytes = serde_json::to_vec(&value).expect("json");

    let decoded = decode_workspace(&bytes, &panels, &strict_panel_policy).expect("decode");
    assert_eq!(decoded.workspace, workspace);
    assert_eq!(decoded.report.ignored_bindings, vec![PanelId(999)]);
    assert!(decoded.report.dropped_panels.is_empty());
}

#[test]
fn ws04_invalid_serialized_topology_is_validation_error_not_panic() {
    let (workspace, panels) = fixture();
    let bytes = encode_workspace(&workspace, &panels).expect("encode");
    let mut value: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    value["main"]["ratio_bp"] = serde_json::json!(0);
    let bytes = serde_json::to_vec(&value).expect("json");

    assert!(matches!(
        decode_workspace(&bytes, &panels, &strict_panel_policy).unwrap_err(),
        CodecError::Validation(_)
    ));
}

#[test]
fn ws04_preset_crud_shadow_restore_and_reset_are_deterministic() {
    let (workspace, panels) = fixture();
    let mut library = WorkspacePresetLibrary::new();
    library
        .install_factory("Mix", &workspace, &panels)
        .expect("install factory");
    library
        .create_personal("Mine", &workspace, &panels)
        .expect("create personal");
    library
        .duplicate_personal("Mine", "Copy")
        .expect("duplicate");
    library.rename_personal("Copy", "Renamed").expect("rename");

    assert_eq!(library.effective_names(), vec!["Mine", "Mix", "Renamed"]);
    assert_eq!(library.restore("Mine").expect("mine"), workspace);

    let (mut altered, _) = fixture();
    let mut maximize = altered.begin_transaction();
    maximize
        .maximize_group(&panels, WindowId::MAIN, GroupId(12))
        .expect("stage maximize");
    maximize
        .commit(&mut altered, &panels)
        .expect("commit maximize");
    assert_ne!(altered, workspace);

    library
        .save_personal("Mix", &altered, &panels)
        .expect("shadow factory");
    assert_eq!(library.restore("Mix").expect("shadowed"), altered);
    assert_eq!(library.factory_preset("Mix").expect("factory"), &workspace);

    assert!(library.reset_personal("Mix"));
    assert_eq!(library.restore("Mix").expect("factory restored"), workspace);
    library.reset_all_personal();
    assert_eq!(library.personal_len(), 0);
    assert_eq!(library.effective_names(), vec!["Mix"]);
}

#[test]
fn ws04_preset_names_and_crud_errors_are_bounded() {
    let (workspace, panels) = fixture();
    let mut library = WorkspacePresetLibrary::new();
    for invalid in ["", " leading", "trailing ", "bad\nname"] {
        assert!(matches!(
            library.create_personal(invalid, &workspace, &panels),
            Err(PresetError::InvalidName { .. })
        ));
    }
    let long = "x".repeat(65);
    assert!(matches!(
        library.create_personal(long, &workspace, &panels),
        Err(PresetError::InvalidName { .. })
    ));

    library
        .create_personal("Mine", &workspace, &panels)
        .expect("create");
    assert!(matches!(
        library.create_personal("Mine", &workspace, &panels),
        Err(PresetError::NameAlreadyExists { .. })
    ));
    assert!(matches!(
        library.rename_personal("Missing", "Other"),
        Err(PresetError::NameNotFound { .. })
    ));
}

#[test]
fn ws04_preset_library_roundtrip_is_exact_and_reports_tiers() {
    let (workspace, panels) = fixture();
    let (mut altered, _) = fixture();
    let mut maximize = altered.begin_transaction();
    maximize
        .maximize_group(&panels, WindowId::MAIN, GroupId(12))
        .expect("stage maximize");
    maximize
        .commit(&mut altered, &panels)
        .expect("commit maximize");

    let mut library = WorkspacePresetLibrary::new();
    library
        .install_factory("Mix", &workspace, &panels)
        .expect("factory");
    library
        .save_personal("Mix", &altered, &panels)
        .expect("override");
    library
        .create_personal("Mine", &workspace, &panels)
        .expect("personal");

    let bytes = encode_preset_library(&library, &panels).expect("encode library");
    let decoded =
        decode_preset_library(&bytes, &panels, &strict_panel_policy).expect("decode library");
    assert_eq!(decoded.library, library);
    assert_eq!(decoded.reports.len(), 3);
    assert!(
        decoded
            .reports
            .iter()
            .all(|report| report.report.is_clean())
    );
    assert!(
        decoded
            .reports
            .iter()
            .any(|report| report.tier == PresetTier::Factory && report.name == "Mix")
    );
    assert!(
        decoded
            .reports
            .iter()
            .any(|report| report.tier == PresetTier::Personal && report.name == "Mix")
    );
    assert_eq!(
        encode_preset_library(&decoded.library, &panels).expect("re-encode library"),
        bytes
    );
}
