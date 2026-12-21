use super::*;
use rizz_engine::freeze::{has_pattern, is_frozen};

impl Studio {
    pub(in crate::studio) fn freeze_control(&mut self, ui: &mut Ui, session: &mut Session) {
        let Some(id) = session.selection().track else {
            return;
        };
        let Some(track) = session.document().track(id) else {
            return;
        };
        let frozen = is_frozen(track);
        let forge = crate::media::freeze::forge::present(track);
        if !forge
            && !frozen
            && (self.tab != Some(Tab::Midi) || !track.clips().iter().any(|c| has_pattern(c)))
        {
            return;
        }
        let (label, hint) = if forge {
            (
                if frozen {
                    "Unfreeze track"
                } else {
                    "Freeze track"
                },
                "Verify the Forge backing and switch between the archived source and its print. Mix and inserts stay live.",
            )
        } else if frozen {
            (
                "Unfreeze track",
                "Restore the original MIDI on this track, even if its audio is offline.",
            )
        } else {
            (
                "Freeze track",
                "Render this track's stored MIDI to audio. Draft edits aren't included. Clips and tempo lock until unfreeze; mix and effects stay live.",
            )
        };
        let button = ui.add_enabled(
            !self.exclusive() && !session.media.importing(),
            choice(label, None, frozen),
        );
        if tip(button, &format!("{} · {hint}", track.name()))
            .on_disabled_hover_text(LOCKED)
            .clicked()
        {
            match session.set_frozen(id, !frozen) {
                Ok(()) if forge => self.status.clear(),
                Ok(()) if frozen => {
                    self.status = "Track unfrozen · Click a clip to edit its MIDI".into();
                }
                Ok(()) => self.status.clear(),
                Err(e) => self.status = e,
            }
        }
    }
}
