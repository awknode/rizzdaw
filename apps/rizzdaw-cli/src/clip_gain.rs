//! Control-side clip gain for the desktop and file recipes. No file selectors,
//! session permissions, publication or history live here.

use rizz_core::{ClipId, Db, Track, TrackId, document::MAX_CLIP_GAIN_DB, edit::EditCommand};

/// An absolute gain change on one snapshot, including the values for review.
/// Callers must check write access and freshness and use the command only on
/// that snapshot. Re-plan after an edit; the command alone has no revision.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipGain {
    track: TrackId,
    clip: ClipId,
    before: Db,
    after: Db,
}

impl ClipGain {
    pub const UNIT: &str = "dB";
    /// Lower bound for new finite requests, not a limit on existing documents.
    pub const MIN_DB: f32 = -120.;
    pub const MAX_DB: f32 = MAX_CLIP_GAIN_DB;
    /// File spelling of [`Db::NEG_INF`]. The finite floor is not silence.
    pub const SILENCE: &str = "-inf";

    /// # Errors
    /// Refuses frozen tracks, clips absent from this track and out-of-range
    /// requests, including when the requested edit would be a no-op.
    pub fn plan(track: &Track, clip: ClipId, after: Db) -> Result<Self, String> {
        rizz_engine::freeze::ensure_editable(track)?;
        let before = track
            .clip(clip)
            .ok_or("Clip not found on this track")?
            .gain_db();
        if after != Db::NEG_INF && !(Self::MIN_DB..=Self::MAX_DB).contains(&after.get()) {
            return Err(format!(
                "Enter {} to {} {}, or {} for silence",
                Self::MIN_DB,
                Self::MAX_DB,
                Self::UNIT,
                Self::SILENCE
            ));
        }
        Ok(Self {
            track: track.id(),
            clip,
            before,
            after,
        })
    }

    pub fn track(self) -> TrackId {
        self.track
    }
    pub fn clip(self) -> ClipId {
        self.clip
    }
    pub fn before(self) -> Db {
        self.before
    }
    pub fn after(self) -> Db {
        self.after
    }

    /// Equal values don't create history entries or trigger a rebuild.
    pub fn command(self) -> Option<EditCommand> {
        (self.before != self.after).then_some(EditCommand::SetClipGain {
            clip: self.clip,
            gain_db: self.after,
        })
    }
}
