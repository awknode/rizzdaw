//! UIW29b. Index recorded lanes once on request. The browser replaces the
//! graph while open so typing, scrolling and clicking cannot edit points.
use super::*;
use crate::design::CAPTION;
use crate::workspace_ui::automation_list::{
    self as list, AutomationLane, AutomationListAction as Action, AutomationListHost,
    AutomationListIntent, AutomationListModel, AutomationListUi,
};
use rizz_core::ProjectId;
use rune::{Key, ScrollSpec, col, text_input};
use std::{collections::HashMap, sync::Weak};

const KEY: &str = "auto-nav";
const SEARCH: &str = "auto-nav-search";
const OPEN: &str = "auto-nav-open";

#[derive(Default)]
pub(super) struct State {
    ui: AutomationListUi,
    catalog: Option<Box<Catalog>>,
    generation: u64,
}

impl State {
    pub(super) fn dismiss(&mut self) {
        if self.catalog.take().is_some() {
            self.ui = AutomationListUi::default();
        }
    }
}

#[derive(Clone, Copy)]
struct Destination {
    control: GraphControl,
    parameter_index: usize,
    first: i64,
}

struct Catalog {
    session: ProjectId,
    doc: Weak<Document>,
    revision: u64,
    origin: (usize, bool, Option<MixAutomationLane>, Option<Control>),
    model: AutomationListModel,
    targets: HashMap<String, Destination>,
    rows: Arc<Vec<(String, String)>>,
}

fn origin(s: &Studio) -> (usize, bool, Option<MixAutomationLane>, Option<Control>) {
    (
        s.track,
        s.automation.master,
        s.automation.mixer,
        s.automation.selected,
    )
}

fn available(s: &Studio) -> bool {
    let state = &s.automation;
    !s.lost
        && !state.active()
        && !state.rack
        && state.range.is_none()
        && state.drag.is_none()
        && s.automation_visible()
}

impl Catalog {
    fn current(&self, s: &Studio) -> bool {
        available(s)
            && self.session == s.session_id
            && self.revision == s.song.ctl.document_revision()
            && self.doc.as_ptr() == Arc::as_ptr(s.song.doc())
            && self.origin == origin(s)
    }

    fn add(
        &mut self,
        lane_id: String,
        track: &str,
        device: Option<String>,
        parameter: &str,
        dest: Destination,
    ) {
        self.targets.insert(lane_id.clone(), dest);
        // This surface only offers reveal. No independent lane bypass or
        // selected time range is exposed by the graph's selection state.
        self.model.lanes.push(AutomationLane {
            lane_id,
            track: track.into(),
            device,
            parameter: parameter.into(),
            readable: true,
            writable: false,
            bypassable: false,
            bypassed: false,
            has_data: true,
            selected_range: None,
        });
    }

    fn build(s: &Studio, generation: u64) -> Self {
        let doc = s.song.doc();
        let revision = s.song.ctl.document_revision();
        let mut out = Self {
            session: s.session_id,
            doc: Arc::downgrade(doc),
            revision,
            origin: origin(s),
            model: AutomationListModel {
                key: KEY.into(),
                revision: generation,
                lanes: Vec::new(),
            },
            targets: HashMap::new(),
            rows: Arc::default(),
        };
        // Master envelopes live on a carrier track. Match by device identity
        // against the actual chain, never by carrier, label or slot number.
        let mut recorded = HashMap::new();
        for track in doc.tracks() {
            if let Ok(bank) = Lanes::read(track) {
                for lane in bank.lanes {
                    if let Parameter::Builtin { kind, key } = lane.parameter
                        && let Some(point) = lane.points.first()
                    {
                        recorded
                            .entry(lane.device)
                            .or_insert_with(HashMap::new)
                            .insert(key, (track.id(), kind, point.tick));
                    }
                }
            }
            let Ok(patch) = rizz_engine::mix::v2::Patch::read(track) else {
                continue;
            };
            if (patch.volume.is_empty() && patch.pan.is_empty() && patch.cutoff.is_empty())
                || !matches!(s.song.ctl.track_locked(track.id()), Ok(false))
            {
                continue;
            }
            for (index, (lane, label, points)) in [
                (
                    MixAutomationLane::Volume,
                    "Mixer / Volume offset",
                    patch.volume,
                ),
                (MixAutomationLane::Pan, "Mixer / Pan offset", patch.pan),
                (
                    MixAutomationLane::Filter,
                    "Mixer / Low-pass cutoff",
                    patch.cutoff,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let Some(point) = points.first() else {
                    continue;
                };
                let control = mix::Control {
                    track: track.id(),
                    lane,
                    revision,
                };
                out.add(
                    format!("mix-{}-{lane:?}", track.id()),
                    track.name(),
                    None,
                    label,
                    Destination {
                        control: GraphControl::Mix(control),
                        parameter_index: index,
                        first: point.tick,
                    },
                );
            }
        }
        let chains = doc
            .tracks()
            .iter()
            .map(|track| {
                (
                    DeviceTarget::Track(track.id()),
                    track.name(),
                    track.devices(),
                )
            })
            .chain(std::iter::once((
                DeviceTarget::Master,
                "Master output",
                doc.master().devices(),
            )));
        for (target, name, slots) in chains {
            let mut index = 0;
            for (slot_index, slot) in slots.iter().enumerate() {
                let DeviceKind::Builtin(kind) = slot.kind() else {
                    continue;
                };
                for desc in rizz_dsp::builtin_params(*kind)
                    .iter()
                    .filter(|d| !d.is_discrete() && d.key != "bpm")
                {
                    let parameter_index = index;
                    index += 1;
                    let Some(&(owner, saved_kind, first)) =
                        recorded.get(&slot.id()).and_then(|d| d.get(desc.key))
                    else {
                        continue;
                    };
                    if *kind != saved_kind
                        || matches!(target, DeviceTarget::Track(id) if id != owner)
                    {
                        continue;
                    }
                    let control = Control {
                        target,
                        device: slot.id(),
                        desc,
                    };
                    out.add(
                        format!("fx-{}-{}", slot.id(), desc.key),
                        name,
                        Some(format!("{:02} {}", slot_index + 1, kind.label())),
                        desc.name,
                        Destination {
                            control: GraphControl::Fx(control),
                            parameter_index,
                            first,
                        },
                    );
                }
            }
        }
        out.filter("");
        out
    }

    fn filter(&mut self, query: &str) {
        self.rows = Arc::new(
            list::matches(&self.model, query)
                .into_iter()
                .map(|lane| {
                    let label = match &lane.device {
                        Some(device) => format!("{} / {device} / {}", lane.track, lane.parameter),
                        None => format!("{} / {}", lane.track, lane.parameter),
                    };
                    (lane.lane_id.clone(), label)
                })
                .collect(),
        );
    }
}

fn open(s: &mut Studio, tx: &mut Tx) {
    if !available(s) {
        return;
    }
    let generation = s.automation.navigator.generation.wrapping_add(1);
    let catalog = Catalog::build(s, generation);
    let state = &mut s.automation.navigator;
    state.dismiss();
    state.generation = generation;
    state.ui.cursor = (!catalog.rows.is_empty()).then_some(0);
    state.ui.cursor_lane = catalog.rows.first().map(|row| row.0.clone());
    state.catalog = Some(Box::new(catalog));
    tx.focus(SEARCH, false);
    tx.instant();
}

fn close(s: &mut Studio, tx: &mut Tx) {
    s.automation.navigator.dismiss();
    tx.focus(OPEN, false);
    tx.instant();
}

/// The Studio root previews Escape before text input or workspace dismissal.
pub(crate) fn escape(s: &mut Studio, tx: &mut Tx) -> bool {
    let state = &s.automation.navigator;
    if !state.catalog.as_ref().is_some_and(|c| c.current(s)) || !tx.focus_within(KEY) {
        return false;
    }
    if state.ui.search_edit.text.is_empty() {
        close(s, tx);
    } else {
        dispatch(s, tx, Action::ClearSearch { list: KEY.into() });
        tx.focus(SEARCH, false);
    }
    true
}

fn reveal(s: &mut Studio, tx: &mut Tx, dest: Destination) {
    let (track, master, selected, mixer) = match dest.control {
        GraphControl::Mix(c) => (Some(c.track), false, None, Some(c.lane)),
        GraphControl::Fx(c) => {
            // Reuse the editor's ownership/metadata checks before changing
            // selection. Calling this for every row would reparse every lane.
            if !s
                .song
                .ctl
                .automation_lane(c.target, c.device, c.desc.key)
                .is_ok_and(|l| !l.points.is_empty())
            {
                s.notice = "This effect lane cannot be opened in the graph.".into();
                return;
            }
            match c.target {
                DeviceTarget::Master => (None, true, Some(c), None),
                DeviceTarget::Track(id) => (Some(id), false, Some(c), None),
            }
        }
    };
    let mut index = s.track;
    if let Some(id) = track {
        let Some(i) = s.song.doc().tracks().iter().position(|t| t.id() == id) else {
            return;
        };
        index = i;
    }
    let same = origin(s) == (index, master, mixer, selected);
    if index != s.track {
        s.select_track(index);
    }
    let state = &mut s.automation;
    state.navigator.dismiss();
    state.master = master;
    state.mixer = mixer;
    state.selected = selected;
    if !same {
        state.tick = None;
    }
    let span = (16 * PPQ) >> state.zoom;
    let tick = state.tick.unwrap_or(dest.first);
    if tick < state.start || tick > state.start.saturating_add(span) {
        state.start = tick.saturating_sub(span / 4).max(0);
    }
    let key = format!("auto-param-{}", dest.parameter_index);
    tx.focus(key.clone(), false);
    tx.scroll_into_view(key);
    tx.instant();
}

struct Host<'a>(&'a mut Studio, &'a mut Tx);

impl AutomationListHost for Host<'_> {
    fn automation_list_ui(&self) -> &AutomationListUi {
        &self.0.automation.navigator.ui
    }
    fn automation_list_ui_mut(&mut self) -> &mut AutomationListUi {
        &mut self.0.automation.navigator.ui
    }
    fn automation_list_model(&self, key: &str) -> Option<&AutomationListModel> {
        let c = self.0.automation.navigator.catalog.as_ref()?;
        (key == KEY && c.current(self.0)).then_some(&c.model)
    }
    fn emit_automation_list(&mut self, intent: AutomationListIntent) {
        let AutomationListIntent::Reveal { lane, .. } = intent;
        let Some(c) = &self.0.automation.navigator.catalog else {
            return;
        };
        if let Some(&dest) = c.targets.get(&lane) {
            reveal(self.0, self.1, dest);
        }
    }
}

fn dispatch(s: &mut Studio, tx: &mut Tx, action: Action) {
    let filter = matches!(
        action,
        Action::ClearSearch { .. } | Action::SearchChanged { .. }
    );
    list::dispatch_automation_list(&mut Host(s, tx), action);
    let state = &mut s.automation.navigator;
    if filter && let Some(c) = &mut state.catalog {
        c.filter(&state.ui.search_edit.text);
        // The reducer retains the matching lane by identity. Fall back to
        // the first result only when the previous lane left the result set.
        if state.ui.cursor.is_none() {
            state.ui.cursor = (!c.rows.is_empty()).then_some(0);
            state.ui.cursor_lane = c.rows.first().map(|row| row.0.clone());
            tx.scroll_to_y("auto-nav-scroll", 0.);
        }
    }
    tx.instant();
}

pub(super) fn trigger(s: &Studio, p: &Palette) -> El {
    p.control(OPEN, "Find lanes", 86., false, |_| {})
        .on_press(open)
        .press_on_return()
        .disabled(!available(s))
        .help("Search recorded Mixer and built-in effect automation across tracks and master.")
}

fn row_key(lane: &str) -> String {
    format!("auto-nav-row-{lane}")
}

pub(super) fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> Option<El> {
    let state = &s.automation.navigator;
    let catalog = state.catalog.as_ref().filter(|c| c.current(s))?;
    let revision = catalog.model.revision;
    let u = p.scale;
    let width = (w - 32. * u).max(1.);
    let cursor = state.ui.cursor;
    let matches = catalog.rows.len();
    let (accent, ink, grid) = (p.accent, p.ink, p.grid);
    let search = text_input(&state.ui.search_edit, CAPTION)
        .key(SEARCH)
        .label("Search recorded automation by track, device or parameter")
        .single_line()
        .size((width - 94. * u).max(1.), 30. * u)
        .fill(p.grid)
        .color(p.ink)
        .focus_ring(2., 1., accent)
        .on_edit(|s: &mut Studio| &mut s.automation.navigator.ui.search_edit)
        .on_input_change(|s: &mut Studio, tx| {
            dispatch(s, tx, Action::SearchChanged { list: KEY.into() })
        })
        .on_input_key(move |s: &mut Studio, event, tx| {
            let action = match event.key {
                Key::Up | Key::Down => Action::CursorKey {
                    list: KEY.into(),
                    dir: if event.key == Key::Up { -1 } else { 1 },
                    revision,
                },
                Key::Enter => Action::Confirm {
                    list: KEY.into(),
                    revision,
                },
                Key::Escape => return super::navigator_escape(s, tx),
                _ => return false,
            };
            dispatch(s, tx, action);
            true
        });
    let hint = format!(
        "{matches} lanes   ·   Mixer and built-in FX   ·   ↑ ↓ browse   ·   Enter reveal   ·   Esc clear / close"
    );
    let mut panel = el()
        .key(KEY)
        .size(w, h)
        .role("group")
        .label("Recorded automation lanes")
        .fill(p.bg)
        .child(search.absolute(16. * u, 12. * u))
        .child(
            p.control("auto-nav-close", "Close", 84., false, |_| {})
                .on_press(close)
                .on_escape(close)
                .press_on_return()
                .absolute(w - 100. * u, 13. * u),
        )
        .child(
            p.label(hint, 13., 550., p.dim)
                .w(width)
                .truncate_fade()
                .absolute(16. * u, 51. * u),
        );
    if matches == 0 {
        let message = if catalog.model.lanes.is_empty() {
            "No recorded Mixer or built-in FX lanes available."
        } else {
            "No automation lanes match."
        };
        return Some(
            panel.child(
                p.label(message, 14., 600., ink)
                    .key("auto-nav-empty")
                    .absolute(16. * u, 84. * u),
            ),
        );
    }
    let keys = catalog.rows.clone();
    let rows = keys.clone();
    let selected = cursor.and_then(|i| rows.get(i)).map(|(id, _)| row_key(id));
    let height = 32. * u;
    let list = col()
        .key("auto-nav-rows")
        .w(width)
        .growth(rune::GrowthSpec::default())
        .virtual_rows(
            matches,
            height,
            move |_: &Studio, i| row_key(&keys[i].0).into(),
            move |_: &Studio, i| {
                let (id, label) = &rows[i];
                let lane = id.clone();
                let current = cursor == Some(i);
                el().key(row_key(id))
                    .role("button")
                    .label(format!("Reveal {label}"))
                    .size(width, height)
                    .focusable(false)
                    .focus_selected(current)
                    .fill(if current {
                        accent.alpha(0.18)
                    } else {
                        grid.alpha(0.3)
                    })
                    .hover_fill(accent.alpha(0.1))
                    .child(
                        rune::text(label.clone())
                            .font(CAPTION)
                            .color(if current { accent } else { ink })
                            .w(width - 24. * u)
                            .truncate_fade()
                            .help_when_truncated(label.clone())
                            .absolute(12. * u, 8. * u),
                    )
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        dispatch(
                            s,
                            tx,
                            Action::SelectRow {
                                list: KEY.into(),
                                lane: lane.clone(),
                                revision,
                            },
                        );
                    })
            },
        )
        .reveal_selected(true)
        .virtual_selected_row(selected.as_deref());
    panel = panel.child(
        el().key("auto-nav-scroll")
            .size(width, (h - 88. * u).max(1.))
            .scroll(ScrollSpec::default())
            .focusable(false)
            .child(list)
            .absolute(16. * u, 74. * u),
    );
    Some(panel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, KeyEvent, Runtime};

    fn fixture() -> anyhow::Result<(Runtime<Studio>, rizz_core::TrackId, DeviceId)> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let mut song = crate::Score::load(&path, true)?;
        let track = song.ctl.add_track("Navigator brass")?;
        for lane in [MixAutomationLane::Volume, MixAutomationLane::Pan] {
            song.ctl.edit_mix_automation(
                track,
                lane,
                None,
                Some(rizz_engine::mix::Point {
                    tick: 48 * PPQ,
                    value: 0.5,
                }),
            )?;
        }
        let target = DeviceTarget::Master;
        let device = song.ctl.insert_builtin(target, 0, BuiltinKind::Filter)?;
        song.ctl.edit_automation(
            target,
            device,
            "freq_hz",
            None,
            Some(Point {
                tick: 120,
                value: 500.,
                shape: Shape::Linear,
            }),
        )?;
        let mut studio = Studio::new(song);
        studio.switch(Page::Automation);
        let mut rt = Runtime::new(
            studio,
            |s: &Studio, _: &mut rune::Cx<Studio>| {
                super::super::view(s, &Palette::new(s.style, 760., 360., 1.), 760., 360.)
            },
            (760., 360.),
            Env::new(true, 1.),
        );
        rt.frame(0.);
        Ok((rt, track, device))
    }

    fn key(rt: &mut Runtime<Studio>, k: Key) {
        let event = KeyEvent::from(k);
        rt.key(event.clone());
        rt.key_up(event);
        rt.frame(0.016);
    }

    fn focused(rt: &Runtime<Studio>) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
    }

    #[test]
    fn automation_nav_search_reveals_exact_mix_lane_without_writing() -> anyhow::Result<()> {
        let (mut rt, track, _) = fixture()?;
        let doc = rt.state.song.doc().clone();
        let depth = rt.state.song.ctl.undo_stack().undo_len();
        assert!(rt.state.automation.navigator.catalog.is_none());
        rt.click(OPEN);
        rt.frame(0.016);
        assert_eq!(focused(&rt).as_deref(), Some(SEARCH));
        rt.paste("BRass");
        rt.frame(0.016);
        assert_eq!(
            rt.state
                .automation
                .navigator
                .catalog
                .as_ref()
                .unwrap()
                .rows
                .len(),
            2
        );
        key(&mut rt, Key::Down);
        key(&mut rt, Key::Enter);
        assert_eq!(doc.tracks()[rt.state.track].id(), track);
        assert_eq!(rt.state.automation.mixer, Some(MixAutomationLane::Pan));
        assert_eq!(focused(&rt).as_deref(), Some("auto-param-1"));
        assert!(rt.find("automation-graph").is_some());
        assert!(
            (rt.state.automation.start..=rt.state.automation.start + 16 * PPQ)
                .contains(&(48 * PPQ))
        );
        assert!(rt.state.automation.tick.is_none());
        assert!(Arc::ptr_eq(rt.state.song.doc(), &doc));
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth);
        Ok(())
    }

    #[test]
    fn refining_search_preserves_the_keyboard_lane() -> anyhow::Result<()> {
        let (mut rt, track, _) = fixture()?;
        rt.click(OPEN);
        rt.frame(0.016);
        rt.paste("bra");
        key(&mut rt, Key::Down);
        rt.paste("ss");
        rt.frame(0.016);
        assert_eq!(rt.state.automation.navigator.ui.cursor, Some(1));
        key(&mut rt, Key::Enter);
        assert_eq!(rt.state.song.doc().tracks()[rt.state.track].id(), track);
        assert_eq!(rt.state.automation.mixer, Some(MixAutomationLane::Pan));
        Ok(())
    }

    #[test]
    fn automation_nav_click_master_and_escape_preserve_selection() -> anyhow::Result<()> {
        let (mut rt, _, device) = fixture()?;
        let original = (rt.state.track, rt.state.clip);
        rt.click(OPEN);
        rt.frame(0.016);
        rt.paste("MASTER OUTPUT");
        rt.frame(0.016);
        rt.click(&row_key(&format!("fx-{device}-freq_hz")));
        rt.frame(0.016);
        let c = rt.state.automation.selected.unwrap();
        assert_eq!(c.device, device);
        assert!(rt.state.automation.master && c.target == DeviceTarget::Master);
        assert_eq!(original, (rt.state.track, rt.state.clip));
        rt.state.automation.tick = Some(120);
        rt.click(OPEN);
        rt.frame(0.016);
        rt.paste("no matching string 711");
        rt.frame(0.016);
        assert!(rt.find("auto-nav-empty").is_some());
        key(&mut rt, Key::Escape);
        assert!(rt.find("auto-nav-empty").is_none());
        assert_eq!(focused(&rt).as_deref(), Some(SEARCH));
        key(&mut rt, Key::Escape);
        assert_eq!(focused(&rt).as_deref(), Some(OPEN));
        assert_eq!(rt.state.automation.tick, Some(120));
        assert!(rt.state.automation.selected == Some(c));
        Ok(())
    }

    #[test]
    fn automation_nav_rejects_stale_and_armed_reveals() -> anyhow::Result<()> {
        let (mut rt, track, _) = fixture()?;
        let original = rt.state.track;
        rt.click(OPEN);
        rt.frame(0.016);
        let revision = rt.state.automation.navigator.generation;
        let action = Action::SelectRow {
            list: KEY.into(),
            lane: format!("mix-{track}-Pan"),
            revision,
        };
        let snapshot = rt.state.song.doc().clone();
        rt.state.song.ctl.add_track("Transient")?;
        assert!(rt.state.song.ctl.undo()?);
        assert!(Arc::ptr_eq(rt.state.song.doc(), &snapshot));
        rt.update(|s, tx| dispatch(s, tx, action.clone()));
        assert_eq!(rt.state.track, original);
        assert!(rt.state.automation.mixer.is_none());
        rt.update(|s, tx| {
            open(s, tx);
            let revision = s.automation.navigator.generation;
            s.automation.pass = Some(super::super::tests::armed(Mode::Touch));
            dispatch(
                s,
                tx,
                Action::Confirm {
                    list: KEY.into(),
                    revision,
                },
            );
            open(s, tx);
            assert_eq!(s.automation.navigator.generation, revision);
        });
        assert!(rt.state.automation.active());
        assert_eq!(rt.state.track, original);
        assert!(rt.state.automation.mixer.is_none());
        Ok(())
    }
}
