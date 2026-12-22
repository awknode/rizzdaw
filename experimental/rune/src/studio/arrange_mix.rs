//! Read-only mix cues for Arrangement headers and the Compose piano roll.
//! Mount as `art::arrange_mix`; build one Mix per arrangement, not per row.
use super::{Palette, Style, short};
#[cfg(feature = "workspace-experimental")]
use crate::Studio;
use rizz_core::{Document, Track, TrackId};
use rizz_engine::mix::v2::Patch;
use rune::El;
use std::collections::{HashMap, HashSet};

type Edges = HashMap<TrackId, Vec<TrackId>>;

/// Solo isn't a flat `any_solo && !track.solo()`: buses, sends and control
/// inputs can remain in use. Follow audio downstream from solos, then open
/// inputs of solo points and required keys, never siblings of a downstream bus.
/// An unreadable patch isn't evidence of exclusion.
fn solo_paths(doc: &Document) -> Option<HashSet<TrackId>> {
    let solos: Vec<_> = doc
        .tracks()
        .iter()
        .filter(|t| t.solo())
        .map(|t| t.id())
        .collect();
    if solos.is_empty() {
        return None;
    }
    let mut outputs = Edges::new();
    let mut inputs = Edges::new();
    let mut keys = Edges::new();
    for track in doc.tracks() {
        let id = track.id();
        let patch = Patch::read(track).ok()?;
        for target in patch
            .output
            .into_iter()
            .chain(patch.sends.iter().map(|s| s.target))
        {
            outputs.entry(id).or_default().push(target);
            inputs.entry(target).or_default().push(id);
        }
        for key in patch
            .duck_from
            .into_iter()
            .chain(patch.device_keys.iter().map(|k| k.source))
        {
            keys.entry(id).or_default().push(key);
        }
    }
    let mut through = HashSet::new();
    let mut pending = solos.clone();
    while let Some(id) = pending.pop() {
        if through.insert(id)
            && let Some(next) = outputs.get(&id)
        {
            pending.extend(next);
        }
    }
    let mut needed = solos;
    for id in &through {
        if let Some(sources) = keys.get(id) {
            needed.extend(sources.iter().filter(|key| !through.contains(*key)));
        }
    }
    let mut upstream = HashSet::new();
    while let Some(id) = needed.pop() {
        if !upstream.insert(id) {
            continue;
        }
        if let Some(sources) = inputs.get(&id) {
            needed.extend(sources);
        }
        if let Some(sources) = keys.get(&id) {
            needed.extend(sources.iter().filter(|key| !through.contains(*key)));
        }
    }
    through.extend(upstream);
    Some(through)
}

pub(super) struct Mix(Option<HashSet<TrackId>>);

impl Mix {
    pub(super) fn new(doc: &Document) -> Self {
        Self(solo_paths(doc))
    }

    fn status(&self, t: &Track) -> Option<(&'static str, String)> {
        let mut facts = Vec::new();
        if t.mute() {
            facts.push(("Muted", "Track muted · Unmute in Mixer"));
        }
        if t.solo() {
            facts.push(("Solo", "Solo on"));
        } else if self.0.as_ref().is_some_and(|path| !path.contains(&t.id())) {
            facts.push(("Outside solo", "Excluded by solo · Check Mixer"));
        }
        // A disabled compatibility print or a frozen track can play audio.
        // Describe the direct instrument only; don't predict rendered silence.
        if t.native_instrument().is_some_and(|slot| !slot.enabled)
            && rizzdaw_rune::controller::forge::live_midi(t)
            && !rizz_engine::freeze::is_frozen(t)
        {
            facts.push(("Forge off", "Forge instrument disabled · Check Forge"));
        }
        let badge = facts.first()?.0;
        let detail = facts
            .into_iter()
            .map(|(_, text)| text)
            .collect::<Vec<_>>()
            .join(" · ");
        Some((badge, detail))
    }

    /// Replaces just the track-name label in Palette::arrangement. The host
    /// retains its coordinates, level, FX count, hit area and context menu.
    pub(super) fn name(&self, p: &Palette, t: &Track) -> El {
        let Some((badge, detail)) = self.status(t) else {
            return p.label(
                short(t.name(), if p.style == Style::Minimal { 12 } else { 17 }),
                13.,
                680.,
                p.ink,
            );
        };
        let label = format!("{} · {detail}", t.name());
        p.label(format!("{badge} · {}", t.name()), 12., 700., p.accent)
            .key(format!("arrange-mix-{}", t.id()))
            .role("status")
            .label(label.clone())
            .max_w(p.sidebar() - 44. * p.scale)
            .truncate()
            .help_when_truncated(label)
    }
}

/// Keep the roll origin, keyboard target and tool rows intact. The minimum
/// Compose height is 260 units; reserving 24 still leaves the velocity lane.
#[cfg(feature = "workspace-experimental")]
pub(crate) fn notes(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let doc = s.song.doc();
    let status = doc.tracks().get(s.track).and_then(|track| {
        let (_, detail) = Mix::new(doc).status(track)?;
        Some(format!(
            "{detail}    /    Track {:02} · {}",
            s.track + 1,
            track.name()
        ))
    });
    let u = p.scale;
    let height = if status.is_some() { 24. * u } else { 0. };
    let mut panel = rune::el()
        .size(w, h)
        .child(crate::notes::view(s, p, w, h - height).absolute(0., 0.));
    if let Some(message) = status {
        panel = panel.child(
            rune::el()
                .size(w, height)
                .absolute(0., h - height)
                .fill(p.panel)
                .child(
                    p.label(&message, 12., 650., p.accent)
                        .key("compose-notes-mix")
                        .role("status")
                        .label(message.clone())
                        .max_w(w - 24. * u)
                        .truncate()
                        .help_when_truncated(message)
                        .absolute(12. * u, 4. * u),
                ),
        );
    }
    panel
}

#[cfg(all(test, feature = "workspace-experimental"))]
#[path = "arrange_mix/tests.rs"]
mod tests;
