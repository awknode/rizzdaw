//! Local review of a planned clip gain. Only the host can authorize edits.
//! This projection contains no pairing secret, worker handles or wire actions.
use rizz_core::{ClipId, Db, Ticks, Track, TrackId};

/// Pairing and operation are the full UUID values, not display strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    pub pairing: u128,
    pub operation: u128,
    pub generation: u64,
    pub clip: ClipId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Accept,
    Reject,
}

/// Drain once on the local controller. Match the pending receipt, cancel
/// comparison playback, check deadlines and re-plan before applying.
#[derive(Debug)]
pub struct Intent {
    pub target: Target,
    pub decision: Decision,
}

#[derive(Debug)]
pub struct GainReview {
    pub target: Target,
    pub track: TrackId,
    pub track_name: String,
    pub clip_name: String,
    pub start: Ticks,
    pub end: Ticks,
    pub before: Db,
    pub after: Db,
}

impl GainReview {
    /// Resolve labels and the half-open interval from the local project.
    /// Gain values come from the controller's existing validated plan.
    pub fn project(target: Target, track: &Track, before: Db, after: Db) -> Option<Self> {
        let clip = track.clip(target.clip)?;
        if clip.gain_db() != before || before == after {
            return None;
        }
        let label = |name: &str| name.chars().take(32).filter(|c| !c.is_control()).collect();
        Some(Self {
            target,
            track: track.id(),
            track_name: label(track.name()),
            clip_name: label(clip.name()),
            start: clip.start(),
            end: clip.end(),
            before,
            after,
        })
    }

    pub fn decide(&self, decision: Decision) -> Intent {
        Intent {
            target: self.target,
            decision,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::{Clip, MediaId, Rgb};

    #[test]
    fn gain_projection_binds_the_local_clip_and_exact_receipt() {
        let target = Target {
            pairing: 4,
            operation: 9,
            generation: 11,
            clip: ClipId::new(),
        };
        let clip = Clip::new(target.clip, MediaId::new(), Ticks(480), Ticks(960))
            .unwrap()
            .with_name("Lead\nTake");
        let track = Track::new(TrackId::new(), "é".repeat(40), Rgb::new(0, 2, 3))
            .with_clips(vec![clip.into()]);
        let before = Db::new(0.).unwrap();
        let after = Db::new(-3.).unwrap();
        let card = GainReview::project(target, &track, before, after).unwrap();
        assert_eq!(card.track_name, "é".repeat(32));
        assert_eq!(card.clip_name, "LeadTake");
        assert_eq!((card.start, card.end), (Ticks(480), Ticks(1440)));
        assert_eq!((card.before, card.after), (before, after));
        let intent = card.decide(Decision::Reject);
        assert_eq!(intent.decision, Decision::Reject);
        assert_eq!(intent.target, target);
        assert!(
            GainReview::project(
                Target {
                    clip: ClipId::new(),
                    ..target
                },
                &track,
                before,
                after
            )
            .is_none()
        );
        assert!(GainReview::project(target, &track, after, before).is_none());
        assert!(GainReview::project(target, &track, before, before).is_none());
    }
}
