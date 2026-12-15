use super::*;
use egui::Event;
use egui_kittest::{Harness, kittest::Queryable};

#[test]
fn detached_1920_bank_keeps_master_and_return_visible_at_large_size() {
    use crate::model::TrackView;
    use crate::vm::mixer::layout::Size;
    use crate::vm::mixer::{Duck, SendSlot, Strip};
    use egui_kittest::wgpu::{WgpuTestRenderer, create_render_state, default_wgpu_setup};
    let mut tracks = Vec::new();
    let mut details = Vec::new();
    let mut routes = HashMap::new();
    for n in 1..=24 {
        let id = TrackId::from_u128(n);
        let name = match n {
            1 => "Bass".into(),
            2 => "Kick".into(),
            3 => "Pad".into(),
            17..=24 => format!("Return {}", n - 16),
            _ => format!("Part {n}"),
        };
        let color = theme::track_color(n as usize);
        tracks.push(MixerStripData {
            track_id: id,
            name: name.clone(),
            color,
            volume_db: 0.,
            pan: 0.,
            mute: false,
            solo: false,
            meter: StereoMeterData {
                peak_l: 0.7 / n as f32,
                peak_r: 0.65 / n as f32,
                rms_l: 0.3 / n as f32,
                rms_r: 0.25 / n as f32,
            },
            selected: false,
        });
        details.push(TrackView {
            id,
            name,
            color,
            volume_db: 0.,
            pan: 0.,
            mute: false,
            solo: false,
            clips: vec![],
            devices: if n == 1 {
                ["Auto Filter", "Shaper", "Squash"]
                    .into_iter()
                    .map(|label| crate::model::DeviceView {
                        id: rizz_core::DeviceId::new(),
                        kind_label: label.into(),
                        enabled: true,
                        params: vec![],
                    })
                    .collect()
            } else {
                vec![]
            },
            comps: vec![],
            folder: None,
        });
        routes.insert(
            id,
            Route {
                bus: if n >= 17 { Bus::Room } else { Bus::Track },
                output: None,
                send: None,
                send_db: -12.,
            },
        );
    }
    let data = MixerData {
        tracks,
        master: MasterStripData {
            volume_db: 0.,
            meter: StereoMeterData::default(),
        },
    };
    let mut view = MixerView {
        routes: Some(routes),
        ..Default::default()
    };
    let destinations: std::sync::Arc<[_]> = data.tracks[16..]
        .iter()
        .map(|t| (t.track_id, t.name.clone()))
        .collect();
    let sources: std::sync::Arc<[_]> = data.tracks[..16]
        .iter()
        .map(|t| (t.track_id, t.name.clone()))
        .collect();
    for t in &data.tracks[..16] {
        let bass = t.name == "Bass";
        view.strips.insert(
            t.track_id,
            Strip {
                revision: 1,
                track: t.track_id,
                output: None,
                sends: if bass {
                    destinations
                        .iter()
                        .enumerate()
                        .map(|(i, (target, _))| SendSlot {
                            target: *target,
                            db: -12. - i as f32,
                            pre: i % 2 == 0,
                        })
                        .collect()
                } else {
                    vec![]
                },
                duck: Duck {
                    source: bass.then_some(data.tracks[1].track_id),
                    amount_db: 9.,
                    attack_ms: 1.,
                    release_ms: 120.,
                    muted_trigger: false,
                },
                keys: vec![],
                destinations: destinations.clone(),
                sources: sources.clone(),
            },
        );
    }
    let renderer = WgpuTestRenderer::from_render_state(create_render_state(
        default_wgpu_setup(),
        egui_wgpu::RendererOptions::PREDICTABLE,
    ));
    let mut h = Harness::builder()
        .with_size(vec2(1920., 1080.))
        .with_step_dt(1.0 / 60.)
        .with_context_setup(theme::install)
        .renderer(renderer)
        .build_ui_state(
            move |ui, (view, size): &mut (MixerView, Size)| {
                view.show_detached(ui, &data, &details, size);
            },
            (view, Size::Medium),
        );
    h.run_steps(4);
    let master = h.get_by_label("Master volume").rect();
    h.get_by_label("L").click();
    h.event(Event::PointerGone);
    h.run_steps(24);
    assert_eq!(h.state().1, Size::Large);
    assert_eq!(h.get_by_label("Master volume").rect(), master);
    let first = h.get_by_label("Channel Bass").rect();
    let pinned = h.get_by_label("Channel Return 1").rect();
    assert_eq!(first.width(), 228.);
    assert_eq!(pinned.width(), 228.);
    assert!(first.right() < pinned.left() && pinned.right() < master.left());
    assert!(master.right() < 1920. && master.bottom() < 1080.);
    assert!(h.get_by_label("Squash").rect().bottom() < h.get_by_label("Bass pan").rect().top());
    let frame = h.render().expect("detached mixer snapshot");
    assert_eq!(frame.dimensions(), (1920, 1080));
    if let Some(folder) = std::env::var_os("RIZZ_W2_CAPTURE") {
        let folder = std::path::PathBuf::from(folder);
        std::fs::create_dir(&folder).unwrap();
        frame.save(folder.join("mixer-1920x1080.png")).unwrap();
    }
    h.get_by_label("Less").click();
    h.run_steps(3);
    h.get_by_label("+6").click();
    h.run_steps(3);
    assert!(h.get_by_label("Send 8 level").rect().bottom() < master.bottom());
    let track_map = h.get_by_label("Track overview").rect();
    let return_map = h.get_by_label("Return overview").rect();
    assert!(track_map.right() < return_map.left());
    for overview in [track_map, return_map] {
        assert!(overview.bottom() <= 1072., "overview clipped: {overview:?}");
        assert!(overview.top() >= first.bottom());
    }
    let mut click = |pos| {
        h.event(Event::PointerMoved(pos));
        for pressed in [true, false] {
            h.event(Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            });
            h.run_steps(2);
        }
    };
    click(track_map.right_center() - vec2(2., 0.));
    h.run_steps(4);
    assert!(h.get_by_label("Channel Part 16").rect().right() <= pinned.left());
    assert_eq!(h.get_by_label("Channel Return 1").rect(), pinned);
    assert_eq!(h.get_by_label("Master volume").rect(), master);
    assert!(h.state().0.routing_edit.is_none());
}

struct Console {
    view: MixerView,
    data: MixerData,
    full: bool,
    actions: Vec<MixerAction>,
}

fn console() -> Harness<'static, Console> {
    let tracks = (1..=10)
        .map(|n| MixerStripData {
            track_id: TrackId::from_u128(n),
            name: format!("Part {n}"),
            color: theme::track_color(n as usize),
            volume_db: 0.,
            pan: 0.,
            mute: false,
            solo: false,
            meter: StereoMeterData::default(),
            selected: false,
        })
        .collect();
    let state = Console {
        view: MixerView::default(),
        data: MixerData {
            tracks,
            master: MasterStripData {
                volume_db: 0.,
                meter: StereoMeterData::default(),
            },
        },
        full: false,
        actions: vec![],
    };
    let mut h = Harness::builder()
        .with_size(vec2(900., 480.))
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, c: &mut Console| {
                ui.horizontal(|ui| c.view.toolbar(ui, &mut c.full));
                c.actions.extend(c.view.show(ui, &c.data));
            },
            state,
        );
    h.run_steps(4);
    h
}

fn pointer(h: &mut Harness<'_, Console>, pos: Pos2, pressed: bool) {
    h.event(Event::PointerMoved(pos));
    h.event(Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::default(),
    });
    h.run_steps(2);
}

#[test]
fn resize_follows_identity_and_preset_restores_bank_without_moving_master() {
    let mut h = console();
    let master = h.get_by_label("Master volume").rect();
    let initial = h.get_by_label("Channel Part 1").rect();
    let grip = initial.right_center() + vec2(4., 0.);
    pointer(&mut h, grip, true);
    let end = grip + vec2(44., 0.);
    h.event(Event::PointerMoved(end));
    h.run_steps(3);
    pointer(&mut h, end, false);
    h.state_mut().data.tracks.swap(0, 1);
    h.run_steps(3);
    assert_eq!(
        h.get_by_label("Channel Part 1").rect().width(),
        initial.width() + 44.
    );
    assert_eq!(
        h.get_by_label("Channel Part 2").rect().width(),
        initial.width()
    );
    h.get_by_label("Expanded").click();
    h.run_steps(3);
    assert_eq!(h.get_by_label("Channel Part 1").rect().width(), 148.);
    assert_eq!(h.get_by_label("Channel Part 2").rect().width(), 148.);
    assert_eq!(h.get_by_label("Master volume").rect(), master);
    assert!(h.state().actions.is_empty());
}

#[test]
fn shell_full_mixer_replaces_and_restores_the_arrangement() {
    let mut h = Harness::builder()
        .with_size(vec2(1280., 720.))
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, (shell, model): &mut (Option<crate::RizzUi>, crate::model::MockModel)| {
                let shell = shell.get_or_insert_with(|| crate::RizzUi::new(ui.ctx()));
                shell.project_compressor_readings(model.compressor_readings());
                shell.ui(ui, model);
            },
            (None, crate::model::MockModel::demo(4)),
        );
    h.run_steps(4);
    let docked = h.get_by_label("Master volume").rect();
    h.get_by_label("Full mixer").click();
    h.run_steps(4);
    assert!(h.get_by_label("Master volume").rect().height() > docked.height() + 140.);
    assert!(h.query_by_label("track Kick").is_none());
    h.get_by_label("Expanded").click();
    h.run_steps(3);
    assert!(
        h.output()
            .shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="GR 3.2"))
    );
    h.get_by_label("Dock mixer").click();
    h.run_steps(4);
    h.get_by_label("track Kick");
    assert_eq!(h.get_by_label("Master volume").rect(), docked);
}

#[test]
fn clip_latch_survives_silence_and_can_be_cleared_individually() {
    let mut h = console();
    h.state_mut().data.master.meter.peak_r = 1.;
    h.state_mut().data.tracks[0].meter.peak_l = 2.;
    h.run_steps(2);
    h.state_mut().data.master.meter.peak_r = 0.;
    h.state_mut().data.tracks[0].meter.peak_l = 0.;
    h.run_steps(4);
    let clipped = |h: &Harness<'_, Console>| {
        h.output().shapes.iter().filter(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().starts_with("CLIP  "))).count()
    };
    assert_eq!(clipped(&h), 2);
    h.get_by_label("Clear Master peak").click();
    h.run_steps(3);
    assert_eq!(clipped(&h), 1);
    h.get_by_label("Clear peaks").click();
    h.run_steps(3);
    assert_eq!(clipped(&h), 0);
    assert!(h.state().actions.is_empty());
}
