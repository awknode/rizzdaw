//! A single outgoing depth segment, independent of the playhead-bar tools.
//! Use the shared signed curve facts in the Matrix's compact dock layout.
use super::*;
use crate::workspace_ui::transform_preview::{CurveShape, MatrixCurveModel};

/// At a point the *new* segment begins. Outside the lane the evaluator
/// holds an endpoint; there is no editable segment there.
pub(super) fn segment(points: &[Point], tick: i64) -> Option<(usize, [Point; 2])> {
    let right = points.partition_point(|p| p.tick <= tick);
    let left = right.checked_sub(1)?;
    Some((left, [points[left], *points.get(right)?]))
}

fn project(slot: u64, revision: u64, [a, b]: [Point; 2]) -> MatrixCurveModel {
    MatrixCurveModel {
        key: format!("forge-depth-{slot}-curve"),
        label: format!("Matrix {slot} signed depth"),
        shape: match a.shape {
            Shape::Step => CurveShape::Step,
            Shape::Linear => CurveShape::Linear,
            Shape::Curved => CurveShape::SCurve,
        },
        start: (a.value * 100.) as f32,
        end: (b.value * 100.) as f32,
        // Stored depths are already signed. No manual-depth multiplier.
        scale: 1.,
        unit: "%".into(),
        revision,
    }
}

const W: f32 = 98.;
const H: f32 = 30.;

fn y(depth: f64) -> f32 {
    H * 0.5 - depth as f32 * (H * 0.5 - 3.)
}

fn trace([a, b]: [Point; 2]) -> Vec<[f32; 2]> {
    if a.shape == Shape::Step {
        return vec![[3., y(a.value)], [W - 3., y(a.value)], [W - 3., y(b.value)]];
    }
    // Normalize only the horizontal drawing domain. Sample through the
    // engine evaluator so even very short ramps keep the actual easing.
    let pair = [Point { tick: 0, ..a }, Point { tick: 32, ..b }];
    (0..=32)
        .map(|tick| {
            let x = 3. + tick as f32 / 32. * (W - 6.);
            [x, y(evaluate(&pair, tick).unwrap_or(a.value))]
        })
        .collect()
}

fn plot(t: Tokens, pair: [Point; 2], tick: i64, depth: f64) -> El {
    let [a, b] = pair;
    let x = 3. + (tick - a.tick) as f32 / (b.tick - a.tick) as f32 * (W - 6.);
    let shape = rune::Shape::new()
        .rect([0., 0., W, H], t.raised)
        .rect([0., H * 0.5 - 0.5, W, 1.], t.secondary.alpha(0.55))
        .rect([x - 0.5, 0., 1., H], t.secondary.alpha(0.65))
        .stroke(trace(pair), 1.6, t.accent)
        .rect([x - 2., y(depth) - 2., 4., 4.], t.text);
    rune::canvas(shape.view_box(W, H)).size(W, H).a11y_hidden()
}

pub(super) fn strip(
    address: Address,
    points: &[Point],
    applied: bool,
    reason: Option<&str>,
    dock: &Dock,
) -> El {
    let slot = address.row.slot;
    let t = address.row.t;
    let tick = address.tick;
    let Some((_, pair @ [a, b])) = segment(points, tick).filter(|_| applied) else {
        let message = if !applied {
            reason.unwrap_or("Depth preview unavailable").to_owned()
        } else if let Some(first) = points.first().filter(|p| tick < p.tick) {
            format!(
                "Holding {:+.1}% · first point at tick {}",
                first.value * 100.,
                first.tick
            )
        } else if let Some(last) = points.last() {
            format!(
                "Holding {:+.1}% · last point at tick {}",
                last.value * 100.,
                last.tick
            )
        } else {
            "Manual depth · write two points to shape a segment".into()
        };
        return row().h(H).items_center().child(
            text(format!("{slot:02}   {message}"))
                .key(format!("forge-depth-{slot}-curve-status"))
                .font(CAPTION)
                .color(t.secondary)
                .label(format!("Matrix {slot} · {message}")),
        );
    };
    let model = project(slot, address.revision, pair);
    let (name, next, shape) = match model.shape {
        CurveShape::Step => ("Step", "Linear", Shape::Linear),
        CurveShape::Linear => ("Linear", "S-curve", Shape::Curved),
        CurveShape::SCurve => ("S-curve", "Step", Shape::Step),
        CurveShape::Exponential | CurveShape::Logarithmic => return el(),
    };
    let depth = evaluate(&pair, tick).unwrap_or(a.value);
    let summary = format!(
        "{name}  {:+.1}{} → {:+.1}{}",
        model.start, model.unit, model.end, model.unit
    );
    let timing = format!("Ticks {} → {} · now {:+.1}%", a.tick, b.tick, depth * 100.);
    let detail = format!(
        "{} · {name} from {:+}% at tick {} to {:+}% at tick {} · tick {tick}: {:+.2}%",
        model.label,
        a.value * 100.,
        a.tick,
        b.value * 100.,
        b.tick,
        depth * 100.
    );
    let graph = row()
        .items_center()
        .gap(6.)
        .key(model.key.clone())
        .role("img")
        .label(detail.clone())
        .help(detail.clone())
        .child(plot(t, pair, tick, depth))
        .child(
            col()
                .w(276.)
                .child(
                    text(summary)
                        .key(format!("{}-summary", model.key))
                        .font(CAPTION.lh(15.))
                        .color(t.accent),
                )
                .child(
                    text(timing)
                        .key(format!("{}-ticks", model.key))
                        .font(CAPTION.lh(15.))
                        .color(t.secondary)
                        .truncate(),
                ),
        );
    let key = format!("forge-depth-{slot}-segment");
    let action = reason.map_or_else(
        || {
            let result = evaluate(&[Point { shape, ..a }, b], tick).unwrap_or(a.value);
            format!(
                "Set only this segment to {next} · depth at tick {tick} becomes {:+.2}% · undoable",
                result * 100.
            )
        },
        str::to_owned,
    );
    let face = fx::button(
        t,
        &key,
        &format!("→ {next}"),
        98.,
        false,
        reason.is_none(),
        |_| {},
    )
    .label(format!("{detail} · {action}"))
    .help(action);
    let button = if reason.is_none() {
        dock.button(face, key, move |s, tx| {
            address.apply(s, tx, Change::Segment(pair, shape), "segment");
        })
    } else {
        face
    };
    row().h(H).items_center().gap(6.).child(graph).child(button)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const POINTS: [Point; 3] = [
        Point {
            tick: 120,
            value: -1.,
            shape: Shape::Linear,
        },
        Point {
            tick: 1080,
            value: 1.,
            shape: Shape::Step,
        },
        Point {
            tick: 2040,
            value: -0.625,
            shape: Shape::Curved,
        },
    ];

    #[test]
    fn signed_curve_uses_the_outgoing_shape_and_excludes_endpoint_holds() {
        assert_eq!(segment(&[], 120), None);
        assert_eq!(segment(&POINTS[..1], 120), None);
        for tick in [0, 119, 2040, 2041] {
            assert_eq!(segment(&POINTS, tick), None);
        }
        let (index, mut pair) = segment(&POINTS, 1079).unwrap();
        assert_eq!(index, 0);
        let model = project(2, 17, pair);
        assert_eq!(model.shape, CurveShape::Linear);
        assert_eq!((model.start, model.end, model.scale), (-100., 100., 1.));
        assert_eq!(trace(pair)[8], [26., 21.]); // −50% at one quarter
        pair[0].shape = Shape::Curved;
        assert_eq!(project(2, 17, pair).shape, CurveShape::SCurve);
        assert_eq!(trace(pair)[8], [26., 23.25]); // −68.75%
        let (index, pair) = segment(&POINTS, 1080).unwrap();
        assert_eq!(index, 1);
        assert_eq!(project(2, 17, pair).shape, CurveShape::Step);
        assert_eq!(trace(pair), [[3., 3.], [95., 3.], [95., 22.5]]);
    }

    #[test]
    fn compact_curve_updates_one_segment_and_rejects_stale_input() -> anyhow::Result<()> {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let path = crate::Controller::create(&dir.path().join("Segment.rizz"))?;
        let mut score = crate::Score::load(&path, true)?;
        let track = score.ctl.add_forge_track("Gold Finch")?;
        let target = Target {
            track,
            slot: score
                .doc()
                .track(track)
                .unwrap()
                .native_instrument()
                .unwrap()
                .id,
            revision: score.ctl.document_revision(),
        };
        score.ctl.edit_matrix_depth(target, 1, POINTS.to_vec())?;
        score.reindex();
        let mut s = Studio::new(score);
        crate::forge::open_first_editor_matrix(&mut s);
        s.position = 360;
        let mut rt = rune::Runtime::new(
            s,
            |s: &Studio, _: &mut rune::Cx<Studio>| crate::forge::view(s, 516., 1100.),
            (516., 1100.),
            rune::Env::new(true, 1.),
        );
        let button = "forge-depth-1-segment";
        let visible = |rt: &rune::Runtime<Studio>, key: &str, text: &str| {
            rt.elements().iter().any(|e| {
                !e.exiting && e.key.as_deref() == Some(key) && e.text.as_deref() == Some(text)
            })
        };
        let enter = |rt: &mut rune::Runtime<Studio>| {
            let ev = rune::KeyEvent::from(Key::Enter);
            rt.key(ev.clone());
            rt.key_up(ev);
            rt.frame(0.016);
        };
        rt.frame(0.016);
        let original = rt.state.song.doc().clone();
        let history = rt.state.song.ctl.undo_stack().undo_len();
        assert!(rt.find(button).unwrap().0 + 49. <= 516.);
        assert!(visible(
            &rt,
            "forge-depth-1-curve-summary",
            "Linear  -100.0% → +100.0%"
        ));
        assert!(visible(
            &rt,
            "forge-depth-1-curve-ticks",
            "Ticks 120 → 1080 · now -50.0%"
        ));
        rt.update(|s, tx| dock::focus(s, tx, button));
        rt.frame(0.016);
        rt.state.position = 1080; // stale key must not edit the next segment
        enter(&mut rt);
        rt.update(|s, tx| {
            s.position = 360;
            s.playing = true;
            tx.instant();
        });
        rt.frame(0.016);
        rt.click(button);
        rt.frame(0.016);
        assert!(Arc::ptr_eq(&original, rt.state.song.doc()));
        rt.update(|s, tx| {
            s.playing = false;
            tx.instant();
        });
        rt.frame(0.016);
        rt.update(|s, tx| dock::focus(s, tx, button));
        rt.frame(0.016);
        enter(&mut rt);
        assert!(visible(
            &rt,
            "forge-depth-1-curve-ticks",
            "Ticks 120 → 1080 · now -68.8%"
        ));
        let curved = rt.state.song.doc().clone();
        let mut expected = POINTS;
        expected[0].shape = Shape::Curved;
        assert_eq!(
            Lanes::read(curved.track(track).unwrap()).unwrap().lanes[0].points,
            expected
        );
        rt.click(button);
        rt.frame(0.016);
        assert!(visible(
            &rt,
            "forge-depth-1-curve-ticks",
            "Ticks 120 → 1080 · now -100.0%"
        ));
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), history + 2);
        assert!(rt.state.forge.editor.as_ref().unwrap().current(&rt.state));
        assert!(rt.state.song.ctl.undo()? && Arc::ptr_eq(&curved, rt.state.song.doc()));
        assert!(rt.state.song.ctl.undo()? && Arc::ptr_eq(&original, rt.state.song.doc()));
        Ok(())
    }
}
