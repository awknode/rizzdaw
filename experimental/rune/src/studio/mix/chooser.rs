//! UIW109–114. One source is already known from the send row. Keep the
//! chooser generation separate from the document revision: closing and
//! reopening the same slot also retires callbacks from the old popup.
use super::*;
use crate::workspace_ui::route_chooser::{
    MAX_MOUNTED_ROWS, RouteChooserAction as Action, RouteChooserHost, RouteChooserIntent as Intent,
    RouteChooserModel, RouteChooserUi, RouteConnection, RouteEndpoint, dispatch_route_chooser,
};

const SEARCH: &str = "mix-send-search";
const ROW: f32 = 25.;
const TOP: f32 = 47.;
pub(super) const HEIGHT: f32 = TOP + ROW * 4.;

#[derive(Default)]
pub(super) struct State {
    pub ui: RouteChooserUi,
    model: Option<RouteChooserModel>,
    pub(super) generation: u64,
    cursor: usize,
    retired: TextEdit,
    requested: Option<TrackId>,
}

impl State {
    pub fn dismiss(&mut self) {
        self.model = None;
        self.requested = None;
        self.ui.pending_source = None;
        self.ui.search.replace_text("");
        self.cursor = 0;
    }

    fn pick_source(&mut self) {
        if let Some(model) = &self.model {
            let action = Action::PickSource {
                chooser: model.key.clone(),
                source: model.sources[0].endpoint_id.clone(),
                revision: model.revision,
            };
            dispatch_route_chooser(self, action);
        }
    }
}

impl RouteChooserHost for State {
    fn route_chooser_ui(&self) -> &RouteChooserUi {
        &self.ui
    }
    fn route_chooser_ui_mut(&mut self) -> &mut RouteChooserUi {
        &mut self.ui
    }
    fn route_chooser_model(&self, key: &str) -> Option<&RouteChooserModel> {
        self.model.as_ref().filter(|m| m.key == key)
    }
    fn emit_route_chooser(&mut self, intent: Intent) {
        if let Intent::PairRequested { destination, .. } = intent {
            self.requested = destination.parse().ok();
        }
    }
}

// A new send closes a cycle iff its destination already feeds the source.
// Walk backwards once when opening, including control dependencies the
// mixer strip projection doesn't necessarily expose (e.g. hosted keys).
fn upstream(s: &Studio, source: TrackId) -> Result<HashSet<TrackId>, String> {
    let mut incoming: HashMap<TrackId, Vec<TrackId>> = HashMap::new();
    for track in s.song.doc().tracks() {
        let patch = v2::Patch::read(track)?;
        for dest in patch
            .output
            .into_iter()
            .chain(patch.sends.iter().map(|send| send.target))
        {
            incoming.entry(dest).or_default().push(track.id());
        }
        incoming.entry(track.id()).or_default().extend(
            patch
                .duck_from
                .into_iter()
                .chain(patch.device_keys.iter().map(|key| key.source)),
        );
    }
    let mut visited = HashSet::new();
    let mut pending = vec![source];
    while let Some(id) = pending.pop() {
        if visited.insert(id)
            && let Some(parents) = incoming.get(&id)
        {
            pending.extend_from_slice(parents);
        }
    }
    Ok(visited)
}

fn connection(s: &Studio) -> RouteConnection {
    if s.lost || s.frame.as_ref().is_some_and(|frame| frame.device_lost) {
        RouteConnection::Offline
    } else {
        RouteConnection::Connected
    }
}

pub(super) fn open(s: &mut Studio, strip: &RoutingStrip, index: usize, tx: &mut Tx) {
    s.mix.chooser.dismiss();
    refresh(s, strip, index);
    s.mix.chooser.pick_source();
    tx.focus(SEARCH, false);
}

pub(super) fn refresh(s: &mut Studio, strip: &RoutingStrip, index: usize) {
    let Some(owner) = s.song.doc().track(strip.track) else {
        return;
    };
    let source = strip.track.to_string();
    let ancestors = upstream(s, strip.track);
    let mut pair_blocks = Vec::new();
    let destinations = strip
        .destinations
        .iter()
        .map(|(id, name)| {
            let reason = if *id == strip.track {
                Some("Cannot send to self")
            } else if strip.output == Some(*id) {
                Some("Already the main output")
            } else if strip
                .sends
                .iter()
                .enumerate()
                .any(|(i, send)| i != index && send.target == *id)
            {
                Some("Already used by another send")
            } else {
                match &ancestors {
                    Ok(ids) if ids.contains(id) => Some("Feedback cycle"),
                    Err(_) => Some("Invalid routing graph"),
                    _ => None,
                }
            };
            if let Some(reason) = reason {
                pair_blocks.push((source.clone(), id.to_string(), reason.to_owned()));
            }
            RouteEndpoint {
                endpoint_id: id.to_string(),
                label: name.clone(),
                unsupported_reason: reason.map(str::to_owned),
                connection: RouteConnection::Connected,
            }
        })
        .collect();
    let active = strip
        .sends
        .get(index)
        .map(|slot| (source.clone(), slot.target.to_string()));
    let endpoint = RouteEndpoint {
        endpoint_id: source,
        label: owner.name().into(),
        unsupported_reason: None,
        connection: connection(s),
    };
    let state = &mut s.mix.chooser;
    state.generation = state.generation.wrapping_add(1);
    let was_pending = state.ui.pending_source.take().is_some();
    state.model = Some(RouteChooserModel {
        key: format!("send-{}-{index}", strip.track),
        sources: vec![endpoint],
        destinations,
        active,
        pair_blocks,
        revision: state.generation,
    });
    if was_pending {
        state.pick_source();
    }
}

pub(super) fn escape(s: &mut Studio, tx: &mut Tx) -> bool {
    let state = &mut s.mix.chooser;
    let Some(model) = &state.model else {
        return false;
    };
    if state.ui.pending_source.is_some() {
        let chooser = model.key.clone();
        dispatch_route_chooser(state, Action::CancelPending { chooser });
    } else if !state.ui.search.text.is_empty() {
        state.ui.search.replace_text("");
        state.cursor = 0;
    } else {
        return false;
    }
    tx.focus(SEARCH, false);
    tx.instant();
    true
}

fn matching<'a>(
    model: &'a RouteChooserModel,
    query: &str,
) -> impl Iterator<Item = &'a RouteEndpoint> {
    let query = query.trim().to_lowercase();
    model
        .destinations
        .iter()
        .filter(move |ep| query.is_empty() || ep.label.to_lowercase().contains(&query))
}

pub(super) fn choose(
    s: &mut Studio,
    address: sends::Address,
    generation: u64,
    destination: TrackId,
    tx: &mut Tx,
) {
    if !s
        .mix
        .sends
        .picker
        .as_ref()
        .is_some_and(|binding| binding.current(s))
    {
        return;
    }
    let state = &mut s.mix.chooser;
    let Some(model) = state.model.as_ref().filter(|m| m.revision == generation) else {
        return;
    };
    let destination = destination.to_string();
    if !matching(model, &state.ui.search.text)
        .skip(state.cursor / MAX_MOUNTED_ROWS * MAX_MOUNTED_ROWS)
        .take(MAX_MOUNTED_ROWS)
        .any(|ep| ep.endpoint_id == destination && ep.unsupported_reason.is_none())
    {
        return;
    }
    let chooser = model.key.clone();
    let action = if state.ui.pending_source.is_some() {
        Action::PickDestination {
            chooser,
            destination,
            revision: generation,
        }
    } else {
        Action::Pair {
            chooser,
            source: model.sources[0].endpoint_id.clone(),
            destination,
            revision: generation,
        }
    };
    dispatch_route_chooser(state, action);
    if let Some(target) = state.requested.take() {
        sends::picker_edit(s, address, sends::Edit::Destination(target), tx);
    }
}

fn row_key(track: TrackId, index: usize, id: &str) -> String {
    format!("mix-send-choice-{track}-{index}-{id}")
}

fn key(
    s: &mut Studio,
    event: &rune::KeyEvent,
    address: sends::Address,
    generation: u64,
    tx: &mut Tx,
) -> bool {
    let Some(RoutingPopup::Send { track, index }) = s.mix.popup else {
        return false;
    };
    let state = &mut s.mix.chooser;
    let Some(model) = state.model.as_ref().filter(|m| m.revision == generation) else {
        return false;
    };
    let count = matching(model, &state.ui.search.text).count();
    let last = count.saturating_sub(1);
    let next = match event.key {
        Key::Up => state.cursor.saturating_sub(1),
        Key::Down => (state.cursor + 1).min(last),
        Key::PageUp => state.cursor.saturating_sub(MAX_MOUNTED_ROWS),
        Key::PageDown => (state.cursor + MAX_MOUNTED_ROWS).min(last),
        Key::Enter => {
            let target = matching(model, &state.ui.search.text)
                .nth(state.cursor)
                .and_then(|ep| ep.endpoint_id.parse().ok());
            if let Some(target) = target {
                choose(s, address, generation, target, tx);
            }
            return true;
        }
        Key::Escape => {
            if !escape(s, tx) {
                close_routing_popup(s, tx, true);
            }
            return true;
        }
        _ => return false,
    };
    state.cursor = next;
    if let Some(ep) = matching(model, &state.ui.search.text).nth(next) {
        tx.scroll_into_view(row_key(track, index, &ep.endpoint_id));
    }
    tx.instant();
    true
}

pub(super) fn view(s: &Studio, strip: &RoutingStrip, index: usize, width: f32, t: Tokens) -> El {
    let state = &s.mix.chooser;
    let Some(model) = &state.model else {
        return el();
    };
    let generation = model.revision;
    let address = sends::Address::new(strip, index);
    let track = strip.track;
    let query = &state.ui.search.text;
    let count = matching(model, query).count();
    let cursor = state.cursor.min(count.saturating_sub(1));
    let start = cursor / MAX_MOUNTED_ROWS * MAX_MOUNTED_ROWS;
    let status = if connection(s) == RouteConnection::Offline {
        RouteConnection::Offline
    } else if model
        .active
        .as_ref()
        .is_none_or(|(_, id)| !model.destinations.iter().any(|ep| ep.endpoint_id == *id))
    {
        RouteConnection::Disconnected
    } else {
        RouteConnection::Connected
    };
    let (label, color) = match status {
        RouteConnection::Offline => ("Audio offline", t.warning),
        RouteConnection::Disconnected => ("Disconnected", t.secondary),
        RouteConnection::Connected => ("Connected", t.accent),
    };
    let summary = if model
        .destinations
        .iter()
        .all(|ep| ep.unsupported_reason.is_some())
    {
        "No compatible bus available".into()
    } else if count > MAX_MOUNTED_ROWS {
        format!(
            "{}–{} of {count} · Pg↓ or search",
            start + 1,
            (start + MAX_MOUNTED_ROWS).min(count)
        )
    } else if state.ui.pending_source.is_some() {
        format!("{count} buses · Esc cancels pick")
    } else {
        format!("{count} buses · ↑↓ Enter")
    };
    let mut search = rune::text_input(&state.ui.search, CAPTION)
        .key(SEARCH)
        .label("Search send destinations")
        .single_line()
        .placeholder("Search buses · ↑↓ and Enter", t.secondary)
        .size(width, 25.)
        .padding(4.)
        .color(t.text)
        .fill(t.background)
        .radius(3.)
        .border(HAIRLINE, t.stroke)
        .focus_ring(1., 1., t.accent)
        .on_edit(move |s: &mut Studio| {
            let state = &mut s.mix.chooser;
            if state.model.is_none() || state.generation != generation {
                return &mut state.retired;
            }
            &mut state.ui.search
        })
        .on_input_change(move |s: &mut Studio, _| {
            let state = &mut s.mix.chooser;
            if state.model.is_some() && state.generation == generation {
                state.cursor = 0;
            }
        })
        .on_key_preview(move |s: &mut Studio, ev, tx| key(s, ev, address, generation, tx));
    let mut rows = el()
        .key(format!("mix-send-choices-{track}-{index}"))
        .role("listbox")
        .label("Send destinations");
    for (row, ep) in matching(model, query)
        .skip(start)
        .take(MAX_MOUNTED_ROWS)
        .enumerate()
    {
        let Ok(target) = ep.endpoint_id.parse::<TrackId>() else {
            continue;
        };
        let active = model
            .active
            .as_ref()
            .is_some_and(|(_, id)| id == &ep.endpoint_id);
        let selected = start + row == cursor;
        let id = row_key(track, index, &ep.endpoint_id);
        if selected {
            search = search.active_descendant(id.clone());
        }
        let reason = ep.unsupported_reason.as_deref();
        let suffix = reason.unwrap_or(if active { "Current" } else { "" });
        let mut full = format!("{} → {}", model.sources[0].label, ep.label);
        if !suffix.is_empty() {
            full.push_str(" · ");
            full.push_str(suffix);
        }
        let mut face = el()
            .key(id)
            .role("option")
            .label(full.clone())
            .help(full)
            .size(width, ROW - 1.)
            .radius(3.)
            .checked(active)
            .fill(if selected {
                t.accent.alpha(0.14)
            } else {
                t.background.alpha(0.4)
            })
            .border(
                HAIRLINE,
                if selected {
                    t.accent
                } else {
                    t.stroke.alpha(0.5)
                },
            )
            .child(
                text(ep.label.clone())
                    .font(CAPTION)
                    .color(if reason.is_some() {
                        t.secondary
                    } else {
                        t.text
                    })
                    .w(width
                        - if reason.is_some() {
                            164.
                        } else if active {
                            58.
                        } else {
                            12.
                        })
                    .truncate_fade()
                    .absolute(6., 4.),
            );
        if !suffix.is_empty() {
            face = face.child(
                text(suffix.to_owned())
                    .font(MICRO)
                    .color(if active { t.accent } else { t.secondary })
                    .absolute(width - if active { 49. } else { 155. }, 6.),
            );
        }
        if reason.is_none() {
            face = face.hover_fill(t.accent.alpha(0.22)).on_press(
                move |s: &mut Studio, tx: &mut Tx| {
                    choose(s, address, generation, target, tx);
                },
            );
        }
        rows = rows.child(face.absolute(0., row as f32 * ROW));
    }
    if count == 0 {
        rows = rows.child(
            text(if model.destinations.is_empty() {
                "No available buses · add a return"
            } else {
                "No matching destinations"
            })
            .key("mix-send-no-matches")
            .font(CAPTION)
            .color(t.secondary)
            .absolute(4., 6.),
        );
    }
    let height = (count - start).clamp(1, MAX_MOUNTED_ROWS) as f32 * ROW;
    el().key(format!("wui-rc-{}", model.key))
        .size(width, HEIGHT)
        .child(
            text(label)
                .key("mix-send-connection")
                .font(MICRO)
                .color(color)
                .absolute(0., 1.),
        )
        .child(
            text(summary)
                .key("mix-send-count")
                .font(MICRO)
                .color(t.secondary)
                .absolute(98., 1.),
        )
        .child(search.absolute(0., 16.))
        .child(
            popup_row_scroll(
                format!("mix-send-choice-scroll-{track}-{index}"),
                width,
                HEIGHT - TOP,
                height,
                rows,
            )
            .absolute(0., TOP),
        )
}
