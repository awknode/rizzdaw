//! Off-thread phrase edits shared by effect and rack envelopes. Half-open
//! ranges preserve leading silence, so duplicating a bar stays on the beat.
use super::{Control, Document, EffectControl, El, PPQ, Palette, Point, Shape, Studio, el};
use anyhow::{Context, Result, ensure};
use rizz_core::TrackId;
use rizz_engine::automation::MAX_POINTS;
use rizzdaw_rune::controller::forge::{self, ForgeEdit};
use rune::{TextEdit, TextStyle, text_input};
use std::{ops::Range, sync::Arc};

#[derive(Clone, Copy)]
pub(crate) enum Owner {
    Fx(EffectControl),
    Macro(TrackId, usize),
}

impl Owner {
    fn compatible(self, other: Self) -> bool {
        match (self, other) {
            (Self::Fx(a), Self::Fx(b)) => std::ptr::eq(a.desc, b.desc),
            (Self::Macro(..), Self::Macro(..)) => true,
            _ => false,
        }
    }

    fn points(self, s: &Studio) -> Result<Vec<Point>> {
        Ok(match self {
            Self::Fx(c) => {
                s.song
                    .ctl
                    .automation_lane(c.target, c.device, c.desc.key)?
                    .points
            }
            Self::Macro(id, i) => s.song.ctl.rack_macro_lane(id, i)?.points,
        })
    }

    fn label(self) -> String {
        match self {
            Self::Fx(c) => format!(
                "{} · {} to {}",
                c.desc.name,
                Control::Effect(c).value(c.desc.min.into()),
                Control::Effect(c).value(c.desc.max.into())
            ),
            Self::Macro(_, i) => format!("Rack M{i} · 0 to 100%"),
        }
    }
}

pub(crate) struct Phrase {
    owner: Owner,
    points: Vec<Point>,
}

pub(super) struct Editor {
    owner: Owner,
    snapshot: Arc<Document>,
    source: Vec<Point>,
    fields: [TextEdit; 4],
    status: String,
}

#[derive(Clone, Copy)]
enum Action {
    Copy,
    Paste,
    Duplicate,
    Move,
    Delete,
    Value,
    Curve(Shape),
}

fn tick(field: &TextEdit) -> Result<i64> {
    let t = field
        .text
        .trim()
        .parse::<i64>()
        .context("Enter a whole tick")?;
    ensure!(t >= 0, "Ticks start at zero");
    Ok(t)
}

impl Editor {
    fn bounds(&self) -> Result<Range<i64>> {
        let a = tick(&self.fields[0])?;
        let b = tick(&self.fields[1])?;
        ensure!(a < b, "End tick must follow start");
        Ok(a..b)
    }

    fn selection(&self) -> Result<Phrase> {
        let range = self.bounds()?;
        let points: Vec<_> = self
            .source
            .iter()
            .filter(|p| range.contains(&p.tick))
            .map(|p| Point {
                tick: p.tick - range.start,
                ..*p
            })
            .collect();
        ensure!(!points.is_empty(), "No points in this range");
        Ok(Phrase {
            owner: self.owner,
            points,
        })
    }

    fn changed(&self, action: Action, copy: Option<&Phrase>) -> Result<Vec<Point>> {
        let mut output = self.source.clone();
        let mut incoming;
        let destination;
        if matches!(action, Action::Paste) {
            let phrase = copy.context("Copy automation first")?;
            ensure!(
                self.owner.compatible(phrase.owner),
                "Paste into the same effect parameter or another rack macro"
            );
            incoming = phrase.points.clone();
            destination = tick(&self.fields[2])?;
        } else {
            let bounds = self.bounds()?;
            incoming = self.selection()?.points;
            if !matches!(action, Action::Duplicate) {
                output.retain(|p| !bounds.contains(&p.tick));
            }
            destination = match action {
                Action::Move => tick(&self.fields[2])?,
                Action::Duplicate => bounds.end,
                Action::Delete => return Ok(output),
                Action::Value => {
                    let mut value = self.fields[3]
                        .text
                        .trim()
                        .parse::<f64>()
                        .context("Enter a numeric value")?;
                    ensure!(value.is_finite(), "Enter a finite value");
                    match self.owner {
                        Owner::Macro(..) => value /= 100.,
                        Owner::Fx(c) => {
                            // Endpoint strings such as "0.1" must round-trip
                            // through the actual f32 descriptor boundaries.
                            let v = value as f32;
                            if v == c.desc.min || v == c.desc.max {
                                value = f64::from(v);
                            }
                        }
                    }
                    for p in &mut incoming {
                        p.value = value;
                    }
                    bounds.start
                }
                Action::Curve(shape) => {
                    for p in &mut incoming {
                        p.shape = shape;
                    }
                    bounds.start
                }
                Action::Copy | Action::Paste => anyhow::bail!("Invalid edit"),
            };
        }
        ensure!(
            incoming.len() + output.len() <= MAX_POINTS,
            "Lane point limit reached"
        );
        for pt in &mut incoming {
            pt.tick = pt
                .tick
                .checked_add(destination)
                .context("Point exceeds timeline")?;
        }
        output.extend(incoming);
        output.sort_unstable_by_key(|p| p.tick);
        ensure!(
            output.windows(2).all(|w| w[0].tick != w[1].tick),
            "Destination tick occupied · choose a clear position"
        );
        Ok(output)
    }

    fn apply(&mut self, s: &mut Studio, action: Action) -> Result<()> {
        ensure!(
            !s.lost && !s.automation.active() && Arc::ptr_eq(&self.snapshot, s.song.doc()),
            "Project changed · return to graph and select again"
        );
        let selected = s.song.doc().tracks().get(s.track).map(|t| t.id());
        let target = match self.owner {
            Owner::Fx(c) => c.target,
            Owner::Macro(id, _) => rizz_core::edit::DeviceTarget::Track(id),
        };
        if let rizz_core::edit::DeviceTarget::Track(id) = target {
            ensure!(selected == Some(id), "Track changed · select again");
        }
        if matches!(action, Action::Copy) {
            let phrase = self.selection()?;
            self.status = format!(
                "Copied {} points · paste at the destination tick",
                phrase.points.len()
            );
            s.automation_copy = Some(phrase);
            return Ok(());
        }
        let points = self.changed(action, s.automation_copy.as_ref())?;
        match self.owner {
            Owner::Fx(c) => s.run(|ctl| {
                ctl.replace_automation_points(
                    &self.snapshot,
                    c.target,
                    c.device,
                    c.desc.key,
                    points,
                )
            }),
            Owner::Macro(track, index) => {
                let forge_track = s
                    .song
                    .doc()
                    .track(track)
                    .is_some_and(|track| forge::has_forge(track));
                if forge_track {
                    s.run(|ctl| {
                        ctl.start_forge_edit(track, ForgeEdit::ReplaceMacroLane { index, points })
                    })
                } else {
                    s.run(|ctl| ctl.replace_macro_points(&self.snapshot, track, index, points))
                }
            }
        }
        ensure!(s.notice.is_empty(), "{}", s.notice);
        Ok(())
    }

    fn correction_focus(&self, action: Action) -> Option<usize> {
        if matches!(action, Action::Paste) {
            return Some(2);
        }
        if tick(&self.fields[0]).is_err() {
            return Some(0);
        }
        if self.bounds().is_err() {
            return Some(1);
        }
        match action {
            Action::Move => Some(2),
            Action::Value => Some(3),
            _ => None,
        }
    }

    pub(super) fn view(&self, s: &Studio, p: &Palette, w: f32, h: f32) -> El {
        let u = p.scale.min(w / 790.).min(h / 365.);
        let count = self
            .bounds()
            .map(|r| self.source.iter().filter(|pt| r.contains(&pt.tick)).count())
            .unwrap_or(0);
        let mut panel = el()
            .key("range-editor")
            .size(w, h)
            .fill(p.bg)
            .child(
                p.label(
                    format!("Edit points  ·  {}", self.owner.label()),
                    17.,
                    700.,
                    p.accent,
                )
                .absolute(24. * u, 24. * u),
            )
            .child(
                p.control_tx("range-back", "Back to graph", 132., false, |s, tx| {
                    let ring = tx.focus_visible();
                    s.automation.range = None;
                    tx.return_focus("auto-range", ring);
                })
                .press_on_return()
                .absolute(622. * u, 18. * u),
            )
            .child(
                p.label(
                    format!(
                        "{count} selected  ·  end excluded  ·  {PPQ} ticks per beat  ·  playhead {}",
                        s.position.max(0)
                    ),
                    14.,
                    550.,
                    p.dim,
                )
                .absolute(24. * u, 64. * u),
            );
        for (i, label) in ["First tick", "End tick", "Destination tick", "Value"]
            .into_iter()
            .enumerate()
        {
            let x = (24. + i as f32 * 185.) * u;
            panel = panel
                .child(p.label(label, 13., 600., p.dim).absolute(x, 106. * u))
                .child(
                    text_input(&self.fields[i], TextStyle::new(15. * u, 600.))
                        .key(format!("range-field-{i}"))
                        .label(label)
                        .single_line()
                        .select_all_on_focus(true)
                        .size(172. * u, 32. * u)
                        .padding(5. * u)
                        .fill(p.panel)
                        .color(p.accent)
                        .border(1., p.dim)
                        .on_edit_opt(move |s: &mut Studio| {
                            s.automation.range.as_mut().map(|r| &mut r.fields[i])
                        })
                        .absolute(x, 130. * u),
                );
        }
        for (i, (key, label, action)) in [
            ("range-copy", "Copy", Action::Copy),
            ("range-duplicate", "Duplicate after", Action::Duplicate),
            ("range-paste", "Paste at tick", Action::Paste),
            ("range-move", "Move to tick", Action::Move),
            ("range-value", "Set value", Action::Value),
            ("range-step", "Step", Action::Curve(Shape::Step)),
            ("range-linear", "Linear", Action::Curve(Shape::Linear)),
            ("range-curve", "Curved", Action::Curve(Shape::Curved)),
            ("range-delete", "Delete points", Action::Delete),
        ]
        .into_iter()
        .enumerate()
        {
            panel = panel.child(
                p.control_tx(key, label, 136., false, move |s, tx| {
                    let Some(mut editor) = s.automation.range.take() else {
                        return;
                    };
                    match editor.apply(s, action) {
                        Err(e) => {
                            editor.status = e.to_string();
                            let correction = editor.correction_focus(action);
                            s.automation.range = Some(editor);
                            if let Some(field) = correction {
                                let key = format!("range-field-{field}");
                                tx.focus(key.clone(), false);
                                tx.select_all_text(key);
                            } else {
                                tx.focus(key, false);
                            }
                        }
                        Ok(()) if matches!(action, Action::Copy) => {
                            s.automation.range = Some(editor);
                        }
                        Ok(()) => {
                            let ring = tx.focus_visible();
                            tx.return_focus("auto-range", ring);
                        }
                    }
                })
                .disabled(
                    s.lost || (matches!(action, Action::Paste) && s.automation_copy.is_none()),
                )
                .press_on_return()
                .absolute(
                    (24. + (i % 5) as f32 * 148.) * u,
                    (190. + (i / 5) as f32 * 42.) * u,
                ),
            );
        }
        panel.child(
            p.label(&self.status, 14., 600., p.accent)
                .absolute(24. * u, 285. * u),
        )
    }
}

pub(crate) fn button(
    s: &Studio,
    p: &Palette,
    owner: Owner,
    selected: Option<Point>,
    start: i64,
    span: i64,
    w: f32,
) -> El {
    let u = p.scale;
    let snapshot = s.song.doc().clone();
    let (x, y) = if w / u >= 1100. {
        (692., 62.)
    } else {
        (w / u - 134., 20.)
    };
    p.control_tx("auto-range", "Edit range", 104., false, move |s, tx| {
        if !Arc::ptr_eq(&snapshot, s.song.doc()) || s.automation.active() || s.lost {
            return;
        }
        let source = match owner.points(s) {
            Ok(v) => v,
            Err(e) => {
                s.notice = e.to_string();
                return;
            }
        };
        let (first, end) = selected.map_or((start, start.saturating_add(span)), |pt| {
            (pt.tick, pt.tick.saturating_add(1))
        });
        let value = selected.map_or_else(String::new, |pt| match owner {
            Owner::Fx(_) => pt.value.to_string(),
            Owner::Macro(..) => (pt.value * 100.).to_string(),
        });
        let fields = [
            first.to_string(),
            end.to_string(),
            s.position.max(0).to_string(),
            value,
        ]
        .map(|v| TextEdit::new(&v));
        s.automation.range = Some(Editor {
            owner,
            snapshot: snapshot.clone(),
            source,
            fields,
            status: "Select a time range, or edit a single point by entering its exact value."
                .into(),
        });
        tx.focus("range-field-0", false);
        tx.select_all_text("range-field-0");
    })
    .disabled(s.automation.active() || s.lost)
    .press_on_return()
    .absolute(x * u, y * u)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Controller, Score};
    use rizz_core::edit::DeviceTarget;
    use rizz_core::{BuiltinKind, DeviceId, ProjectId, ProjectMeta};
    use std::path::PathBuf;

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn empty_document() -> Arc<Document> {
        Document::new(ProjectMeta::new(
            ProjectId::new(),
            "Range test",
            "2026-01-01T00:00:00Z",
            "1",
        ))
        .into()
    }

    fn filter_control() -> EffectControl {
        let desc =
            rizz_core::params::find_param(rizz_dsp::builtin_params(BuiltinKind::Filter), "q")
                .unwrap()
                .1;
        EffectControl {
            target: DeviceTarget::Master,
            device: DeviceId::new(),
            desc,
        }
    }

    #[test]
    fn effect_endpoint_text_round_trips_through_the_f32_boundary() {
        let control = filter_control();
        let raw = "0.1".parse::<f64>().unwrap();
        assert!(raw < f64::from(control.desc.min));
        let editor = Editor {
            owner: Owner::Fx(control),
            snapshot: empty_document(),
            source: vec![Point {
                tick: 0,
                value: 1.,
                shape: Shape::Linear,
            }],
            fields: ["0", "480", "0", "0.1"].map(TextEdit::new),
            status: String::new(),
        };
        let points = editor.changed(Action::Value, None).unwrap();
        assert_eq!(points[0].value, f64::from(control.desc.min));
        assert!(
            (f64::from(control.desc.min)..=f64::from(control.desc.max)).contains(&points[0].value)
        );
    }

    fn fixture(label: &str) -> Result<(Folder, Studio, Owner)> {
        let dir = Folder(
            std::env::temp_dir().join(format!("automation-range-{label}-{}", ProjectId::new())),
        );
        std::fs::create_dir(&dir.0)?;
        let file = Controller::create(&dir.0.join("Song.rizz"))?;
        let mut studio = Studio::new(Score::load(&file, true)?);
        let target = DeviceTarget::Track(studio.song.doc().tracks()[0].id());
        let device = studio
            .song
            .ctl
            .insert_builtin(target, 0, BuiltinKind::Filter)?;
        let desc =
            rizz_core::params::find_param(rizz_dsp::builtin_params(BuiltinKind::Filter), "q")
                .unwrap()
                .1;
        let owner = Owner::Fx(EffectControl {
            target,
            device,
            desc,
        });
        studio.song.ctl.add_track("Other")?;
        for point in [
            Point {
                tick: 120,
                value: 1.,
                shape: Shape::Step,
            },
            Point {
                tick: 480,
                value: 2.,
                shape: Shape::Curved,
            },
            Point {
                tick: 960,
                value: 3.,
                shape: Shape::Linear,
            },
        ] {
            studio
                .song
                .ctl
                .edit_automation(target, device, "q", None, Some(point))?;
        }
        Ok((dir, studio, owner))
    }

    fn editor(owner: Owner, s: &Studio, fields: [&str; 4]) -> Editor {
        Editor {
            owner,
            snapshot: s.song.doc().clone(),
            source: owner.points(s).unwrap(),
            fields: fields.map(TextEdit::new),
            status: String::new(),
        }
    }

    #[test]
    fn grouped_points_keep_pickup_end_guard_and_commit_once() -> Result<()> {
        let (_dir, mut s, owner) = fixture("grouped")?;
        let source = owner.points(&s)?;
        let mut first = editor(owner, &s, ["0", "960", "840", "0.1"]);
        first.apply(&mut s, Action::Copy)?;
        assert!(
            first.apply(&mut s, Action::Paste).is_err(),
            "the end-guard collision must reject the paste"
        );
        assert_eq!(owner.points(&s)?, source);

        let undo_before = s.song.ctl.undo_stack().undo_len();
        first.apply(&mut s, Action::Value)?;
        assert_eq!(
            s.song.ctl.undo_stack().undo_len(),
            undo_before + 1,
            "one range edit is one undo entry"
        );
        let valued = owner.points(&s)?;
        assert_eq!(valued[0].value, f64::from(0.1_f32));
        assert_eq!(valued[1].value, f64::from(0.1_f32));
        assert!(
            first.apply(&mut s, Action::Delete).is_err(),
            "a committed editor is stale and cannot delete newer state"
        );
        assert!(s.song.ctl.undo()?);
        assert_eq!(owner.points(&s)?, source);
        assert!(s.song.ctl.redo()?);
        assert_eq!(owner.points(&s)?, valued);
        assert!(s.song.ctl.undo()?);

        let mut foreign = editor(owner, &s, ["0", "960", "840", "0.1"]);
        s.select_track(1);
        let error = foreign.apply(&mut s, Action::Copy).unwrap_err();
        assert!(error.to_string().contains("Track changed"), "{error}");
        assert_eq!(owner.points(&s)?, source);
        s.select_track(0);

        let mut duplicate = editor(owner, &s, ["0", "960", "840", "0.1"]);
        let undo_before = s.song.ctl.undo_stack().undo_len();
        duplicate.apply(&mut s, Action::Duplicate)?;
        assert_eq!(s.song.ctl.undo_stack().undo_len(), undo_before + 1);
        let result = owner.points(&s)?;
        assert_eq!(
            result.iter().map(|p| p.tick).collect::<Vec<_>>(),
            [120, 480, 960, 1080, 1440]
        );
        assert_eq!(result[4].shape, Shape::Curved);
        assert!(duplicate.apply(&mut s, Action::Delete).is_err());
        assert!(s.song.ctl.undo()?);
        assert_eq!(owner.points(&s)?, source);
        assert!(s.song.ctl.redo()?);
        assert_eq!(owner.points(&s)?, result);
        Ok(())
    }

    #[test]
    fn move_curve_and_delete_replace_the_whole_lane_once() -> Result<()> {
        let (_dir, mut s, owner) = fixture("move")?;
        let mut moving = editor(owner, &s, ["0", "960", "1920", ""]);
        let undo_before = s.song.ctl.undo_stack().undo_len();
        moving.apply(&mut s, Action::Move)?;
        assert_eq!(s.song.ctl.undo_stack().undo_len(), undo_before + 1);
        let moved = owner.points(&s)?;
        assert_eq!(
            moved.iter().map(|p| p.tick).collect::<Vec<_>>(),
            [960, 2040, 2400]
        );

        let mut curving = editor(owner, &s, ["2040", "2401", "", ""]);
        curving.apply(&mut s, Action::Curve(Shape::Curved))?;
        let curved = owner.points(&s)?;
        assert!(curved[1..].iter().all(|p| p.shape == Shape::Curved));

        let mut deleting = editor(owner, &s, ["2040", "2401", "", ""]);
        deleting.apply(&mut s, Action::Delete)?;
        assert_eq!(owner.points(&s)?, &moved[..1]);
        assert!(s.song.ctl.undo()?);
        assert_eq!(owner.points(&s)?, curved);
        assert!(s.song.ctl.redo()?);
        assert_eq!(owner.points(&s)?, &moved[..1]);
        Ok(())
    }
}
