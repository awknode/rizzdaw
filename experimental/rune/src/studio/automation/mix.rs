//! Mix Map offsets and low-pass automation. The graph uses physical values,
//! including Hz, so selecting, nudging or deleting preserves the exact point.
#[cfg(test)]
use super::Page;
use super::{El, GraphControl, MixAutomationLane, Palette, Point, Shape, Studio};
use rizz_core::TrackId;
use rizz_engine::mix::{Point as MixPoint, v2::Patch};

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Control {
    pub(super) track: TrackId,
    pub(super) revision: u64,
    pub(super) lane: MixAutomationLane,
}

impl Control {
    pub(super) fn points(self, s: &Studio) -> anyhow::Result<Vec<Point>> {
        anyhow::ensure!(self.current(s), "Mixer lane changed · select again");
        let track = s
            .song
            .doc()
            .track(self.track)
            .ok_or_else(|| anyhow::anyhow!("Track removed"))?;
        let patch = Patch::read(track).map_err(anyhow::Error::msg)?;
        Ok(graph_points(match self.lane {
            MixAutomationLane::Volume => patch.volume,
            MixAutomationLane::Pan => patch.pan,
            MixAutomationLane::Filter => patch.cutoff,
        }))
    }

    pub(super) fn current(self, s: &Studio) -> bool {
        s.automation.range.is_none() && self.matches_lane(s)
    }

    pub(super) fn matches_lane(self, s: &Studio) -> bool {
        s.automation_visible()
            && !s.lost
            && !s.automation.active()
            && !s.automation.rack
            && s.automation.mixer == Some(self.lane)
            && s.song.ctl.document_revision() == self.revision
            && s.song
                .doc()
                .tracks()
                .get(s.track)
                .is_some_and(|t| t.id() == self.track)
    }

    pub(super) fn commit(self, s: &mut Studio, old: Option<Point>, new: Option<Point>) {
        if !self.current(s) {
            return;
        }
        let convert = |point: Point| MixPoint {
            tick: point.tick,
            value: point.value as f32,
        };
        s.run(|ctl| {
            anyhow::ensure!(
                ctl.document_revision() == self.revision,
                "Project changed · select again"
            );
            ctl.edit_mix_automation(self.track, self.lane, old.map(convert), new.map(convert))
        });
        if s.notice.is_empty() {
            s.automation.tick = new.map(|p| p.tick);
        }
    }

    pub(super) fn value(self, value: f64) -> String {
        match self.lane {
            MixAutomationLane::Volume => format!("{value:+.2} dB"),
            MixAutomationLane::Pan => format!("{value:+.2}"),
            MixAutomationLane::Filter => format!("{value:.1} Hz"),
        }
    }
}

fn graph_points(points: Vec<MixPoint>) -> Vec<Point> {
    points
        .into_iter()
        .map(|pt| Point {
            tick: pt.tick,
            value: pt.value.into(),
            shape: Shape::Linear,
        })
        .collect()
}

/// The mix filter interpolates in octaves. An insert Filter instead uses the
/// normal effect evaluator in Hz, even though both axes are logarithmic.
pub(super) fn value_at(lane: MixAutomationLane, points: &[Point], tick: i64) -> Option<f64> {
    if lane != MixAutomationLane::Filter {
        return rizz_engine::automation::evaluate(points, tick);
    }
    let i = points.partition_point(|p| p.tick <= tick);
    let a = points.get(i.saturating_sub(1))?;
    if i == 0 || i == points.len() {
        return Some(a.value);
    }
    let b = points[i];
    let f = (tick - a.tick) as f64 / (b.tick - a.tick) as f64;
    Some(a.value * (b.value / a.value).powf(f))
}

pub(super) fn view(
    s: &Studio,
    p: &Palette,
    w: f32,
    h: f32,
    mut panel: El,
    lane: MixAutomationLane,
) -> El {
    let u = p.scale;
    let message = |text: &str| p.label(text, 14., 600., p.dim).absolute(288. * u, 75. * u);
    let Some(track) = s.song.doc().tracks().get(s.track) else {
        return panel.child(message("Select a track to edit mixer automation."));
    };
    let patch = match Patch::read(track) {
        Ok(patch) => patch,
        Err(e) => return panel.child(message(&e)),
    };
    let control = Control {
        track: track.id(),
        revision: s.song.ctl.document_revision(),
        lane,
    };
    let mut selected = Vec::new();
    for (i, (kind, title, points)) in [
        (
            MixAutomationLane::Volume,
            "Volume offset · dB",
            patch.volume,
        ),
        (MixAutomationLane::Pan, "Pan offset", patch.pan),
        (
            MixAutomationLane::Filter,
            "Low-pass cutoff · Hz",
            patch.cutoff,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let label = format!("{title}  ·  {}", points.len());
        panel = panel.child(
            p.control(
                &format!("auto-param-{i}"),
                &label,
                230.,
                kind == lane,
                move |s| {
                    if control.current(s) {
                        s.automation.mixer = Some(kind);
                        s.automation.tick = None;
                        s.automation.drag = None;
                    }
                },
            )
            .absolute(24. * u, (98. + i as f32 * 34.) * u),
        );
        if kind == lane {
            panel = panel.child(
                p.label(format!("Mixer · {title}"), 15., 700., p.accent)
                    .absolute(284. * u, 13. * u),
            );
            selected = points;
        }
    }
    match s.song.ctl.track_locked(track.id()) {
        Ok(false) => (),
        Ok(true) => return panel.child(message("Unlock the track to edit mixer automation.")),
        Err(e) => return panel.child(message(&e.to_string())),
    }
    let (base, help) = match lane {
        MixAutomationLane::Filter => (20_000., "Log sweep · empty lane bypasses filter"),
        _ => (0., "Linear offsets · faders stay fixed"),
    };
    panel = panel.child(
        p.label(help, 13., 550., p.dim)
            .absolute(284. * u, h - 72. * u),
    );
    if s.automation.tick.is_none() && s.automation.drag.is_none() {
        panel = panel.child(
            p.label(
                "Click to add · Drag to move · Edit range for exact values.",
                13.,
                550.,
                p.dim,
            )
            .absolute(284. * u, h - 36. * u),
        );
    }
    let points = graph_points(selected);
    super::editor(
        s,
        p,
        [w, h],
        panel,
        GraphControl::Mix(control),
        points,
        base,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Controller, Score};
    use rune::{Env, Runtime};
    use std::{fs, path::PathBuf, sync::Arc};

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn mixer() -> anyhow::Result<(Folder, Runtime<Studio>)> {
        let dir = Folder(
            std::env::temp_dir().join(format!("mix-points-{}", rizz_core::ProjectId::new())),
        );
        fs::create_dir(&dir.0)?;
        let file = Controller::create(&dir.0.join("Song.rizz"))?;
        let mut studio = Studio::new(Score::load(&file, true)?);
        studio.switch(Page::Automation);
        let mut rt = Runtime::new(studio, crate::view, (1280., 720.), Env::new(true, 1.));
        rt.frame(0.);
        rt.state.notice.clear();
        rt.click("auto-mixer");
        rt.settle_all();
        assert!(rt.find("auto-volume").is_none());
        assert!(rt.find("auto-touch").is_none());
        Ok((dir, rt))
    }

    fn graph_rect(rt: &Runtime<Studio>) -> [f32; 4] {
        rt.elements()
            .iter()
            .find(|e| e.key.as_deref() == Some("automation-graph"))
            .unwrap()
            .rect
    }

    fn graph_pos(rect: [f32; 4], x: f32, normalized: f32) -> (f32, f32) {
        let pad = 10.;
        (
            rect[0] + pad + x * (rect[2] - 2. * pad),
            rect[1] + pad + (1. - normalized) * (rect[3] - 2. * pad),
        )
    }

    fn click_pos(rt: &mut Runtime<Studio>, pos: (f32, f32)) {
        rt.pointer_down(pos.0, pos.1);
        rt.pointer_up(pos.0, pos.1);
        rt.frame(0.016);
    }

    fn drag_pos(rt: &mut Runtime<Studio>, from: (f32, f32), to: (f32, f32)) {
        rt.pointer_down(from.0, from.1);
        rt.pointer_move((from.0 + to.0) * 0.5, (from.1 + to.1) * 0.5);
        rt.frame(0.016);
        rt.pointer_move(to.0, to.1);
        rt.frame(0.016);
        rt.pointer_up(to.0, to.1);
        rt.frame(0.016);
    }

    fn mix_points(rt: &Runtime<Studio>, lane: usize) -> Vec<MixPoint> {
        let patch = Patch::read(&rt.state.song.doc().tracks()[0]).unwrap();
        match lane {
            0 => patch.volume,
            1 => patch.pan,
            2 => patch.cutoff,
            _ => unreachable!(),
        }
    }

    #[test]
    fn filter_lane_interpolation_is_logarithmic_in_time() {
        let points = [
            Point {
                tick: 0,
                value: 100.,
                shape: Shape::Linear,
            },
            Point {
                tick: 100,
                value: 10_000.,
                shape: Shape::Linear,
            },
        ];
        let midpoint = value_at(MixAutomationLane::Filter, &points, 50).unwrap();
        assert!((midpoint - 1000.).abs() < 1e-9);
        assert_eq!(rizz_engine::automation::evaluate(&points, 50), Some(5050.));
    }

    #[test]
    fn snap_alt_and_shift_value_drag_keep_off_grid_time_and_undo_once() -> anyhow::Result<()> {
        let (_dir, mut rt) = mixer()?;
        rt.click("auto-param-2");
        rt.click("auto-snap");
        rt.settle_all();
        let rect = graph_rect(&rt);
        // 1/16 grid: 3900 rounds to 3840, Alt leaves 7740 untouched.
        click_pos(&mut rt, graph_pos(rect, 3900. / 15360., 0.4));
        rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods {
            alt: true,
            ..Default::default()
        }));
        let (x, y) = graph_pos(rect, 7740. / 15360., 0.5);
        click_pos(&mut rt, (x, y));
        let before = mix_points(&rt, 2);
        assert_eq!(
            before.iter().map(|p| p.tick).collect::<Vec<_>>(),
            [3840, 7740]
        );
        let depth = rt.state.song.ctl.undo_stack().undo_len();
        rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods {
            shift: true,
            ..Default::default()
        }));
        rt.pointer_down(x, y);
        rt.pointer_move(x + 3., y - 18.);
        rt.frame(0.016);
        // Once chosen, even a large horizontal excursion cannot switch axes.
        rt.pointer_move(x + 72., y - 30.);
        rt.frame(0.016);
        assert!(rt.elements().iter().any(|e| {
            !e.exiting
                && e.key.as_deref() == Some("auto-feedback")
                && e.text
                    .as_deref()
                    .is_some_and(|text| text.contains("Value only") && text.contains("7740"))
        }));
        assert_eq!(mix_points(&rt, 2), before);
        rt.pointer_up(x + 72., y - 30.);
        rt.frame(0.016);
        let after = mix_points(&rt, 2);
        assert_eq!(after[0], before[0]);
        assert_eq!(after[1].tick, 7740);
        assert!(after[1].value > before[1].value);
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth + 1);
        rt.physical_input(rune::PhysicalInput::Modifiers(Default::default()));
        rt.click("Undo");
        assert_eq!(mix_points(&rt, 2), before);
        Ok(())
    }

    #[test]
    fn graphical_mixer_range_move_to_loop_preserves_log_edges_and_history() -> anyhow::Result<()> {
        let (_dir, mut rt) = mixer()?;
        rt.click("auto-param-2");
        rt.settle_all();
        let id = rt.state.song.doc().tracks()[0].id();
        let point = |tick, value| MixPoint { tick, value };
        // Four octaves over 30720 ticks: the shared boundary and end
        // are one and three octaves up from the 400 Hz point.
        let source = vec![point(120, 100.), point(7680, 400.), point(38400, 6400.)];
        rt.update(|s, _| {
            let ctl = &mut s.song.ctl;
            ctl.set_loop(Some((15360, 30720)), false).unwrap();
            ctl.replace_mix_points(
                &ctl.project().clone(),
                ctl.document_revision(),
                id,
                MixAutomationLane::Filter,
                source.clone(),
            )
            .unwrap();
        });
        rt.settle_all();
        let before = rt.state.song.doc().clone();
        let depth = rt.state.song.ctl.undo_stack().undo_len();
        rt.click("auto-range");
        rt.settle_all();
        assert!(rt.elements().iter().any(|e| !e.exiting
            && e.key.as_deref() == Some("range-move-preview")
            && e.text.as_deref()
                == Some("Move +15360 ticks · 15480 → 23040 · 3 boundary points added")));
        assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
        // A fast edit followed by Undo restores the same Arc, but the
        // old move intent is still stale. Reopen before applying it.
        let revision = rt.state.song.ctl.document_revision();
        let move_disabled = |rt: &Runtime<Studio>| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some("range-move-loop"))
                .expect("Move to loop must stay mounted even when the intent is stale")
                .disabled
        };
        assert!(!move_disabled(&rt));
        rt.update(|s, _| {
            s.song.ctl.set_pan(id, 0.25).unwrap();
            assert!(s.song.ctl.undo().unwrap());
        });
        // update and settle_all both request a future commit. Unlike
        // click, neither advances the scene inspected by elements().
        rt.settle_all();
        rt.frame(0.016);
        assert_ne!(revision, rt.state.song.ctl.document_revision());
        assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
        assert!(move_disabled(&rt));
        assert!(rt.elements().iter().any(|e| !e.exiting
            && e.key.as_deref() == Some("range-loop-preview")
            && e.text.as_deref() == Some("Project changed · return to graph and select again")));
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth);
        rt.click("range-back");
        rt.settle_all();
        rt.click("auto-range");
        rt.settle_all();
        assert!(!move_disabled(&rt));
        rt.click("range-move-loop");
        rt.settle_all();
        let expected = vec![
            point(0, 100.),
            point(15360, 800.),
            point(15480, 100.),
            point(23040, 400.),
            point(30720, 3200.),
            point(38400, 6400.),
        ];
        assert_eq!(mix_points(&rt, 2), expected);
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth + 1);
        let reopened = Controller::open(rt.state.song.ctl.save_copy()?, true)?;
        assert_eq!(
            Patch::read(reopened.project().track(id).unwrap())
                .map_err(anyhow::Error::msg)?
                .cutoff,
            expected
        );
        assert_eq!(reopened.project().loop_range(), before.loop_range());
        assert!(!reopened.project().loop_enabled());
        rt.click("Undo");
        rt.settle_all();
        assert_eq!(mix_points(&rt, 2), source);
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth);
        Ok(())
    }

    #[test]
    fn graphical_mixer_range_to_loop_keeps_pickup_end_and_undo() -> anyhow::Result<()> {
        let (_dir, mut rt) = mixer()?;
        let id = rt.state.song.doc().tracks()[0].id();
        let point = |tick, value| MixPoint { tick, value };
        let source = vec![point(120, -8.), point(15_359, -2.), point(30_720, -5.)];
        rt.update(|s, _| {
            let ctl = &mut s.song.ctl;
            ctl.set_loop(Some((15_360, 30_720)), false).unwrap();
            ctl.replace_mix_points(
                &ctl.project().clone(),
                ctl.document_revision(),
                id,
                MixAutomationLane::Volume,
                source.clone(),
            )
            .unwrap();
        });
        rt.settle_all();
        let before = rt.state.song.doc().clone();
        let depth = rt.state.song.ctl.undo_stack().undo_len();
        rt.click("auto-range");
        rt.settle_all();
        let preview = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("range-loop-preview"))
            .unwrap();
        assert_eq!(
            preview.text.as_deref(),
            Some("Loop at 15360 · 2 points · first tick 15480 · last tick 30719")
        );
        assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
        rt.click("range-to-loop");
        rt.settle_all();
        let expected = vec![
            point(120, -8.),
            point(15_359, -2.),
            point(15_480, -8.),
            point(30_719, -2.),
            point(30_720, -5.),
        ];
        assert_eq!(mix_points(&rt, 0), expected);
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth + 1);
        let reopened = Controller::open(rt.state.song.ctl.save_copy()?, true)?;
        assert_eq!(reopened.project().loop_range(), before.loop_range());
        assert!(!reopened.project().loop_enabled());
        assert_eq!(
            Patch::read(reopened.project().track(id).unwrap())
                .map_err(anyhow::Error::msg)?
                .volume,
            expected
        );
        rt.click("auto-range");
        rt.settle_all();
        assert!(
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.key.as_deref() == Some("range-to-loop") && e.disabled)
        );
        rt.click("range-back");
        rt.settle_all();
        rt.click("Undo");
        rt.settle_all();
        assert_eq!(mix_points(&rt, 0), source);
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth);
        Ok(())
    }

    #[test]
    fn graphical_mixer_range_preserves_pickup_endpoint_faders_and_history() -> anyhow::Result<()> {
        let (_dir, mut rt) = mixer()?;
        let original = rt.state.song.doc().clone();
        let id = original.tracks()[0].id();
        let point = |tick, value| MixPoint { tick, value };
        // Four-bar viewport, with a point exactly at the exclusive end.
        let source = vec![point(120, -8.), point(480, -2.), point(15_360, -3.)];
        let ctl = &mut rt.state.song.ctl;
        ctl.replace_mix_points(
            &original,
            ctl.document_revision(),
            id,
            MixAutomationLane::Volume,
            source.clone(),
        )?;
        rt.settle_all();
        let before = rt.state.song.doc().clone();
        let depth = rt.state.song.ctl.undo_stack().undo_len();
        let click = |rt: &mut Runtime<Studio>, key: &str| {
            assert!(rt.find(key).is_some(), "missing {key}");
            rt.click(key);
            rt.settle_all();
        };
        click(&mut rt, "auto-range");
        assert!(rt.find("range-step").is_none());
        click(&mut rt, "range-copy");
        click(&mut rt, "range-paste"); // destination defaults to playhead zero
        assert!(rt.find("range-editor").is_some());
        assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
        click(&mut rt, "range-duplicate");
        let mut expected = source.clone();
        expected.extend([point(15_480, -8.), point(15_840, -2.)]);
        assert_eq!(mix_points(&rt, 0), expected);
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth + 1);
        click(&mut rt, "Undo");
        assert_eq!(mix_points(&rt, 0), source);
        click(&mut rt, "Redo");
        assert_eq!(mix_points(&rt, 0), expected);
        click(&mut rt, "auto-param-1");
        click(&mut rt, "auto-range");
        click(&mut rt, "range-paste");
        assert!(rt.find("range-editor").is_some());
        assert!(mix_points(&rt, 1).is_empty());
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth + 1);
        click(&mut rt, "range-back");
        let reopened = Controller::open(rt.state.song.ctl.save_copy()?, true)?;
        let track = reopened.project().track(id).unwrap();
        assert_eq!(track.volume_db(), original.tracks()[0].volume_db());
        assert_eq!(track.pan(), original.tracks()[0].pan());
        assert_eq!(
            Patch::read(track).map_err(anyhow::Error::msg)?.volume,
            expected
        );
        Ok(())
    }

    #[test]
    fn graphical_mixer_lanes_create_move_delete_undo_and_reopen() -> anyhow::Result<()> {
        let (_dir, mut rt) = mixer()?;
        let doc = rt.state.song.doc().clone();
        let mut expected = Vec::new();
        for (lane, midpoint) in [-24., 0., 632.4555].into_iter().enumerate() {
            rt.click(&format!("auto-param-{lane}"));
            rt.settle_all();
            let rect = graph_rect(&rt);
            let create = graph_pos(rect, 0.25 + lane as f32 * 0.05, 0.50);
            click_pos(&mut rt, create);
            assert!(rt.state.notice.is_empty(), "create: {}", rt.state.notice);
            let created = mix_points(&rt, lane);
            assert_eq!(created.len(), 1);
            assert!(
                (created[0].value - midpoint).abs() < 0.01,
                "lane {lane}: {created:?}"
            );
            let undo_before_move = rt.state.song.ctl.undo_stack().undo_len();
            let target = graph_pos(rect, 0.55 + lane as f32 * 0.04, 0.72);
            drag_pos(&mut rt, create, target);
            assert!(rt.state.notice.is_empty(), "move: {}", rt.state.notice);
            let moved = mix_points(&rt, lane);
            assert_eq!(moved.len(), 1);
            assert!(moved[0].tick > created[0].tick && moved[0].value > created[0].value);
            assert_eq!(
                rt.state.song.ctl.undo_stack().undo_len(),
                undo_before_move + 1
            );
            click_pos(&mut rt, target);
            rt.click("auto-delete");
            assert!(mix_points(&rt, lane).is_empty());
            rt.click("Undo");
            assert_eq!(mix_points(&rt, lane), moved);
            expected.push(moved);
        }
        let reopened = Controller::open(rt.state.song.ctl.save_copy()?, true)?;
        let track = &reopened.project().tracks()[0];
        assert_eq!(track.volume_db(), doc.tracks()[0].volume_db());
        assert_eq!(track.pan(), doc.tracks()[0].pan());
        assert_eq!(track.devices().len(), doc.tracks()[0].devices().len());
        let patch = Patch::read(track).map_err(anyhow::Error::msg)?;
        assert_eq!(patch.volume, expected[0]);
        assert_eq!(patch.pan, expected[1]);
        assert_eq!(patch.cutoff, expected[2]);
        Ok(())
    }

    #[test]
    fn graphical_multi_point_selection_jitter_crossing_and_collision() -> anyhow::Result<()> {
        // WI-POINT-43: exercise nearest-hit selection, jitter, crossing and
        // exact-tick collisions through the mounted graph, including undo.
        let (_dir, mut rt) = mixer()?;
        let rect = graph_rect(&rt);
        let pos_a = graph_pos(rect, 0.20, 0.30);
        let pos_b = graph_pos(rect, 0.50, 0.55);
        let pos_c = graph_pos(rect, 0.80, 0.80);
        for pos in [pos_a, pos_b, pos_c] {
            click_pos(&mut rt, pos);
        }
        let created = mix_points(&rt, 0);
        assert_eq!(created.len(), 3);
        let (a, b, c) = (created[0], created[1], created[2]);
        assert!(a.tick < b.tick && b.tick < c.tick);
        let undo = rt.state.song.ctl.undo_stack().undo_len();
        click_pos(&mut rt, graph_pos(rect, 0.508, 0.565));
        assert_eq!(
            rt.state.automation.tick,
            Some(b.tick),
            "nearest hit selects B"
        );
        assert_eq!(mix_points(&rt, 0), created);
        drag_pos(&mut rt, pos_b, (pos_b.0 + 1., pos_b.1 - 1.));
        assert_eq!(mix_points(&rt, 0), created);
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo,
            "jitter is not an edit"
        );

        drag_pos(&mut rt, pos_a, graph_pos(rect, 0.92, 0.30));
        let crossed = mix_points(&rt, 0);
        assert_eq!(crossed.len(), 3);
        assert_eq!(crossed[..2], [b, c]);
        assert!(crossed[2].tick > c.tick);
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), undo + 1);
        rt.click("Undo");
        assert_eq!(mix_points(&rt, 0), created);

        drag_pos(&mut rt, pos_b, pos_c);
        let collided = mix_points(&rt, 0);
        assert_eq!(
            collided.len(),
            2,
            "exact-tick landing replaces the occupant: {collided:?}"
        );
        assert_eq!(collided[0], a);
        assert_eq!(collided[1].tick, c.tick);
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), undo + 1);
        rt.click("Undo");
        assert_eq!(mix_points(&rt, 0), created);
        Ok(())
    }

    #[test]
    fn cancelled_and_stale_graph_drags_never_commit() -> anyhow::Result<()> {
        let (_dir, mut rt) = mixer()?;
        let doc = rt.state.song.doc().clone();
        let (x, y) = rt.find("automation-graph").unwrap();
        for stale in [false, true] {
            rt.pointer_down(x, y);
            rt.pointer_move(x + 32., y);
            rt.frame(0.016);
            assert!(rt.state.automation.drag.is_some());
            if stale {
                rt.state
                    .song
                    .ctl
                    .set_track_locked(doc.tracks()[0].id(), true)?;
                assert!(rt.state.song.ctl.undo()?);
            } else {
                super::super::cancel(&mut rt.state);
            }
            rt.pointer_up(x + 32., y);
            rt.frame(0.016);
            assert!(Arc::ptr_eq(&doc, rt.state.song.doc()));
            assert!(rt.state.automation.drag.is_none());
        }
        Ok(())
    }
}
