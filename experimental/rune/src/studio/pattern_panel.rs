//! One editable rhythm draft. A preview owns the exact take shown in the
//! event list; commit consumes that take without running the generator again.
#![cfg(all(feature = "workspace-experimental", feature = "manifold-experimental"))]

use crate::{
    Studio,
    design::{CAPTION, LABEL, NUMBER, SECTION},
    workspace_ui::patterns::{
        self, PatternAction, PatternHost, PatternIntent, PatternModel, PatternParam, PatternUi,
    },
};
use rizz_core::{Document, TrackId, time::TICKS_PER_BAR};
use rizzdaw_rune::controller::manifold::pattern::{Rhythm, Take};
use rune::{Cx, El, ScrollSpec, col, el, text};
use std::sync::{Arc, Weak};

const KEY: &str = "rhythm";

#[derive(Default)]
pub(crate) struct State {
    ui: PatternUi,
    model: Option<PatternModel>,
    document: Weak<Document>,
    revision: u64,
    target: Option<TrackId>,
    preview: Option<Take>,
    status: String,
}

fn rhythm(model: &PatternModel) -> Rhythm {
    Rhythm {
        steps: model.steps,
        pulses: model.pulses,
        rotation: model.rotation,
        bars: model.bars,
        swing_percent: model.swing_percent,
        gate_percent: model.gate_percent,
        key: model.note_key,
        velocity: model.velocity,
        accent: model.accent,
    }
}

fn selected(s: &Studio) -> Option<TrackId> {
    s.song.doc().tracks().get(s.track).map(|track| track.id())
}

fn current(s: &Studio) -> bool {
    let state = &s.pattern_panel;
    state.target == selected(s)
        && state.revision == s.song.ctl.document_revision()
        && std::ptr::eq(state.document.as_ptr(), Arc::as_ptr(s.song.doc()))
}

/// Call on open and on visible polls. Changing the destination invalidates
/// both an outstanding take and any callbacks from the previous scene.
pub(crate) fn sync(s: &mut Studio) -> bool {
    if current(s) {
        return false;
    }
    let target = selected(s);
    let state = &mut s.pattern_panel;
    state.target = target;
    state.document = Arc::downgrade(s.song.doc());
    state.revision = s.song.ctl.document_revision();
    state.preview = None;
    state.status = if target.is_none() {
        "Select a destination track."
    } else if state.model.is_some() {
        "Project or track changed · Preview again before committing."
    } else {
        "Click the ring to toggle hits. Changing steps, pulses or rotation rebuilds the ring."
    }
    .into();
    if let Some(model) = &mut state.model {
        model.revision += 1;
    } else {
        let mut model = PatternModel {
            key: KEY.into(),
            steps: 8,
            pulses: 3,
            rotation: 1,
            hits: Vec::new(),
            bars: 1,
            swing_percent: 60,
            gate_percent: 50,
            note_key: 48,
            velocity: 96,
            accent: 20,
            arp: Vec::new(),
            revision: 1,
        };
        match rhythm(&model).hit_mask() {
            Ok(mask) => model.hits = mask,
            Err(e) => state.status = e.to_string(),
        }
        state.model = Some(model);
    }
    true
}

impl PatternHost for Studio {
    fn pattern_ui(&self) -> &PatternUi {
        &self.pattern_panel.ui
    }
    fn pattern_ui_mut(&mut self) -> &mut PatternUi {
        &mut self.pattern_panel.ui
    }

    fn pattern_model(&self, key: &str) -> Option<&PatternModel> {
        self.pattern_panel
            .model
            .as_ref()
            .filter(|m| m.key == key && current(self))
    }

    fn emit_pattern(&mut self, intent: PatternIntent) {
        use PatternIntent::*;
        if sync(self) {
            return;
        }
        let state = &mut self.pattern_panel;
        let Some(model) = &mut state.model else {
            return;
        };
        let rebuild = matches!(
            &intent,
            SetSteps { .. } | SetPulses { .. } | SetRotation { .. }
        );
        // UIW10 reduces and emits each adjustment synchronously. Preview and
        // commit additionally carry the revision of the rendered controls.
        match intent {
            PreviewPattern {
                pattern, revision, ..
            } if pattern == model.key && revision == model.revision => {
                model.revision += 1;
                state.preview = None;
                let Some(target) = state.target else {
                    state.status = "Select a destination track.".into();
                    return;
                };
                match rhythm(model).preview_append(&self.song.ctl, target, &model.hits, &model.arp)
                {
                    Ok(take) => {
                        state.status = format!(
                            "{} notes · Commit adds editable MIDI at bar {}.",
                            take.notes().len(),
                            take.start() / TICKS_PER_BAR + 1
                        );
                        state.preview = Some(take);
                    }
                    Err(e) => state.status = e.to_string(),
                }
                return;
            }
            CommitPattern {
                pattern, revision, ..
            } if pattern == model.key && revision == model.revision => {
                commit(self);
                return;
            }
            SetSteps { pattern, value, .. } if pattern == model.key => {
                model.steps = value;
                model.arp.truncate(usize::from(value));
            }
            SetPulses { pattern, value, .. } if pattern == model.key => model.pulses = value,
            SetRotation { pattern, value, .. } if pattern == model.key => model.rotation = value,
            SetSwing {
                pattern, percent, ..
            } if pattern == model.key => model.swing_percent = percent,
            SetGate {
                pattern, percent, ..
            } if pattern == model.key => model.gate_percent = percent,
            SetAccent { pattern, value, .. } if pattern == model.key => model.accent = value,
            SetHit {
                pattern, step, hit, ..
            } if pattern == model.key && step < model.hits.len() => model.hits[step] = hit,
            SetArpStep {
                pattern,
                step,
                offset,
                ..
            } if pattern == model.key && step < usize::from(model.steps) => {
                model.arp.resize(usize::from(model.steps), None);
                model.arp[step] = offset;
            }
            _ => return,
        }
        state.preview = None;
        model.revision += 1;
        if rebuild {
            match rhythm(model).hit_mask() {
                Ok(mask) => model.hits = mask,
                Err(e) => {
                    model.hits.clear();
                    state.status = e.to_string();
                    return;
                }
            }
        }
        state.status = "Draft changed · Preview to check MIDI timing before committing.".into();
    }
}

/// UIW10's six keyboard spinbuttons share their reducer with these pointer
/// steppers. The ring, Preview and Commit are the original UIW10 controls.
pub(crate) fn view(s: &Studio, cx: &mut Cx<Studio>, w: f32, h: f32) -> El {
    let t = s.direction().tokens();
    let state = &s.pattern_panel;
    let mut panel = el().key("pattern-panel").size(w, h).fill(t.background);
    let Some(model) = s.pattern_model(KEY) else {
        return panel.child(
            text("Refreshing MIDI destination…")
                .font(LABEL)
                .color(t.secondary)
                .absolute(16., 12.),
        );
    };
    let name = s
        .song
        .doc()
        .tracks()
        .get(s.track)
        .map_or("Select a track", |track| track.name())
        .chars()
        .take(23)
        .collect::<String>();
    let revision = model.revision;
    let count = model.hits.iter().filter(|&&hit| hit).count();
    panel = panel
        .child(
            text("Euclidean rhythm")
                .font(SECTION)
                .color(t.text)
                .absolute(16., 10.),
        )
        .child(
            text(format!(
                "{count} hits  ·  key {}  ·  velocity {}",
                model.note_key, model.velocity
            ))
            .font(LABEL)
            .color(t.accent)
            .absolute(188., 12.),
        )
        .child(patterns::view(s, cx, t, model).absolute(16., 38.));

    for (index, (param, label, value)) in [
        (PatternParam::Steps, "Steps", model.steps),
        (PatternParam::Pulses, "Pulses", model.pulses),
        (PatternParam::Rotation, "Rotation", model.rotation),
        (PatternParam::Swing, "Swing %", model.swing_percent),
        (PatternParam::Gate, "Gate %", model.gate_percent),
        (PatternParam::Accent, "Accent", model.accent),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 38. + index as f32 * 26.;
        panel = panel
            .child(
                text(label)
                    .font(LABEL)
                    .color(t.secondary)
                    .absolute(188., y + 3.),
            )
            .child(
                text(value.to_string())
                    .font(NUMBER)
                    .color(t.text)
                    .absolute(298., y + 3.),
            );
        for (delta, symbol, x, verb) in [(-1, "−", 260., "decrease"), (1, "+", 334., "increase")]
        {
            panel = panel.child(
                el().key(format!("pattern-{verb}-{index}"))
                    .role("button")
                    .label(format!("{verb} {label}"))
                    .focusable(true)
                    .size(30., 22.)
                    .radius(t.control_radius)
                    .fill(t.raised)
                    .hover_fill(t.stroke)
                    .center()
                    .child(text(symbol).font(SECTION).color(t.accent))
                    .on_press(move |s: &mut Studio, _| {
                        patterns::dispatch_pattern(
                            s,
                            PatternAction::Adjust {
                                pattern: KEY.into(),
                                param,
                                delta,
                                revision,
                            },
                        )
                    })
                    .absolute(x, y),
            );
        }
    }

    let x = 420.;
    let width = w - x - 14.;
    let mut events = el()
        .key("pattern-events")
        .size(width, h - 52.)
        .radius(t.panel_radius)
        .fill(t.panel)
        .child(
            text("MIDI preview · non-audio")
                .font(SECTION)
                .color(t.text)
                .absolute(12., 10.),
        )
        .child(
            text(format!("Destination: {name}"))
                .key("pattern-target")
                .font(LABEL)
                .color(t.secondary)
                .absolute(12., 36.),
        );
    if let Some(take) = &state.preview {
        events = events.child(
            text("Start tick   Length    Key    Velocity")
                .font(NUMBER)
                .color(t.secondary)
                .absolute(12., 64.),
        );
        let mut rows = col()
            .size(width - 24., h - 146.)
            .scroll(ScrollSpec::default());
        for (i, note) in take.notes().iter().enumerate() {
            let start = take.start() + note.start;
            rows = rows.child(
                text(format!(
                    "{start:>10}   {:>6}    {:>3}    {:>8}",
                    note.duration, note.key, note.velocity
                ))
                .key(format!("pattern-event-{i}"))
                .font(NUMBER)
                .color(t.accent)
                .min_h(20.),
            );
        }
        events = events.child(rows.absolute(12., 86.));
    } else {
        events = events
            .child(
                text("Preview lists each note in project ticks.")
                    .font(CAPTION)
                    .color(t.secondary)
                    .absolute(12., 74.),
            )
            .child(
                text("Commit writes the preview to Piano Roll.")
                    .font(CAPTION)
                    .color(t.secondary)
                    .absolute(12., 98.),
            )
            .child(
                text("Existing notes stay in place.")
                    .font(CAPTION)
                    .color(t.secondary)
                    .absolute(12., 122.),
            );
    }
    panel.child(events.absolute(x, 10.)).child(
        text(state.status.clone())
            .key("pattern-status")
            .font(LABEL)
            .color(t.text)
            .absolute(16., h - 28.),
    )
}

fn commit(s: &mut Studio) {
    let state = &mut s.pattern_panel;
    if s.lost || s.record.active() || s.midiin.active() || s.automation.active() {
        state.status = "Finish recording or restore audio before committing.".into();
        return;
    }
    let Some(take) = state.preview.take() else {
        state.status = "Preview the current ring before committing.".into();
        return;
    };
    let mut placed = None;
    s.run(|ctl| {
        placed = Some(take.commit(ctl)?);
        Ok(())
    });
    sync(s);
    if let Some(id) = placed {
        if let Some(index) = s
            .song
            .doc()
            .tracks()
            .get(s.track)
            .and_then(|track| track.clips().iter().position(|clip| clip.id() == id))
        {
            s.select_clip(s.track, index);
        }
        s.pattern_panel.status =
            "MIDI committed · Edit the selected clip in Piano Roll. Undo removes this take.".into();
    } else {
        s.pattern_panel.status = s.notice.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Controller, Score};
    use rune::{Env, Runtime};

    #[test]
    fn mounted_ring_edits_survive_feel_changes_and_commit_only_the_listed_notes()
    -> anyhow::Result<()> {
        let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let path = Controller::create(&folder.path().join("Rhythm.rizz"))?;
        let mut score = Score::load(&path, true)?;
        let track = score.ctl.add_forge_track("Gold Finch")?;
        score.reindex();
        let mut studio = Studio::new(score);
        studio.select_track(
            studio
                .song
                .doc()
                .tracks()
                .iter()
                .position(|t| t.id() == track)
                .unwrap(),
        );
        assert!(sync(&mut studio));
        assert!(!sync(&mut studio));
        let mut rt = Runtime::new(
            studio,
            |s: &Studio, cx: &mut Cx<Studio>| view(s, cx, 760., 300.),
            (760., 300.),
            Env::new(true, 1.),
        );
        rt.frame(0.);
        let initial = rt.state.song.doc().clone();
        let depth = rt.state.song.ctl.undo_stack().undo_len();
        rt.click("wui-pattern-rhythm-preview");
        assert_eq!(
            rt.state
                .pattern_panel
                .preview
                .as_ref()
                .unwrap()
                .notes()
                .len(),
            3
        );
        let revision = rt.state.pattern_model(KEY).unwrap().revision;
        let (x, y) = rt.find("wui-pattern-rhythm-ring").unwrap();
        // Toggle step 2, at three o'clock. Gate changes must not regenerate it.
        rt.pointer_down(x + 68., y);
        rt.pointer_up(x + 68., y);
        rt.frame(0.016);
        assert!(rt.state.pattern_panel.preview.is_none());
        assert!(rt.state.pattern_model(KEY).unwrap().hits[2]);
        rt.click("pattern-increase-4");
        assert_eq!(rt.state.pattern_model(KEY).unwrap().gate_percent, 51);
        rt.click("wui-pattern-rhythm-commit");
        assert!(Arc::ptr_eq(&initial, rt.state.song.doc()));
        rt.click("wui-pattern-rhythm-preview");
        rt.settle_all();
        rt.frame(0.016);
        let scene = rt.elements();
        let events: Vec<_> = (0..4)
            .map(|i| {
                let key = format!("pattern-event-{i}");
                scene
                    .iter()
                    .find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
                    .unwrap()
                    .text
                    .as_deref()
                    .unwrap()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        assert_eq!(
            events,
            [
                "0 293 48 116",
                "960 293 48 96",
                "1536 195 48 96",
                "2880 293 48 96"
            ]
        );
        let expected = rt
            .state
            .pattern_panel
            .preview
            .as_ref()
            .unwrap()
            .notes()
            .to_vec();
        patterns::dispatch_pattern(
            &mut rt.state,
            PatternAction::Commit {
                pattern: KEY.into(),
                revision,
            },
        );
        assert!(Arc::ptr_eq(&initial, rt.state.song.doc()));
        rt.click("wui-pattern-rhythm-commit");
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth + 1);
        let clip = &rt.state.song.doc().track(track).unwrap().clips()[rt.state.clip];
        assert_eq!(Controller::midi_grid(clip)?.notes, expected);
        assert!(rt.state.pattern_panel.preview.is_none());
        rt.click("wui-pattern-rhythm-preview");
        assert!(rt.state.pattern_panel.preview.is_some());
        assert!(rt.state.song.ctl.undo()?);
        assert!(sync(&mut rt.state));
        assert!(rt.state.pattern_panel.preview.is_none());
        assert!(Arc::ptr_eq(&initial, rt.state.song.doc()));
        Ok(())
    }

    #[test]
    fn track_change_rejects_old_ring_and_commit_even_before_poll() -> anyhow::Result<()> {
        let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let path = Controller::create(&folder.path().join("Targets.rizz"))?;
        let mut score = Score::load(&path, true)?;
        score.ctl.add_forge_track("Gold Finch")?;
        score.reindex();
        let mut s = Studio::new(score);
        s.select_track(s.song.doc().tracks().len() - 1);
        assert_ne!(s.track, 0);
        sync(&mut s);
        let before = s.song.doc().clone();
        let rev = s.pattern_model(KEY).unwrap().revision;
        patterns::dispatch_pattern(
            &mut s,
            PatternAction::Preview {
                pattern: KEY.into(),
                revision: rev,
            },
        );
        assert!(s.pattern_panel.preview.is_some());
        let revision = s.pattern_model(KEY).unwrap().revision;
        s.select_track(0);
        let stale = PatternAction::Commit {
            pattern: KEY.into(),
            revision,
        };
        patterns::dispatch_pattern(&mut s, stale.clone());
        assert!(Arc::ptr_eq(&before, s.song.doc()));
        assert!(sync(&mut s));
        assert!(s.pattern_panel.preview.is_none());
        patterns::dispatch_pattern(&mut s, stale);
        patterns::dispatch_pattern(
            &mut s,
            PatternAction::ToggleHit {
                pattern: KEY.into(),
                step: 0,
                revision,
            },
        );
        assert!(s.pattern_model(KEY).unwrap().hits[0]);
        assert!(Arc::ptr_eq(&before, s.song.doc()));
        Ok(())
    }
}
