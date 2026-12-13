//! T-20 acceptance interaction tests (R-UI-01, R-UI-02, R-DOC-03) driven
//! through `egui_kittest` against the real [`DocumentController`]:
//!
//! - drag a clip by one bar with snap → the document shows the clip moved by
//!   exactly 3840 ticks and exactly one undo entry exists;
//! - trim edge math (R-DOC-01 semantics: left trims move the source offset);
//! - split at the playhead and at the mouse;
//! - fade and gain drags are single undo gestures;
//! - marquee multi-select, copy/paste, duplicate, delete;
//! - undo/redo through the UI keyboard shortcuts.

use std::sync::Arc;

use egui::{Modifiers, Pos2};
use egui_kittest::Harness;
use rizz_core::document::{Blake3Hex, MediaRef};
use rizz_core::edit::{EditCommand, apply};
use rizz_core::{Clip, ClipId, Document, MediaId, ProjectId, ProjectMeta, Rgb, Ticks, TrackId};
use rizz_ui::app_shell::Intents;
use rizz_ui::keymap::CommandId;
use rizz_ui::model::peaks::{SynthKind, synth_level0};
use rizz_ui::model::{DocumentController, ModelAction, TransportCmd, UiModel};
use rizz_ui::views::arrange::{ArrangeView, HEADER_WIDTH, RULER_HEIGHT};

const RATE: u32 = 48_000;
const BAR: i64 = 3840;

fn hash() -> Blake3Hex {
    Blake3Hex::new("b".repeat(64)).unwrap()
}

/// The fixture document:
/// - track 0 "Drums": clip A at bar 1, 4 bars long;
/// - track 1 "Bass": clip B at bar 10, 2 bars long;
/// - one media entry, 60 s at 48 kHz, with synthetic peaks registered.
struct Fixture {
    model: DocumentController,
    #[allow(dead_code)]
    track0: TrackId,
    track1: TrackId,
    clip_a: ClipId,
    clip_b: ClipId,
}

fn fixture() -> Fixture {
    let doc = Document::new(ProjectMeta::new(ProjectId::new(), "test", "t", "0"));
    let mut d = Arc::new(doc);
    let media_id = MediaId::new();
    let media = MediaRef::new(
        media_id,
        "C:/audio/take.wav",
        hash(),
        2,
        RATE,
        RATE as u64 * 60,
    )
    .unwrap();
    d = apply(&d, &EditCommand::AddMedia { media }).unwrap();
    let track0 = TrackId::new();
    let track1 = TrackId::new();
    for (i, (id, name)) in [(track0, "Drums"), (track1, "Bass")].iter().enumerate() {
        d = apply(
            &d,
            &EditCommand::AddTrack {
                id: *id,
                name: (*name).to_owned(),
                color: Rgb::new(200, 100, 50),
                index: Some(i),
            },
        )
        .unwrap();
    }
    let clip_a = ClipId::new();
    let clip_b = ClipId::new();
    let a = Clip::new(clip_a, media_id, Ticks(BAR), Ticks(4 * BAR)).unwrap();
    let b = Clip::new(clip_b, media_id, Ticks(10 * BAR), Ticks(2 * BAR)).unwrap();
    d = apply(
        &d,
        &EditCommand::AddClip {
            track: track0,
            clip: a,
        },
    )
    .unwrap();
    d = apply(
        &d,
        &EditCommand::AddClip {
            track: track1,
            clip: b,
        },
    )
    .unwrap();
    let mut model = DocumentController::new(d);
    let bins = synth_level0(SynthKind::Drums, 1, 60.0, RATE, 120.0);
    model.add_peaks(media_id, "take", RATE, RATE as u64 * 60, &bins);
    Fixture {
        model,
        track0,
        track1,
        clip_a,
        clip_b,
    }
}

struct ArrangeApp {
    view: ArrangeView,
    model: DocumentController,
    audition: Option<(ClipId, i64)>,
}

fn arrange_harness(fx: Fixture, w: f32, h: f32) -> Harness<'static, ArrangeApp> {
    Harness::builder()
        .with_size(egui::vec2(w, h))
        .with_theme(egui::Theme::Dark)
        .with_max_steps(64)
        .with_context_setup(rizz_ui::theme::install)
        .build_ui_state(
            |ui, s: &mut ArrangeApp| {
                // Anchor at the origin: the egui root ui is inset by the
                // window margin, and the tests compute exact pixel positions.
                let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, ui.max_rect().size());
                let mut intents = Intents::default();
                s.view.show(ui, rect, &s.model, &mut intents);
                if let Some(request) = s.view.audition.take() {
                    s.audition = Some(request);
                }
                for a in intents.actions {
                    s.model.apply(a).ok();
                }
            },
            ArrangeApp {
                view: ArrangeView::default(),
                model: fx.model,
                audition: None,
            },
        )
}

/// x position of a tick in the view-only harness, with `scroll = 0` and the
/// view's rect being the whole window.
fn x_of_tick(ticks: i64, ppt: f64) -> f32 {
    HEADER_WIDTH + ticks as f32 * ppt as f32
}

/// y centre of track `i` with the default track height (64).
fn lane_center_y(i: usize) -> f32 {
    RULER_HEIGHT + i as f32 * 64.0 + 32.0
}

/// Runs a primary-button drag: press at `from`, move through `moves`,
/// release at the last position.
fn drag(h: &mut Harness<ArrangeApp>, from: Pos2, moves: &[Pos2]) {
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for &p in moves {
        h.hover_at(p);
        h.step();
    }
    if let Some(&last) = moves.last() {
        h.drop_at(last);
    } else {
        h.drop_at(from);
    }
    h.step();
}

fn click(h: &mut Harness<ArrangeApp>, at: Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.step();
}

fn clip_start(model: &DocumentController, clip: ClipId) -> i64 {
    let (ti, ci) = model.doc().find_clip(clip).unwrap();
    model.doc().tracks[ti].clips[ci].start
}

fn clip_view(model: &DocumentController, clip: ClipId) -> rizz_ui::model::ClipView {
    let (ti, ci) = model.doc().find_clip(clip).unwrap();
    model.doc().tracks[ti].clips[ci].clone()
}

#[test]
fn comp_reverse_drag_commits_once_and_folded_lanes_keep_the_mix() {
    let mut fx = fixture();
    let media = clip_view(&fx.model, fx.clip_a).media_id;
    let second = ClipId::new();
    fx.model
        .edit(EditCommand::AddClip {
            track: fx.track0,
            clip: Clip::new(second, media, Ticks(BAR), Ticks(4 * BAR)).unwrap(),
        })
        .unwrap();
    let first = fx.clip_a;
    let before = fx.model.document().clone();
    let mut h = arrange_harness(fx, 1200., 480.);
    h.state_mut().view.set_view(0.04, 0.);
    h.run_steps(3);
    let at = |lane, tick| Pos2::new(x_of_tick(tick, 0.04), lane_center_y(lane));
    click(&mut h, at(1, 2 * BAR));
    assert_eq!(h.state().audition, Some((first, 2 * BAR)));
    assert!(Arc::ptr_eq(h.state().model.document(), &before));
    drag(&mut h, at(1, 4 * BAR), &[at(1, 3 * BAR), at(1, 2 * BAR)]);
    let after = h.state().model.document().clone();
    let clips = after.tracks()[0].clips();
    assert_eq!(clips.len(), 3);
    assert_eq!(
        (clips[2].start(), clips[2].length()),
        (Ticks(2 * BAR), Ticks(2 * BAR))
    );
    assert_eq!(clips[2].source_offset().get(), 96_000);
    click(&mut h, at(0, 3 * BAR));
    h.run_steps(2);
    assert!(Arc::ptr_eq(h.state().model.document(), &after));
    click(&mut h, at(0, 3 * BAR));
    h.run_steps(2);
    click(&mut h, Pos2::new(170., lane_center_y(2) - 9.));
    assert_eq!(h.state().model.document().tracks()[0].clips().len(), 2);
    h.state_mut().model.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(h.state().model.document(), &after));
    h.state_mut().model.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(h.state().model.document(), &before));
}

// ---- The T-20 acceptance test -------------------------------------------------

#[test]
fn drag_clip_by_one_bar_with_snap_moves_3840_ticks_one_undo_entry() {
    let fx = fixture();
    let clip = fx.clip_a;
    let mut h = arrange_harness(fx, 1280.0, 600.0);
    h.run_steps(2);
    // 0.05 px/tick → 192 px per bar; pin the view (no animation).
    h.state_mut().view.set_view(0.05, 0.0);
    h.run_steps(1);

    // Clip A starts at bar 1 (x = 208 + 192 = 400) and is 4 bars wide.
    // Grab the body at tick 3840 + 960 (x = 448), lane centre.
    let grab = Pos2::new(x_of_tick(BAR + 960, 0.05), lane_center_y(0));
    let end = Pos2::new(grab.x + 192.0, grab.y); // exactly one bar rightwards
    drag(&mut h, grab, &[end]);

    let s = &h.state().model;
    assert_eq!(
        clip_start(s, clip),
        2 * BAR,
        "clip must move by exactly one bar (3840 ticks)"
    );
    assert_eq!(
        s.undo_len(),
        1,
        "the whole drag must be one undo entry, got {}",
        s.undo_len()
    );
    assert_eq!(s.undo_label().as_deref(), Some("Move Clip"));

    // Undo through the model restores the original position exactly.
    let mut s2 = h.into_state().model;
    s2.apply(ModelAction::Undo).unwrap();
    assert_eq!(clip_start(&s2, clip), BAR);
    assert!(s2.can_redo());
    s2.apply(ModelAction::Redo).unwrap();
    assert_eq!(clip_start(&s2, clip), 2 * BAR);
}

#[test]
fn auto_crossfade_on_lane_move_is_opt_in_and_one_undo() {
    for auto in [false, true] {
        let fx = fixture();
        let (a, b) = (fx.clip_a, fx.clip_b);
        let mut h = arrange_harness(fx, 1280., 600.);
        h.run_steps(2);
        h.state_mut().view.set_view(0.02, 0.);
        h.state_mut().view.auto_crossfade = auto;
        h.run_steps(1);
        let start = Pos2::new(x_of_tick(11 * BAR, 0.02), lane_center_y(1));
        let end = Pos2::new(x_of_tick(5 * BAR, 0.02), lane_center_y(0));
        drag(&mut h, start, &[end]);
        let mut m = h.into_state().model;
        assert_eq!(clip_start(&m, b), 4 * BAR);
        assert_eq!(clip_view(&m, b).crossfade_from, auto.then_some(a));
        assert_eq!(m.undo_len(), 1);
        m.apply(ModelAction::Undo).unwrap();
        assert_eq!(clip_start(&m, b), 10 * BAR);
        assert_eq!(clip_view(&m, b).crossfade_from, None);
        m.apply(ModelAction::Redo).unwrap();
        assert_eq!(clip_view(&m, b).crossfade_from, auto.then_some(a));
    }
}

#[test]
fn auto_crossfade_on_trim_keeps_other_metadata_and_user_fades() {
    let mut fx = fixture();
    let a = fx.clip_a;
    let m = clip_view(&fx.model, a).media_id;
    let b = ClipId::new();
    let clip = Clip::new(b, m, Ticks(5 * BAR), Ticks(2 * BAR))
        .unwrap()
        .with_fades(Ticks(0), Ticks(120), rizz_core::FadeShape::Linear)
        .unwrap()
        .with_passthrough(rizz_core::Passthrough::from_json(r#"{"vendor":42}"#));
    fx.model
        .edit(EditCommand::AddClip {
            track: fx.track0,
            clip,
        })
        .unwrap();
    let mut h = arrange_harness(fx, 1280., 600.);
    h.run_steps(2);
    h.state_mut().view.set_view(0.03, 0.);
    h.state_mut().view.auto_crossfade = true;
    h.run_steps(1);
    let edge = Pos2::new(x_of_tick(5 * BAR, 0.03) - 4., lane_center_y(0));
    drag(&mut h, edge, &[edge + egui::vec2(115.2, 0.)]);
    let mut m = h.into_state().model;
    assert_eq!(clip_view(&m, a).end(), 6 * BAR);
    assert_eq!(clip_view(&m, b).crossfade_from, Some(a));
    assert_eq!(clip_view(&m, b).fade_out, 120);
    let data: serde_json::Value = serde_json::from_str(
        m.document().tracks()[0].clips()[1]
            .passthrough()
            .as_json()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(data["vendor"], 42);
    assert_eq!(data["org.rizzdaw.crossfade.v1"], a.to_string());
    m.apply(ModelAction::Undo).unwrap();
    assert_eq!(clip_view(&m, a).end(), 5 * BAR);
    assert_eq!(clip_view(&m, b).crossfade_from, None);
}

#[test]
fn unsnapped_trim_preserves_grab_distance_and_stops_at_media_end() {
    let fx = fixture();
    let a = fx.clip_a;
    let mut h = arrange_harness(fx, 1280., 600.);
    h.run_steps(2);
    h.state_mut().view.set_view(0.05, 0.);
    h.state_mut().view.snap = false;
    h.run_steps(1);
    let left = Pos2::new(x_of_tick(BAR, 0.05) + 4., lane_center_y(0));
    drag(&mut h, left, &[left + egui::vec2(14., 0.)]);
    assert_eq!(clip_view(&h.state().model, a).source_offset, 7000);
    h.state_mut().view.set_view(0.007, 0.);
    h.run_steps(2);
    let right = Pos2::new(x_of_tick(5 * BAR, 0.007) - 3., lane_center_y(0));
    drag(&mut h, right, &[right + egui::vec2(900., 0.)]);
    let clip = clip_view(&h.state().model, a);
    assert_eq!(clip.end(), 31 * BAR);
    assert_eq!(clip.source_offset + 25 * clip.length, 2_880_000);
}

#[test]
fn shift_end_drag_repeats_whole_clips_in_one_gesture() {
    let fx = fixture();
    let mut h = arrange_harness(fx, 1280., 600.);
    h.run_steps(2);
    h.state_mut().view.set_view(0.02, 0.);
    h.run_steps(1);
    h.event(egui::Event::ModifiersChanged(Modifiers::SHIFT));
    let edge = Pos2::new(x_of_tick(5 * BAR, 0.02) - 2., lane_center_y(0));
    drag(&mut h, edge, &[edge + egui::vec2(614.4, 0.)]);
    let mut m = h.into_state().model;
    let clips = &m.doc().tracks[0].clips;
    assert_eq!(
        clips.iter().map(|c| c.start).collect::<Vec<_>>(),
        [BAR, 5 * BAR, 9 * BAR]
    );
    assert!(
        clips
            .iter()
            .all(|c| c.length == 4 * BAR && c.media_id == clips[0].media_id)
    );
    assert_eq!(m.undo_len(), 1);
    m.apply(ModelAction::Undo).unwrap();
    assert_eq!(m.doc().tracks[0].clips.len(), 1);
}

#[test]
fn trim_end_edge_shortens_clip_by_one_bar() {
    let fx = fixture();
    let clip = fx.clip_a;
    let mut h = arrange_harness(fx, 1280.0, 600.0);
    h.run_steps(2);
    h.state_mut().view.set_view(0.05, 0.0);
    h.run_steps(1);

    // Right edge of clip A: x = 208 + 5*192 = 1168. The trim strip is the
    // outermost 6 px; grab 2 px inside the edge.
    let edge = Pos2::new(x_of_tick(5 * BAR, 0.05) - 2.0, lane_center_y(0));
    let target = Pos2::new(edge.x - 192.0, edge.y);
    drag(&mut h, edge, &[target]);

    let v = clip_view(&h.state().model, clip);
    assert_eq!(
        v.length,
        3 * BAR,
        "end trim must shorten by exactly one bar"
    );
    assert_eq!(v.start, BAR, "end trim never moves the start");
    assert_eq!(h.state().model.undo_len(), 1);
    assert_eq!(h.state().model.undo_label().as_deref(), Some("Trim Clip"));
}

#[test]
fn trim_start_edge_moves_start_and_source_offset() {
    let fx = fixture();
    let clip = fx.clip_a;
    let mut h = arrange_harness(fx, 1280.0, 600.0);
    h.run_steps(2);
    h.state_mut().view.set_view(0.05, 0.0);
    h.run_steps(1);

    // Left edge of clip A: x = 400. Drag right by one bar.
    let edge = Pos2::new(x_of_tick(BAR, 0.05) + 2.0, lane_center_y(0));
    let target = Pos2::new(edge.x + 192.0, edge.y);
    drag(&mut h, edge, &[target]);

    let v = clip_view(&h.state().model, clip);
    assert_eq!(v.start, 2 * BAR);
    assert_eq!(v.length, 3 * BAR);
    // One bar at 120 BPM = 2 s = 96000 frames at the media's 48 kHz rate
    // (R-DOC-01: audio stays anchored to the timeline).
    assert_eq!(v.source_offset, 96_000);
    assert_eq!(h.state().model.undo_len(), 1);
}

#[test]
fn fade_drag_sets_fade_in_as_one_gesture() {
    let fx = fixture();
    let clip = fx.clip_a;
    let mut h = arrange_harness(fx, 1280.0, 600.0);
    h.run_steps(2);
    h.state_mut().view.set_view(0.05, 0.0);
    h.run_steps(1);

    // Fade-in corner: 12×12 px at the clip's top left.
    // Clip body top = lane top + 2 = 32; grab at x = 400 + 6, y = 37.
    let corner = Pos2::new(x_of_tick(BAR, 0.05) + 6.0, RULER_HEIGHT + 7.0);
    // Drag right by 96 px = 1920 ticks (two beats, grid-aligned).
    let target = Pos2::new(corner.x + 96.0, corner.y);
    drag(&mut h, corner, &[target]);

    let v = clip_view(&h.state().model, clip);
    assert_eq!(
        v.fade_in, 1920,
        "fade-in follows the drag, snapped to beats"
    );
    assert_eq!(h.state().model.undo_len(), 1);
    assert_eq!(h.state().model.undo_label().as_deref(), Some("Clip Fade"));
}

#[test]
fn gain_grip_drag_raises_clip_gain() {
    let fx = fixture();
    let clip = fx.clip_a;
    let mut h = arrange_harness(fx, 1280.0, 600.0);
    h.run_steps(2);
    h.state_mut().view.set_view(0.05, 0.0);
    h.run_steps(1);

    // Grip at the clip's top centre: centre x = 400 + 768/2 = 784, y = top+6.
    let grip = Pos2::new(784.0, RULER_HEIGHT + 8.0);
    // 4 px per dB upwards: 40 px up = +10 dB.
    let target = Pos2::new(grip.x, grip.y - 40.0);
    drag(&mut h, grip, &[target]);

    let v = clip_view(&h.state().model, clip);
    assert!(
        (v.gain_db - 10.0).abs() < 0.6,
        "gain should be ≈ +10 dB, got {}",
        v.gain_db
    );
    assert_eq!(h.state().model.undo_len(), 1);
    assert_eq!(h.state().model.undo_label().as_deref(), Some("Clip Gain"));
}

#[test]
fn move_single_clip_to_other_track() {
    let fx = fixture();
    let clip = fx.clip_a;
    let track1 = fx.track1;
    let mut h = arrange_harness(fx, 1280.0, 600.0);
    h.run_steps(2);
    h.state_mut().view.set_view(0.05, 0.0);
    h.run_steps(1);

    let grab = Pos2::new(x_of_tick(BAR + 960, 0.05), lane_center_y(0));
    let end = Pos2::new(grab.x, lane_center_y(1));
    drag(&mut h, grab, &[end]);

    let s = &h.state().model;
    let (ti, _) = s.doc().find_clip(clip).unwrap();
    assert_eq!(s.doc().tracks[ti].id, track1, "clip moved to track 1");
    assert_eq!(clip_start(s, clip), BAR, "horizontal position unchanged");
    assert_eq!(s.undo_len(), 1);
}

#[test]
fn ctrl_click_splits_clip_at_mouse() {
    let fx = fixture();
    let clip = fx.clip_a;
    let mut h = arrange_harness(fx, 1280.0, 600.0);
    h.run_steps(2);
    h.state_mut().view.set_view(0.05, 0.0);
    h.run_steps(1);

    // Ctrl+click at tick 3840 + 1920 (two beats into the clip).
    let at = Pos2::new(x_of_tick(BAR + 1920, 0.05), lane_center_y(0));
    h.hover_at(at);
    h.step();
    h.event(egui::Event::ModifiersChanged(Modifiers::CTRL));
    h.step();
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::CTRL,
    });
    h.step();
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::CTRL,
    });
    h.step();
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(2);

    let s = &h.state().model;
    let t = &s.doc().tracks[0];
    assert_eq!(t.clips.len(), 2, "ctrl+click splits the clip");
    // Left part keeps the id, the right part starts at the click position.
    let left = clip_view(s, clip);
    assert_eq!(left.start, BAR);
    assert_eq!(left.length, 1920);
    let right = t.clips.iter().find(|c| c.id != clip).unwrap();
    assert_eq!(right.start, BAR + 1920);
    assert_eq!(right.length, 4 * BAR - 1920);
    // Split semantics (rizz-core): the right part's source offset advances by
    // the timeline distance at the media's native rate (1920 ticks = 1 s).
    assert_eq!(right.source_offset, 48_000);
    assert_eq!(s.undo_len(), 1);
    assert_eq!(s.undo_label().as_deref(), Some("Split Clip"));
}

#[test]
fn marquee_selects_intersecting_clips() {
    let fx = fixture();
    let (ca, cb) = (fx.clip_a, fx.clip_b);
    let mut h = arrange_harness(fx, 1280.0, 600.0);
    h.run_steps(2);
    // Zoom out so both clips are visible.
    h.state_mut().view.set_view(0.02, 0.0);
    h.run_steps(1);

    // Drag a rectangle from empty space before clip A across both lanes.
    let from = Pos2::new(x_of_tick(0, 0.02) + 4.0, RULER_HEIGHT + 4.0);
    let to = Pos2::new(x_of_tick(11 * BAR, 0.02), lane_center_y(1) + 20.0);
    drag(&mut h, from, &[to]);

    let sel = h.state().model.selection();
    assert!(sel.contains(ca), "clip A in marquee");
    assert!(sel.contains(cb), "clip B in marquee");
    assert_eq!(sel.clips.len(), 2);
}

#[test]
fn copy_paste_places_clip_at_playhead_on_selected_track() {
    let fx = fixture();
    let clip = fx.clip_a;
    let mut h = arrange_harness(fx, 1280.0, 600.0);
    h.run_steps(2);
    h.state_mut().view.set_view(0.05, 0.0);
    h.run_steps(1);

    // Click clip A to select it.
    click(
        &mut h,
        Pos2::new(x_of_tick(BAR + 960, 0.05), lane_center_y(0)),
    );
    assert!(h.state().model.selection().contains(clip));

    // Seek the playhead to bar 6, then copy and paste through the command
    // path (what the shell dispatches for Ctrl+C/Ctrl+V).
    h.state_mut()
        .model
        .apply(ModelAction::Transport(TransportCmd::Seek(Ticks(6 * BAR))))
        .unwrap();
    h.state_mut()
        .model
        .apply(ModelAction::Command(CommandId::Copy))
        .unwrap();
    h.state_mut()
        .model
        .apply(ModelAction::Command(CommandId::Paste))
        .unwrap();

    let s = &h.state().model;
    let sel = s.selection();
    assert_eq!(sel.clips.len(), 1, "the pasted clip becomes the selection");
    assert_ne!(sel.clips[0], clip, "the paste is a new clip id");
    let pasted = clip_view(s, sel.clips[0]);
    assert_eq!(pasted.start, 6 * BAR, "pasted at the playhead");
    assert_eq!(pasted.length, 4 * BAR);
    assert_eq!(s.doc().tracks[0].clips.len(), 2);
}

#[test]
fn delete_command_removes_selection() {
    let fx = fixture();
    let clip = fx.clip_a;
    let mut h = arrange_harness(fx, 1280.0, 600.0);
    h.run_steps(2);
    h.state_mut().view.set_view(0.05, 0.0);
    h.run_steps(1);
    click(
        &mut h,
        Pos2::new(x_of_tick(BAR + 960, 0.05), lane_center_y(0)),
    );
    assert!(h.state().model.selection().contains(clip));

    h.state_mut()
        .model
        .apply(ModelAction::Command(CommandId::Delete))
        .unwrap();
    assert!(h.state().model.doc().tracks[0].clips.is_empty());
    assert_eq!(h.state().model.undo_len(), 1);
    // Undo brings it back.
    h.state_mut().model.apply(ModelAction::Undo).unwrap();
    assert_eq!(h.state().model.doc().tracks[0].clips.len(), 1);
}

#[test]
fn split_at_playhead_via_command() {
    let fx = fixture();
    let clip = fx.clip_a;
    let mut h = arrange_harness(fx, 1280.0, 600.0);
    h.run_steps(2);
    h.state_mut().view.set_view(0.05, 0.0);
    h.run_steps(1);
    click(
        &mut h,
        Pos2::new(x_of_tick(BAR + 960, 0.05), lane_center_y(0)),
    );

    // Seek to bar 3 absolute (two bars into the clip).
    h.state_mut()
        .model
        .apply(ModelAction::Transport(TransportCmd::Seek(Ticks(3 * BAR))))
        .unwrap();
    h.state_mut()
        .model
        .apply(ModelAction::Command(CommandId::Split))
        .unwrap();

    let s = &h.state().model;
    assert_eq!(s.doc().tracks[0].clips.len(), 2);
    let left = clip_view(s, clip);
    assert_eq!(left.length, 2 * BAR, "split at the playhead (bar 3)");
    assert_eq!(s.undo_len(), 1);
}

#[test]
fn duplicate_command_copies_after_selection() {
    let fx = fixture();
    let clip = fx.clip_a;
    let mut h = arrange_harness(fx, 1280.0, 600.0);
    h.run_steps(2);
    h.state_mut().view.set_view(0.05, 0.0);
    h.run_steps(1);
    click(
        &mut h,
        Pos2::new(x_of_tick(BAR + 960, 0.05), lane_center_y(0)),
    );

    h.state_mut()
        .model
        .apply(ModelAction::Command(CommandId::Duplicate))
        .unwrap();
    let s = &h.state().model;
    assert_eq!(s.doc().tracks[0].clips.len(), 2);
    let copy = s.doc().tracks[0]
        .clips
        .iter()
        .find(|c| c.id != clip)
        .unwrap();
    // Span = 4 bars: the copy starts right after the original (R-DOC-03).
    assert_eq!(copy.start, BAR + 4 * BAR);
    assert_eq!(copy.length, 4 * BAR);
    assert_eq!(s.undo_len(), 1);
    assert_eq!(s.undo_label().as_deref(), Some("Duplicate"));
}

#[test]
fn ruler_click_seeks_and_drag_sets_loop() {
    let fx = fixture();
    let mut h = arrange_harness(fx, 1280.0, 600.0);
    h.run_steps(2);
    h.state_mut().view.set_view(0.05, 0.0);
    h.run_steps(1);

    // Click the ruler at bar 4, inside the ruler strip.
    click(
        &mut h,
        Pos2::new(x_of_tick(4 * BAR, 0.05), RULER_HEIGHT - 10.0),
    );
    // The controller converts the seek into a position: 4 bars at 120 BPM
    // = 8 s = 384000 samples.
    assert_eq!(h.state().model.engine().position_samples, 384_000);

    // Drag on the ruler from bar 2 to bar 5 → loop range, one gesture.
    let from = Pos2::new(x_of_tick(2 * BAR, 0.05), RULER_HEIGHT - 10.0);
    let to = Pos2::new(x_of_tick(5 * BAR, 0.05), RULER_HEIGHT - 10.0);
    drag(&mut h, from, &[to]);
    let d = h.state().model.doc();
    assert_eq!(d.loop_range, Some((2 * BAR, 5 * BAR)));
    assert!(d.loop_enabled);
    assert_eq!(h.state().model.undo_len(), 1, "loop drag is one gesture");
}

#[test]
fn nudge_moves_selection_by_one_grid_step() {
    let fx = fixture();
    let clip = fx.clip_a;
    let mut h = arrange_harness(fx, 1280.0, 600.0);
    h.run_steps(2);
    h.state_mut().view.set_view(0.05, 0.0);
    h.run_steps(1);
    click(
        &mut h,
        Pos2::new(x_of_tick(BAR + 960, 0.05), lane_center_y(0)),
    );

    // Translate the keymap command through the view (what the shell does).
    let actions = h
        .state()
        .view
        .command_actions(CommandId::NudgeRight, &h.state().model)
        .expect("nudge is arrange-specific");
    for a in actions {
        h.state_mut().model.apply(a).unwrap();
    }
    assert_eq!(
        clip_start(&h.state().model, clip),
        BAR + 960,
        "one beat right"
    );
    assert_eq!(h.state().model.undo_len(), 1, "nudge coalesces");
}

#[test]
fn alt_disables_snap_during_move() {
    let fx = fixture();
    let clip = fx.clip_a;
    let mut h = arrange_harness(fx, 1280.0, 600.0);
    h.run_steps(2);
    h.state_mut().view.set_view(0.05, 0.0);
    h.run_steps(1);

    // Drag by 100 px = 2000 ticks with Alt held: no snapping to the grid.
    let grab = Pos2::new(x_of_tick(BAR + 960, 0.05), lane_center_y(0));
    let end = Pos2::new(grab.x + 100.0, grab.y);
    h.hover_at(grab);
    h.step();
    h.event(egui::Event::ModifiersChanged(Modifiers::ALT));
    h.step();
    h.drag_at(grab);
    h.step();
    h.hover_at(end);
    h.step();
    h.drop_at(end);
    h.step();
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(2);

    let start = clip_start(&h.state().model, clip);
    assert_eq!(
        start,
        BAR + 2000,
        "unsnapped move lands exactly, got {start}"
    );
}
