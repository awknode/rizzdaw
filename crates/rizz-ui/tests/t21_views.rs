//! T-21 interaction tests for the pure mixer and device-chain views.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use egui_kittest::wgpu::{WgpuTestRenderer, create_render_state, default_wgpu_setup};
use rizz_core::document::BuiltinKind;
use rizz_core::edit::{DeviceTarget, EditCommand, TrackMix};
use rizz_core::ids::TrackId;
use rizz_ui::theme;
use rizz_ui::views::devices::{
    DeviceChainAction, DeviceChainView, FakeDeviceData, apply_command_to_data, filter_y_to_db,
    norm_to_freq,
};
use rizz_ui::views::mixer::{MasterStripData, MixerAction, MixerData, MixerStripData, MixerView};
use rizz_ui::views::visualizer::{Visualizer, VisualizerAction, VisualizerInput, VisualizerMode};
use rizz_ui::views::{StereoMeterData, devices};

struct DeviceState {
    view: DeviceChainView,
    chain: devices::DeviceChainData,
    actions: Vec<DeviceChainAction>,
}

fn device_harness() -> Harness<'static, DeviceState> {
    let chain = FakeDeviceData::chain(DeviceTarget::Track(TrackId::from_u128(77)), 100);
    Harness::builder()
        .with_size(egui::vec2(1280.0, 430.0))
        .with_theme(egui::Theme::Dark)
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, s: &mut DeviceState| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ui, |ui| {
                        let actions = s.view.show(ui, &s.chain);
                        // The real consumer will apply commands to the document. Tests use the
                        // view-local adapter so multi-frame drags behave like a live session.
                        for action in &actions {
                            if let DeviceChainAction::Command(cmd) = action {
                                apply_command_to_data(&mut s.chain, cmd);
                            }
                        }
                        s.actions.extend(actions);
                    });
            },
            DeviceState {
                view: DeviceChainView::new(),
                chain,
                actions: Vec::new(),
            },
        )
}

fn set_param_values(actions: &[DeviceChainAction], key: &str) -> Vec<f32> {
    actions
        .iter()
        .filter_map(|a| match a {
            DeviceChainAction::Command(EditCommand::SetParam { key: k, value, .. }) if k == key => {
                Some(*value)
            }
            _ => None,
        })
        .collect()
}

fn gesture_counts(actions: &[DeviceChainAction], label: &str) -> (usize, usize) {
    let begin = actions
        .iter()
        .filter(|a| matches!(a, DeviceChainAction::BeginGesture(l) if l == label))
        .count();
    let end = actions
        .iter()
        .filter(|a| matches!(a, DeviceChainAction::EndGesture))
        .count();
    (begin, end)
}

#[test]
fn bypassed_peak_drag_does_not_edit_or_begin_a_gesture() {
    let mut h = device_harness();
    h.state_mut().chain.devices[1].enabled = false;
    h.run_steps(2);
    let rect = h.get_by_label("Filter frequency and gain handle").rect();
    let end = rect.center() + egui::vec2(36.0, -14.0);
    h.drag_at(rect.center());
    h.run_steps(1);
    h.hover_at(end);
    h.run_steps(1);
    h.drop_at(end);
    h.run_steps(2);
    let actions = &h.state().actions;
    assert!(actions.is_empty(), "bypassed filter emitted {actions:?}");
}

#[test]
fn filter_handle_drag_emits_frequency_and_gain_in_one_gesture() {
    let mut h = device_harness();
    h.run_steps(2);
    let node = h.get_by_label("Filter frequency and gain handle");
    let rect = node.rect();
    let start = rect.center();
    let end = egui::pos2(
        rect.left() + rect.width() * 0.70,
        rect.top() + rect.height() * 0.25,
    );

    h.drag_at(start);
    h.run_steps(1);
    h.hover_at(egui::pos2(
        rect.left() + rect.width() * 0.60,
        rect.top() + rect.height() * 0.38,
    ));
    h.run_steps(1);
    h.hover_at(end);
    h.run_steps(1);
    h.drop_at(end);
    h.run_steps(2);

    let actions = &h.state().actions;
    assert_eq!(gesture_counts(actions, "Filter Curve"), (1, 1));
    let freqs = set_param_values(actions, "freq_hz");
    let gains = set_param_values(actions, "gain_db");
    assert!(!freqs.is_empty(), "missing freq_hz SetParam");
    assert!(!gains.is_empty(), "missing gain_db SetParam");
    let expected_freq = norm_to_freq(0.70);
    let expected_gain = filter_y_to_db(0.25);
    let freq = *freqs.last().expect("frequency");
    let gain = *gains.last().expect("gain");
    assert!(
        ((freq - expected_freq) / expected_freq).abs() < 0.03,
        "freq {freq}, expected {expected_freq}"
    );
    assert!(
        (gain - expected_gain).abs() < 0.2,
        "gain {gain}, expected {expected_gain}"
    );
}

#[test]
fn compressor_key_controls_fit_one_row_and_keep_accessible_titles() {
    let mut h = device_harness();
    h.run_steps(3);
    let key = h.get_by_label("Key").rect();
    let hp = h.get_by_label("Key high-pass").rect();
    let cutoff = h.get_by_label("Key cutoff").rect();
    assert_eq!(key.top(), hp.top());
    assert_eq!(hp.top(), cutoff.top());
    assert!(key.right() <= hp.left() && hp.right() <= cutoff.left());
    assert!(hp.width() >= 80. && cutoff.right() <= 1280.);
    assert!(key.bottom() - h.get_by_label("Threshold").rect().top() < 230.);
}

#[test]
fn filter_removal_or_bypass_closes_capture_once() {
    for remove in [true, false] {
        let mut h = device_harness();
        h.run_steps(2);
        let start = h
            .get_by_label("Filter frequency and gain handle")
            .rect()
            .center();
        let end = start + egui::vec2(40., -16.);
        h.drag_at(start);
        h.run_steps(1);
        h.hover_at(end);
        h.run_steps(1);
        assert_eq!(gesture_counts(&h.state().actions, "Filter Curve"), (1, 0));
        h.state_mut().actions.clear();
        if remove {
            h.state_mut().chain.devices.remove(1);
        } else {
            h.state_mut().chain.devices[1].enabled = false;
        }
        h.run_steps(2);
        assert_eq!(h.state().actions, [DeviceChainAction::EndGesture]);
        h.drop_at(end);
        h.run_steps(2);
        assert_eq!(h.state().actions, [DeviceChainAction::EndGesture]);
    }
}

#[test]
fn skipping_devices_during_a_filter_drag_preserves_independent_undo() {
    use rizz_ui::app_shell::{Workspace, layout::DockTab};
    use rizz_ui::model::{DocumentController, ModelAction, UiModel};
    use rizz_ui::{LayoutState, RizzUi};

    struct State {
        shell: Option<RizzUi>,
        editor: DocumentController,
        workspace: Workspace,
    }
    for (control, replace) in [("Filter frequency handle", true), ("Frequency", false)] {
        let id = rizz_core::DeviceId::new();
        let mut editor = DocumentController::empty();
        editor
            .edit(EditCommand::AddDevice {
                target: DeviceTarget::Master,
                index: 0,
                id,
                kind: rizz_core::DeviceKind::Builtin(BuiltinKind::Filter),
            })
            .unwrap();
        let start_doc = editor.document().clone();
        let before = editor.undo_len();
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280., 800.))
            .with_context_setup(theme::install)
            .build_ui_state(
                |ui, state: &mut State| {
                    let shell = state.shell.get_or_insert_with(|| {
                        RizzUi::with_layout(
                            ui.ctx(),
                            LayoutState {
                                dock_tab: DockTab::Devices,
                                dock_height: 360.,
                                ..LayoutState::default()
                            },
                        )
                    });
                    shell.ui_in_workspace(ui, &mut state.editor, state.workspace);
                },
                State {
                    shell: None,
                    editor,
                    workspace: Workspace::default(),
                },
            );
        h.run_steps(3);
        let start = h.get_by_label(control).rect().center();
        let end = start + egui::vec2(44., -32.);
        h.drag_at(start);
        h.run_steps(1);
        h.hover_at(end);
        h.run_steps(2);
        let edited = h.state().editor.document().clone();
        assert_ne!(edited, start_doc, "{control}");
        if replace {
            h.state_mut().workspace.replace_dock = true;
        } else {
            h.state_mut().shell.as_mut().unwrap().layout.dock_tab = DockTab::Mixer;
        }
        h.run_steps(2);
        h.drop_at(end);
        h.run_steps(2);
        let state = h.state_mut();
        state
            .editor
            .edit(EditCommand::SetDeviceEnabled {
                device: id,
                enabled: false,
            })
            .unwrap();
        assert_eq!(state.editor.undo_len(), before + 2);
        state.editor.apply(ModelAction::Undo).unwrap();
        assert_eq!(state.editor.document(), &edited);
        state.workspace.replace_dock = false;
        state.shell.as_mut().unwrap().layout.dock_tab = DockTab::Devices;
        h.run_steps(3);
        assert_eq!(h.state().editor.undo_len(), before + 1);
        h.state_mut().editor.apply(ModelAction::Undo).unwrap();
        assert_eq!(h.state().editor.document(), &start_doc);
    }
}

#[test]
fn filter_help_tracks_mode_and_frequency_knob_accepts_keyboard() {
    use egui_kittest::kittest::NodeT;
    let mut h = device_harness();
    h.run_steps(2);
    let peak = h.get_by_label("Filter frequency and gain handle");
    assert!(
        peak.accesskit_node()
            .description()
            .unwrap()
            .contains("vertically for gain")
    );
    let card = &mut h.state_mut().chain.devices[1];
    card.params
        .iter_mut()
        .find(|p| p.desc.key == "mode")
        .unwrap()
        .value = 0.;
    h.run_steps(2);
    let help = h
        .get_by_label("Filter frequency handle")
        .accesskit_node()
        .description()
        .unwrap();
    assert!(!help.to_lowercase().contains("gain"));
    assert!(help.contains("Frequency knob"));
    h.get_by_label("Frequency").focus();
    h.run_steps(1);
    assert!(h.get_by_label("Frequency").is_focused());
    h.key_press(egui::Key::ArrowUp);
    h.run_steps(2);
    assert!(set_param_values(&h.state().actions, "freq_hz")[0] > 1250.);
}

#[test]
fn peak_gain_only_update_and_empty_release_undo_as_one_edit() {
    use rizz_ui::model::{DocumentController, ModelAction, UiModel};
    let mut h = device_harness();
    h.run_steps(2);
    let card = &h.state().chain.devices[1];
    let mut ctl = DocumentController::empty();
    ctl.edit(EditCommand::AddDevice {
        target: DeviceTarget::Master,
        index: 0,
        id: card.id,
        kind: rizz_core::document::DeviceKind::Builtin(BuiltinKind::Filter),
    })
    .unwrap();
    for p in &card.params {
        ctl.edit(EditCommand::SetParam {
            device: card.id,
            key: p.desc.key.into(),
            value: p.value,
        })
        .unwrap();
    }
    let values = |c: &DocumentController| {
        let params = c.document().master().devices()[0].params();
        (
            params.get("freq_hz").unwrap(),
            params.get("gain_db").unwrap(),
        )
    };
    let before = ctl.undo_len();
    let rect = h.get_by_label("Filter frequency and gain handle").rect();
    let end = rect.center() + egui::vec2(50., -19.);
    h.drag_at(rect.center());
    h.run_steps(1);
    h.hover_at(egui::pos2(end.x, rect.center().y));
    h.run_steps(1);
    let split = h.state().actions.len();
    h.hover_at(end);
    h.run_steps(1);
    assert!(
        matches!(&h.state().actions[split..], [DeviceChainAction::Command(EditCommand::SetParam {key,..})] if key == "gain_db")
    );
    let release = h.state().actions.len();
    h.drop_at(end);
    h.run_steps(2);
    assert_eq!(
        &h.state().actions[release..],
        &[DeviceChainAction::EndGesture]
    );
    for action in h.state().actions.clone() {
        ctl.apply(match action {
            DeviceChainAction::BeginGesture(label) => ModelAction::BeginGesture(label),
            DeviceChainAction::Command(cmd) => ModelAction::Edit(cmd),
            DeviceChainAction::EndGesture => ModelAction::EndGesture,
            other => panic!("unexpected {other:?}"),
        })
        .unwrap();
    }
    assert_eq!(ctl.undo_len(), before + 1);
    let edited = values(&ctl);
    assert!(edited.0 > 1250. && (edited.1 - 12.).abs() < 0.1);
    ctl.apply(ModelAction::Undo).unwrap();
    assert_eq!(values(&ctl), (1250., 5.));
    ctl.apply(ModelAction::Redo).unwrap();
    assert_eq!(values(&ctl), edited);
}

#[test]
fn one_param_knob_drag_is_one_gesture() {
    let mut h = device_harness();
    h.run_steps(2);
    let node = h.get_by_label("Frequency");
    let rect = node.rect();
    let start = rect.center();
    let end = egui::pos2(start.x, start.y - 42.0);

    h.drag_at(start);
    h.run_steps(1);
    h.hover_at(egui::pos2(start.x, start.y - 18.0));
    h.run_steps(1);
    h.hover_at(end);
    h.run_steps(1);
    h.drop_at(end);
    h.run_steps(2);

    let actions = &h.state().actions;
    assert_eq!(gesture_counts(actions, "Filter Frequency"), (1, 1));
    assert!(
        !set_param_values(actions, "freq_hz").is_empty(),
        "knob drag emitted no frequency edits"
    );
}

#[test]
fn bypass_drag_reorder_and_remove_emit_device_commands() {
    let mut h = device_harness();
    h.run_steps(2);
    let filter_id = h
        .state()
        .chain
        .devices
        .iter()
        .find(|d| d.type_id == BuiltinKind::Filter.type_str())
        .expect("filter card")
        .id;

    h.get_by_label("Filter enabled").click();
    h.run_steps(2);

    let handle = h.get_by_label("Drag Filter to reorder");
    let start = handle.rect().center();
    let end = egui::pos2(start.x - 230.0, start.y);
    h.drag_at(start);
    h.run_steps(1);
    h.hover_at(egui::pos2(start.x - 120.0, start.y));
    h.run_steps(1);
    h.hover_at(end);
    h.run_steps(1);
    h.drop_at(end);
    h.run_steps(2);

    h.get_by_label("Filter menu").click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::Role::Button, "Remove")
        .click();
    h.run_steps(2);

    let actions = &h.state().actions;
    assert!(
        actions.iter().any(|a| matches!(
            a,
            DeviceChainAction::Command(EditCommand::SetDeviceEnabled { device, enabled: false })
                if *device == filter_id
        )),
        "missing bypass command"
    );
    assert!(
        actions.iter().any(|a| matches!(
            a,
            DeviceChainAction::Command(EditCommand::MoveDevice { device, index: 0, .. })
                if *device == filter_id
        )),
        "missing drag reorder command"
    );
    assert!(
        actions.iter().any(|a| matches!(
            a,
            DeviceChainAction::Command(EditCommand::RemoveDevice { device })
                if *device == filter_id
        )),
        "missing remove command"
    );
}

#[test]
fn picker_insertion_emits_add_device() {
    let mut h = device_harness();
    h.run_steps(2);
    h.get_by_label("Insert device at position 1").click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::Role::Button, "Compressor")
        .click();
    h.run_steps(2);

    assert!(
        h.state().actions.iter().any(|a| matches!(
            a,
            DeviceChainAction::Command(EditCommand::AddDevice {
                kind: rizz_core::document::DeviceKind::Builtin(BuiltinKind::Compressor),
                index: 0,
                ..
            })
        )),
        "missing Compressor AddDevice command: {:?}",
        h.state().actions
    );
}

struct MixerState {
    view: MixerView,
    actions: Vec<MixerAction>,
}

fn mixer_harness() -> Harness<'static, MixerState> {
    Harness::builder()
        .with_size(egui::vec2(700.0, 430.0))
        .with_theme(egui::Theme::Dark)
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, s: &mut MixerState| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ui, |ui| {
                        let data = MixerData {
                            tracks: vec![MixerStripData {
                                track_id: TrackId::from_u128(9),
                                name: "Kick".to_owned(),
                                color: theme::ACCENT_A,
                                volume_db: -3.0,
                                pan: 0.0,
                                mute: false,
                                solo: false,
                                meter: StereoMeterData::default(),
                                selected: false,
                            }],
                            master: MasterStripData {
                                volume_db: 0.0,
                                meter: StereoMeterData::default(),
                            },
                        };
                        s.actions.extend(s.view.show(ui, &data));
                    });
            },
            MixerState {
                view: MixerView::new(),
                actions: Vec::new(),
            },
        )
}

#[test]
fn mute_and_solo_clicks_emit_track_mix_commands() {
    let mut h = mixer_harness();
    h.run_steps(2);
    h.get_by_label("Mute Kick").click();
    h.run_steps(1);
    h.get_by_label("Solo Kick").click();
    h.run_steps(1);

    let mut saw_mute = false;
    let mut saw_solo = false;
    for action in &h.state().actions {
        if let MixerAction::Command(EditCommand::SetTrackMix { track, mix }) = action {
            assert_eq!(*track, TrackId::from_u128(9));
            saw_mute |= matches!(mix, TrackMix::Mute(true));
            saw_solo |= matches!(mix, TrackMix::Solo(true));
        }
    }
    assert!(saw_mute, "missing mute command");
    assert!(saw_solo, "missing solo command");
}

struct VizState {
    visualizer: Visualizer,
    actions: Vec<VisualizerAction>,
}

#[test]
fn visualizer_toggles_to_spectrum_and_paints_through_wgpu() {
    let rs = create_render_state(
        default_wgpu_setup(),
        egui_wgpu::RendererOptions::PREDICTABLE,
    );
    rizz_ui::views::visualizer::install(&rs);
    let renderer = WgpuTestRenderer::from_render_state(rs);
    let mut h = Harness::builder()
        .with_size(egui::vec2(360.0, 120.0))
        .with_theme(egui::Theme::Dark)
        .with_context_setup(theme::install)
        .with_render_every_step(true)
        .renderer(renderer)
        .build_ui_state(
            |ui, s: &mut VizState| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ui, |ui| {
                        // A bin-centred sine gives the spectrum renderer a strong,
                        // deterministic peak. `show` must exercise the wgpu callback.
                        let samples: Vec<f32> =
                            (0..512).map(|i| (i as f32 * 0.19).sin() * 0.8).collect();
                        s.actions.extend(s.visualizer.show(
                            ui,
                            egui::vec2(220.0, 36.0),
                            VisualizerInput {
                                samples: &samples,
                                playing: true,
                                sample_rate: 48_000,
                            },
                        ));
                    });
            },
            VizState {
                visualizer: Visualizer::new(),
                actions: Vec::new(),
            },
        );
    h.run_steps(2);
    h.render().expect("wgpu oscilloscope frame");
    assert_eq!(h.state().visualizer.mode(), VisualizerMode::Oscilloscope);

    h.get_by_label("OSC").click();
    h.run_steps(2);
    h.render().expect("wgpu spectrum frame");
    assert_eq!(h.state().visualizer.mode(), VisualizerMode::Spectrum);
    assert!(
        h.state()
            .actions
            .contains(&VisualizerAction::SetMode(VisualizerMode::Spectrum)),
        "missing spectrum mode action"
    );
}
