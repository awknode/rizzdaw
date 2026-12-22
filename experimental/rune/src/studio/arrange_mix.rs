//! Read-only mix cues for Arrangement headers and the Compose piano roll.
//! Mount as `art::arrange_mix`; build one Mix per arrangement, not per row.
use super::{Palette, Style, short};
#[cfg(feature = "workspace-experimental")]
use crate::Studio;
use rizz_core::Track;
use rizzdaw_rune::controller::Controller;
use rune::El;
pub(super) struct Mix<'a>(&'a Controller);

impl<'a> Mix<'a> {
    pub(super) fn new(ctl: &'a Controller) -> Self {
        Self(ctl)
    }

    fn status(&self, t: &Track) -> Option<(&'static str, String)> {
        let mut facts = Vec::new();
        if t.mute() {
            facts.push(("Muted", "Track muted · Unmute in Mixer"));
        }
        if t.solo() {
            facts.push(("Solo", "Solo on"));
        } else if !t.mute() && self.0.track_gate_open(t.id()) == Some(false) {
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
        let (_, detail) = Mix::new(&s.song.ctl).status(track)?;
        Some(format!(
            "{detail}    /    Track {:02} · {}",
            s.track + 1,
            track.name()
        ))
    });
    let u = p.scale;
    let Some(message) = status else {
        return crate::notes::view(s, p, w, h);
    };
    let height = 24. * u;
    rune::el()
        .size(w, h)
        .child(crate::notes::view(s, p, w, h - height).absolute(0., 0.))
        .child(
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
        )
}

#[cfg(all(test, feature = "workspace-experimental"))]
#[path = "arrange_mix/tests.rs"]
mod tests;
