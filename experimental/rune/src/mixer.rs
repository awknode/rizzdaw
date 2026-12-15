//! Mixer routing projections and semantic intents, shared by both placements.
//!
//! This is an exact local copy of `crates/rizz-ui/src/vm/mixer.rs` except for
//! the explicit layout path below. Rust's nested-module path rules cannot
//! resolve `mixer/layout.rs` when the parent file itself is `#[path]`-included
//! across crates; extraction to a leaf VM crate is the clean follow-up.
use rizz_core::ids::{DeviceId, TrackId};
use std::sync::Arc;

#[path = "../../../crates/rizz-ui/src/vm/mixer/layout.rs"]
pub mod layout;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SendSlot {
    pub target: TrackId,
    pub db: f32,
    pub pre: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Duck {
    pub source: Option<TrackId>,
    pub amount_db: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    /// True selects the pre-fader key tap.
    pub muted_trigger: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReturnKind {
    Reverb,
    Delay,
    Empty,
    Group,
}

pub const RECIPES: &[(&str, &str, &str)] = &[
    (
        "drum_bus",
        "Drum bus",
        "Route the selection through a new group with gentle compression.",
    ),
    (
        "parallel_crush",
        "Parallel crush",
        "Send the selection before its fader to Saturation and Squash.",
    ),
    (
        "reverb_return",
        "Filtered reverb",
        "Send the selection to a wet reverb with a 250 Hz high-pass filter.",
    ),
    (
        "ghost_kick_pump",
        "Ghost kick pump",
        "Mute the selected dedicated kick. Duck Bass, Sub, Pad and Pads tracks from its pre-fader signal.",
    ),
    (
        "kick_bass_duck",
        "Kick / bass duck",
        "Use the selected kick to duck Bass and Sub tracks after the kick fader.",
    ),
];

/// Only matching whole words count. A name like 'Ambassador' is not a bass.
pub fn recipe_targets<'a>(
    name: &str,
    selected: TrackId,
    sources: impl Iterator<Item = (TrackId, &'a str)>,
) -> Vec<TrackId> {
    let mut ids = vec![selected];
    if matches!(name, "ghost_kick_pump" | "kick_bass_duck") {
        ids.extend(sources.filter_map(|(id, label)| {
            let matches = label.split(|c: char| !c.is_alphanumeric()).any(|word| {
                word.eq_ignore_ascii_case("bass")
                    || word.eq_ignore_ascii_case("sub")
                    || (name == "ghost_kick_pump"
                        && (word.eq_ignore_ascii_case("pad") || word.eq_ignore_ascii_case("pads")))
            });
            (id != selected && matches).then_some(id)
        }));
    }
    ids
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Send {
        index: usize,
        value: Option<SendSlot>,
    },
    Duck(Duck),
    Key {
        device: DeviceId,
        source: Option<TrackId>,
    },
    Add(ReturnKind),
}
/// Host increments revision on graph or routing changes, including undo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Intent {
    pub revision: u64,
    pub track: TrackId,
    pub action: Action,
}
#[derive(Clone, Debug)]
pub struct Strip {
    pub revision: u64,
    pub track: TrackId,
    pub output: Option<TrackId>,
    pub sends: Vec<SendSlot>,
    pub duck: Duck,
    /// Only keyable devices, including disconnected ones.
    pub keys: Vec<(DeviceId, Option<TrackId>)>,
    /// Host-filtered destinations and trigger sources. Revalidate graph on apply.
    pub destinations: Arc<[(TrackId, String)]>,
    pub sources: Arc<[(TrackId, String)]>,
}
impl Strip {
    pub fn visible(&self, expanded: bool) -> usize {
        self.sends.len().min(if expanded { 8 } else { 2 })
    }
    pub fn permits_send(&self, index: usize, id: TrackId) -> bool {
        index <= self.sends.len()
            && index < 8
            && id != self.track
            && Some(id) != self.output
            && self.destinations.iter().any(|d| d.0 == id)
            && !self
                .sends
                .iter()
                .enumerate()
                .any(|(i, s)| i != index && s.target == id)
    }
    pub fn intent(&self, action: Action) -> Option<Intent> {
        let source_ok = |source: Option<TrackId>| {
            source.is_none_or(|id| id != self.track && self.sources.iter().any(|s| s.0 == id))
        };
        let valid = match action {
            Action::Send { index, value } => match value {
                Some(slot) => {
                    self.permits_send(index, slot.target)
                        && (-60.0..=6.).contains(&slot.db)
                        && self.sends.get(index) != Some(&slot)
                }
                None => index < self.sends.len(),
            },
            Action::Duck(d) => {
                d != self.duck
                    && source_ok(d.source)
                    && (0.0..=24.).contains(&d.amount_db)
                    && (0.1..=50.).contains(&d.attack_ms)
                    && (10.0..=1000.).contains(&d.release_ms)
            }
            Action::Key { device, source } => {
                source_ok(source)
                    && self
                        .keys
                        .iter()
                        .any(|(id, old)| *id == device && *old != source)
            }
            Action::Add(_) => true,
        };
        valid.then_some(Intent {
            revision: self.revision,
            track: self.track,
            action,
        })
    }
    /// Call again against the current projection just before applying one edit.
    pub fn accepts(&self, intent: Intent) -> bool {
        self.intent(intent.action) == Some(intent)
    }
}
#[cfg(test)]
pub(crate) fn fixture() -> Strip {
    let source = TrackId::from_u128(2);
    Strip {
        revision: 4,
        output: None,
        track: TrackId::from_u128(1),
        sends: vec![SendSlot {
            target: source,
            db: -12.,
            pre: false,
        }],
        duck: Duck {
            source: None,
            amount_db: 9.,
            attack_ms: 2.,
            release_ms: 120.,
            muted_trigger: false,
        },
        keys: vec![(DeviceId::from_u128(3), None)],
        destinations: (2..=10)
            .map(|i| (TrackId::from_u128(i), format!("Bus {i}")))
            .collect(),
        sources: vec![(source, "Ghost".into())].into(),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edits_require_live_identity() {
        let mut strip = fixture();
        let source = Some(TrackId::from_u128(2));
        let device = DeviceId::from_u128(3);
        for action in [
            Action::Duck(Duck {
                source,
                muted_trigger: true,
                ..strip.duck
            }),
            Action::Key { source, device },
            Action::Add(ReturnKind::Empty),
        ] {
            let edit = strip.intent(action).unwrap();
            assert!(strip.accepts(edit));
            strip.revision += 1;
            assert!(!strip.accepts(edit));
        }
        strip.keys.clear();
        assert!(strip.intent(Action::Key { source, device }).is_none());
    }
    #[test]
    fn bounded_unique_slots() {
        let mut strip = fixture();
        let mut slot = strip.sends[0];
        assert!(!strip.permits_send(1, slot.target));
        slot.db = f32::NAN;
        assert!(
            strip
                .intent(Action::Send {
                    index: 0,
                    value: Some(slot)
                })
                .is_none()
        );
        for i in 1..8 {
            let slot = SendSlot {
                target: strip.destinations[i].0,
                db: -9.,
                pre: true,
            };
            assert!(
                strip
                    .intent(Action::Send {
                        index: i,
                        value: Some(slot)
                    })
                    .is_some()
            );
            strip.sends.push(slot);
        }
        assert_eq!(strip.visible(false), 2);
        assert_eq!(strip.visible(true), 8);
        assert!(!strip.permits_send(8, TrackId::from_u128(10)));
    }
}
