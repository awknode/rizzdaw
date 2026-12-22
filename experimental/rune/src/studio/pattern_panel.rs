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
const EMPTY: &str = "No hits · Click the ring or Reset to enable Preview and Commit.";
const PREVIEW_FIRST: &str = "Preview first";
const NO_HITS: &str = "Enable a step";
const NO_TARGET: &str = "Select a track";

type Block = (&'static str, String);

#[derive(Default)]
pub(crate) struct State {
    ui: PatternUi,
    model: Option<PatternModel>,
    document: Weak<Document>,
    revision: u64,
    target: Option<TrackId>,
    preview: Option<Take>,
    status: String,
    // Temporary write blockers must not replace the timing summary of the
    // displayed take. UIW43 has room for a short reason beside Preview.
    block_detail: Option<String>,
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

/// Unlike UIW10's generator rotation, these operations move the actual edited
/// steps. Swing and downbeat accent stay on the grid; pitch follows each step.
#[derive(Clone, Copy)]
enum Transform {
    Earlier,
    Later,
    Reverse,
    Clear,
    Reset,
}

impl Transform {
    fn enabled(self, model: &PatternModel) -> bool {
        match self {
            Self::Reset => true,
            Self::Clear => model.hits.contains(&true),
            _ => model.hits.len() > 1 && model.hits.contains(&true),
        }
    }

    fn reorder<T>(self, lane: &mut [T]) {
        match self {
            Self::Earlier => lane.rotate_left(1),
            Self::Later => lane.rotate_right(1),
            Self::Reverse => lane.reverse(),
            Self::Clear | Self::Reset => {}
        }
    }

    fn apply(self, s: &mut Studio, revision: u64) {
        if sync_destination(s) {
            return;
        }
        let state = &mut s.pattern_panel;
        let Some(model) = &mut state.model else {
            return;
        };
        if revision != model.revision || !self.enabled(model) {
            return;
        }
        let mut hits = model.hits.clone();
        let mut arp = model.arp.clone();
        match self {
            Self::Clear => {
                hits.fill(false);
                arp.clear();
            }
            Self::Reset => {
                hits = match rhythm(model).hit_mask() {
                    Ok(generated) => generated,
                    Err(e) => {
                        state.status = e.to_string();
                        return;
                    }
                };
                arp.clear();
            }
            _ => {
                self.reorder(&mut hits);
                if !arp.is_empty() {
                    // UIW10 permits a short lane: omitted steps use the base note.
                    arp.resize(hits.len(), None);
                    self.reorder(&mut arp);
                }
            }
        }
        if hits == model.hits && arp == model.arp {
            return;
        }
        model.hits = hits;
        model.arp = arp;
        state.changed();
    }
}

impl State {
    fn set_block(&mut self, blocked: Option<Block>) -> bool {
        let Some(model) = &mut self.model else {
            return false;
        };
        let reason = blocked.as_ref().map(|(reason, _)| *reason);
        let detail = blocked.map(|(_, detail)| detail);
        if model.commit_block_reason.as_deref() == reason && self.block_detail == detail {
            return false;
        }
        model.commit_block_reason = reason.map(str::to_owned);
        self.block_detail = detail;
        model.revision += 1;
        true
    }

    fn invalidate_take(&mut self) {
        self.preview = None;
        self.block_detail = None;
        if let Some(model) = &mut self.model {
            model.revision += 1;
            model.commit_block_reason = Some(
                if self.target.is_none() {
                    NO_TARGET
                } else if !model.hits.contains(&true) {
                    NO_HITS
                } else {
                    PREVIEW_FIRST
                }
                .into(),
            );
        }
    }

    fn changed(&mut self) {
        self.invalidate_take();
        if let Some(model) = &self.model {
            self.status = if model.hits.contains(&true) {
                "Draft changed · Preview to check MIDI timing before committing."
            } else {
                EMPTY
            }
            .into();
        }
    }
}

/// The visible poll also observes temporary guards (e.g. exact entry) that
/// don't change the document. Only changing destination discards the take.
pub(crate) fn sync(s: &mut Studio) -> bool {
    sync_destination(s) || refresh_block(s)
}

fn sync_destination(s: &mut Studio) -> bool {
    if current(s) {
        return false;
    }
    let target = selected(s);
    let state = &mut s.pattern_panel;
    state.target = target;
    state.document = Arc::downgrade(s.song.doc());
    state.revision = s.song.ctl.document_revision();
    state.status = if target.is_none() {
        "Select a destination track."
    } else if state.model.is_some() {
        "Project or track changed · Preview again before committing."
    } else {
        "Click the ring to toggle hits. Changing steps, pulses or rotation rebuilds the ring."
    }
    .into();
    if state.model.is_none() {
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
            commit_block_reason: Some(PREVIEW_FIRST.into()),
            revision: 0,
        };
        match rhythm(&model).hit_mask() {
            Ok(mask) => model.hits = mask,
            Err(e) => state.status = e.to_string(),
        }
        state.model = Some(model);
    }
    state.invalidate_take();
    true
}

// The very same admission runs for the visible projection and again at
// submission. Never store a Forge binding in UI state or infer permission
// from draft dirtiness: a verified dirty patch can survive the MIDI edit.
fn admit(s: &Studio) -> Result<impl FnOnce(&mut Studio) -> bool + use<>, Block> {
    if s.lost {
        return Err(("Restore audio", "Restore audio before committing.".into()));
    }
    if s.record.active() || s.midiin.active() {
        return Err((
            "Finish recording",
            "Finish recording before committing.".into(),
        ));
    }
    if s.automation.active() {
        return Err((
            "Finish automation",
            "Finish or discard the automation pass first.".into(),
        ));
    }
    let binding = crate::forge::prepare_pattern(s).map_err(|detail| {
        let short = if s.song.ctl.forge_edit_active() {
            "Forge printing"
        } else if let Some((reason, _)) = detail.split_once(" · ") {
            reason
        } else {
            "Finish Forge edit"
        };
        (short, detail.to_owned())
    })?;
    s.song
        .ctl
        .ensure_midi_batch_ready()
        .map_err(|e| ("Finish pending edits", e.to_string()))?;
    Ok(move |s: &mut Studio| binding.is_none_or(|binding| binding.finish(s)))
}

fn refresh_block(s: &mut Studio) -> bool {
    if s.pattern_panel.preview.is_none() {
        return false;
    }
    let blocked = admit(s).err();
    s.pattern_panel.set_block(blocked)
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
        if sync_destination(self) {
            return;
        }
        let state = &mut self.pattern_panel;
        let Some(model) = &mut state.model else {
            return;
        };
        if !model.hits.contains(&true)
            && matches!(&intent, PreviewPattern { .. } | CommitPattern { .. })
        {
            state.status = EMPTY.into();
            return;
        }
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
                let Some(target) = state.target else {
                    state.status = "Select a destination track.".into();
                    return;
                };
                match rhythm(model).preview_append(&self.song.ctl, target, &model.hits, &model.arp)
                {
                    Ok(take) => {
                        state.status = format!(
                            "{} notes · MIDI preview starts at bar {}.",
                            take.notes().len(),
                            take.start() / TICKS_PER_BAR + 1
                        );
                        state.preview = Some(take);
                    }
                    // A pending gesture can temporarily refuse a new preview.
                    // Keep the exact prior take if its inputs are unchanged.
                    Err(e) if state.preview.is_none() => state.status = e.to_string(),
                    Err(_) => {}
                }
                refresh_block(self);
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
        if rebuild {
            match rhythm(model).hit_mask() {
                Ok(mask) => model.hits = mask,
                Err(e) => {
                    model.hits.clear();
                    state.changed();
                    state.status = e.to_string();
                    return;
                }
            }
        }
        state.changed();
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
        .child(patterns::view(s, cx, t, model).w(396.).absolute(16., 32.));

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
                    .on_press(move |s: &mut Studio| {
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
    let mut edits = el()
        .key("pattern-transforms")
        .role("group")
        .label("Edit current rhythm")
        .size(width, 60.)
        .fill(t.panel)
        .radius(t.panel_radius)
        .child(
            text("Edit hits  ·  Earlier / Later wrap by one step")
                .font(LABEL)
                .color(t.text)
                .absolute(10., 6.),
        );
    for (key, title, left, size, action) in [
        ("pattern-earlier", "Earlier", 8., 56., Transform::Earlier),
        ("pattern-later", "Later", 68., 48., Transform::Later),
        ("pattern-reverse", "Reverse", 120., 66., Transform::Reverse),
        ("pattern-clear", "Clear", 204., 52., Transform::Clear),
        ("pattern-reset", "Reset", 260., 56., Transform::Reset),
    ] {
        let enabled = action.enabled(model);
        edits = edits.child(
            el().key(key)
                .role("button")
                .label(title)
                .focusable(true)
                .size(size, 26.)
                .radius(t.control_radius)
                .fill(t.raised)
                .hover_fill(t.stroke)
                .center()
                .child(
                    text(title)
                        .font(LABEL)
                        .color(if enabled { t.accent } else { t.secondary }),
                )
                .on_press(move |s: &mut Studio| action.apply(s, revision))
                .disabled(!enabled)
                .absolute(left, 27.),
        );
    }
    panel = panel.child(edits.absolute(x, 10.));
    let mut events = el()
        .key("pattern-events")
        .role("group")
        .label("MIDI event preview")
        .disabled(count == 0)
        .size(width, h - 120.)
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
                .absolute(12., 34.),
        );
    if let Some(take) = &state.preview {
        events = events.child(
            text("Start tick   Length    Key    Velocity")
                .font(NUMBER)
                .color(t.secondary)
                .absolute(12., 56.),
        );
        let mut rows = col()
            .size(width - 24., h - 206.)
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
        events = events.child(rows.absolute(12., 78.));
    } else if count == 0 {
        events = events
            .child(
                text("Empty ring · Preview and Commit unavailable")
                    .key("pattern-empty")
                    .font(LABEL)
                    .color(t.secondary)
                    .absolute(12., 74.),
            )
            .child(
                text("Click a step or Reset to the generated rhythm.")
                    .font(CAPTION)
                    .color(t.text)
                    .absolute(12., 98.),
            );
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
    panel.child(events.absolute(x, 78.)).child(
        text(state.block_detail.as_ref().unwrap_or(&state.status).clone())
            .key("pattern-status")
            .font(LABEL)
            .color(t.text)
            .size(w - 32., 22.)
            .truncate()
            .absolute(16., h - 28.),
    )
}

fn commit(s: &mut Studio) {
    let state = &mut s.pattern_panel;
    if state.preview.is_none() {
        state.status = "Preview the current ring before committing.".into();
        return;
    }
    // Admission precedes consumption: finishing an active Forge gesture can
    // leave this exact take valid for retry, with no extra history entry.
    let finish = match admit(s) {
        Ok(finish) => finish,
        Err(blocked) => {
            s.pattern_panel.set_block(Some(blocked));
            return;
        }
    };
    let Some(take) = s.pattern_panel.preview.take() else {
        return;
    };
    let mut placed = None;
    s.run(|ctl| {
        placed = Some(take.commit(ctl)?);
        Ok(())
    });
    if !sync_destination(s) {
        // Even a refused controller write consumes Take::commit's input.
        s.pattern_panel.invalidate_take();
    }
    if let Some(id) = placed {
        let kept_editor = finish(s);
        if let Some(index) = s
            .song
            .doc()
            .tracks()
            .get(s.track)
            .and_then(|track| track.clips().iter().position(|clip| clip.id() == id))
        {
            s.select_clip(s.track, index);
        }
        s.pattern_panel.status = if kept_editor {
            "MIDI committed · Edit the selected clip in Piano Roll. Undo removes this take."
        } else {
            "MIDI committed · Forge source changed. Review the draft before editing further."
        }
        .into();
    } else {
        s.pattern_panel.status = s.notice.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Controller, Score};
    use rune::{Env, Runtime};

    fn mounted(folder: &rizzdaw_cli::Staging) -> anyhow::Result<(Runtime<Studio>, TrackId)> {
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
        Ok((rt, track))
    }

    fn blocked(rt: &mut Runtime<Studio>, expected: &str) {
        rt.frame(0.016);
        rt.settle_all();
        let scene = rt.elements();
        let find = |key: &str| {
            scene
                .iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        };
        assert!(find("wui-pattern-rhythm-commit").is_none());
        let note = find("wui-pattern-rhythm-commit-blocked").unwrap();
        assert!(!note.focusable);
        let reason = find("wui-pattern-rhythm-commit-block-reason").unwrap();
        assert_eq!(
            reason.text.as_deref().unwrap(),
            format!("Commit — unavailable: {expected}")
        );
        let preview = find("wui-pattern-rhythm-preview").unwrap();
        assert!(preview.focusable && !preview.disabled);
        for e in [note, reason] {
            let [x, y, w, h] = e.rect;
            assert!(x >= preview.rect[0] + preview.rect[2]);
            assert!(
                x + w <= find("pattern-events").unwrap().rect[0],
                "{:?}",
                e.rect
            );
            assert!(y + h <= find("pattern-status").unwrap().rect[1]);
        }
        let revision = rt.state.pattern_model(KEY).unwrap().revision;
        let seq = rt.state.pattern_ui().gesture_seq;
        assert!(
            patterns::reduce(
                &mut rt.state,
                PatternAction::Commit {
                    pattern: KEY.into(),
                    revision
                }
            )
            .is_empty()
        );
        assert_eq!(rt.state.pattern_ui().gesture_seq, seq);
    }

    #[test]
    fn uiw43_busy_poll_preserves_take_and_rejects_pre_block_commit() -> anyhow::Result<()> {
        let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let (mut rt, track) = mounted(&folder)?;
        blocked(&mut rt, PREVIEW_FIRST);
        rt.click("wui-pattern-rhythm-preview");
        let before = rt.state.song.doc().clone();
        let expected = rt
            .state
            .pattern_panel
            .preview
            .as_ref()
            .unwrap()
            .notes()
            .to_vec();
        let revision = rt.state.pattern_model(KEY).unwrap().revision;
        rt.update(|s, _| {
            s.song.ctl.begin_gesture("Controller edit");
            assert!(sync(s));
            assert!(!sync(s));
        });
        blocked(&mut rt, "Finish pending edits");
        // Re-preview can itself be refused by the controller. It must not
        // consume the previously displayed take on an unchanged snapshot.
        rt.click("wui-pattern-rhythm-preview");
        assert_eq!(
            rt.state.pattern_panel.preview.as_ref().unwrap().notes(),
            expected
        );
        rt.update(|s, _| {
            s.song.ctl.end_gesture();
            assert!(sync(s));
            patterns::dispatch_pattern(
                s,
                PatternAction::Commit {
                    pattern: KEY.into(),
                    revision,
                },
            );
        });
        assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
        rt.frame(0.016);
        rt.click("wui-pattern-rhythm-commit");
        let clip = &rt.state.song.doc().track(track).unwrap().clips()[rt.state.clip];
        assert_eq!(Controller::midi_grid(clip)?.notes, expected);
        blocked(&mut rt, PREVIEW_FIRST);
        Ok(())
    }

    #[test]
    fn uiw43_dirty_forge_allows_verified_take_but_conflict_only_lists_midi() -> anyhow::Result<()> {
        let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let (mut rt, track) = mounted(&folder)?;
        rt.update(|s, _| {
            crate::forge::open_first_editor(s);
            crate::forge::stop_audition(s);
            assert!(crate::forge::select_for_editor(s, track, "Ballast"));
            assert!(crate::forge::pending(s));
        });
        rt.click("wui-pattern-rhythm-preview");
        assert!(
            rt.state
                .pattern_model(KEY)
                .unwrap()
                .commit_block_reason
                .is_none()
        );
        rt.click("wui-pattern-rhythm-commit");
        assert!(crate::forge::pending(&rt.state));
        rt.state.song.ctl.assign_live_preset(track, "Ballast")?;
        rt.update(|s, _| assert!(sync(s)));
        rt.frame(0.016);
        let changed = rt.state.song.doc().clone();
        rt.click("wui-pattern-rhythm-preview");
        blocked(&mut rt, "Forge source changed");
        assert!(rt.find("pattern-event-0").is_some());
        rt.update(|_, tx| tx.focus("wui-pattern-rhythm-preview", true));
        rt.frame(0.016);
        let rev = rt.state.pattern_model(KEY).unwrap().revision;
        let enter = rune::KeyEvent::from(rune::Key::Enter);
        rt.key(enter.clone());
        rt.key_up(enter);
        blocked(&mut rt, "Forge source changed");
        assert!(rt.state.pattern_model(KEY).unwrap().revision > rev);
        assert!(Arc::ptr_eq(&changed, rt.state.song.doc()));
        assert!(crate::forge::pending(&rt.state));
        Ok(())
    }

    #[test]
    fn edited_phase_wraps_with_pitch_but_accent_and_swing_follow_destination() -> anyhow::Result<()>
    {
        let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let (mut rt, track) = mounted(&folder)?;
        let before = rt.state.song.doc().clone();
        let depth = rt.state.song.ctl.undo_stack().undo_len();
        // Add a pitched pickup outside the generator's three hits.
        rt.update(|s, _| {
            let revision = s.pattern_model(KEY).unwrap().revision;
            patterns::dispatch_pattern(
                s,
                PatternAction::ToggleHit {
                    pattern: KEY.into(),
                    step: 7,
                    revision,
                },
            );
            let revision = s.pattern_model(KEY).unwrap().revision;
            patterns::dispatch_pattern(
                s,
                PatternAction::SetArp {
                    pattern: KEY.into(),
                    step: 7,
                    offset: Some(7),
                    revision,
                },
            );
        });
        rt.frame(0.016);
        rt.click("wui-pattern-rhythm-preview");
        let old = rt.state.pattern_model(KEY).unwrap().revision;
        assert_eq!(
            rt.state.pattern_panel.preview.as_ref().unwrap().notes()[3].start,
            3456
        );
        rt.click("pattern-earlier");
        assert!(rt.state.pattern_panel.preview.is_none());
        let shifted = rt.state.pattern_model(KEY).unwrap();
        assert_eq!(
            shifted.hits,
            [false, false, true, false, false, true, true, true]
        );
        assert_eq!(shifted.arp[6], Some(7));
        rt.click("pattern-later");
        rt.click("pattern-later");
        rt.click("wui-pattern-rhythm-preview");
        let take = rt.state.pattern_panel.preview.as_ref().unwrap();
        assert_eq!(
            take.notes()
                .iter()
                .map(|n| (n.start, n.duration, n.key, n.velocity))
                .collect::<Vec<_>>(),
            [
                (0, 288, 55, 116),
                (576, 192, 48, 96),
                (1920, 288, 48, 96),
                (3456, 192, 48, 96)
            ]
        );
        let expected = take.notes().to_vec();
        // Neither a stale transform nor an earlier Commit may consume this take.
        Transform::Clear.apply(&mut rt.state, old);
        patterns::dispatch_pattern(
            &mut rt.state,
            PatternAction::Commit {
                pattern: KEY.into(),
                revision: old,
            },
        );
        assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
        assert_eq!(
            rt.state.pattern_panel.preview.as_ref().unwrap().notes(),
            expected
        );
        rt.click("wui-pattern-rhythm-commit");
        let clip = &rt.state.song.doc().track(track).unwrap().clips()[rt.state.clip];
        assert_eq!(Controller::midi_grid(clip)?.notes, expected);
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth + 1);
        assert!(rt.state.song.ctl.undo()?);
        assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
        Ok(())
    }

    #[test]
    fn reverse_clear_and_reset_keep_the_empty_ring_recoverable() -> anyhow::Result<()> {
        let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let (mut rt, _) = mounted(&folder)?;
        let before = rt.state.song.doc().clone();
        rt.click("pattern-increase-4");
        rt.click("pattern-reverse");
        assert_eq!(
            rt.state.pattern_model(KEY).unwrap().hits,
            [false, true, false, false, true, false, false, true]
        );
        rt.click("wui-pattern-rhythm-preview");
        assert!(rt.state.pattern_panel.preview.is_some());
        rt.click("pattern-clear");
        rt.settle_all();
        rt.frame(0.016);
        let scene = rt.elements();
        for key in [
            "pattern-earlier",
            "pattern-later",
            "pattern-reverse",
            "pattern-clear",
            "pattern-reset",
        ] {
            let button = scene
                .iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                .unwrap();
            assert_eq!(button.disabled, key != "pattern-reset");
            let [x, y, w, h] = button.rect;
            assert!(x >= 420. && x + w <= 746. && y >= 10. && y + h <= 70.);
        }
        assert!(
            scene
                .iter()
                .any(|e| !e.exiting && e.key.as_deref() == Some("pattern-empty"))
        );
        assert!(
            scene
                .iter()
                .any(|e| !e.exiting && e.key.as_deref() == Some("pattern-events") && e.disabled)
        );
        rt.click("wui-pattern-rhythm-preview");
        blocked(&mut rt, NO_HITS);
        assert!(rt.state.pattern_panel.preview.is_none());
        assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
        rt.click("pattern-reset");
        let model = rt.state.pattern_model(KEY).unwrap();
        assert_eq!(
            model.hits,
            [true, false, false, true, false, false, true, false]
        );
        assert_eq!((model.rotation, model.gate_percent), (1, 51));
        assert!(rt.state.pattern_panel.preview.is_none());
        Ok(())
    }

    #[test]
    fn mounted_ring_edits_survive_feel_changes_and_commit_only_the_listed_notes()
    -> anyhow::Result<()> {
        let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let (mut rt, track) = mounted(&folder)?;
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
        blocked(&mut rt, PREVIEW_FIRST);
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
