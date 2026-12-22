//! Devices only toggles an existing instrument. First assignment belongs to
//! Browser, where the musician chooses the actual sound before committing.
use super::{El, Studio, Tokens, button};
use rizz_core::Track;
use rizzdaw_rune::controller::forge::read_forge_slot;
use std::{
    cell::RefCell,
    sync::{Arc, Weak},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Status {
    Local,
    Compose,
    Master,
    Synth,
    NewTrack,
    Unsupported,
}

// The controller checks every recipe, including locks and links. Do that
// once per immutable track, not on each playback frame. Never retain audio.
pub(super) type SourceCache = RefCell<Option<(Weak<Track>, Status)>>;

pub(super) fn in_compose(_s: &Studio) -> bool {
    #[cfg(feature = "workspace-experimental")]
    {
        crate::workspace::mounted(_s, crate::workspace::Panel::Forge)
    }
    #[cfg(not(feature = "workspace-experimental"))]
    false
}

pub(super) fn status(s: &Studio, track: Option<&Arc<Track>>, separate: bool) -> Status {
    let Some(track) = track else {
        return Status::Master;
    };
    if separate && crate::forge::editing(s) {
        return Status::Compose;
    }
    let mut cache = s.fx.forge_source.borrow_mut();
    let source = if let Some((old, result)) = cache.as_ref()
        && old.as_ptr() == Arc::as_ptr(track)
    {
        *result
    } else {
        let result = if track.native_instrument().is_some() {
            Status::Local
        } else {
            match read_forge_slot(track) {
                // Preserve the existing read-only inspection path for a
                // decodable opaque print. Never offer it for first assignment.
                Ok(Some(_)) => Status::Local,
                Err(_) => Status::Unsupported,
                Ok(None) if s.song.ctl.check_forge_assignment(track.id()).is_ok() => Status::Synth,
                Ok(None) => Status::NewTrack,
            }
        };
        *cache = Some((Arc::downgrade(track), result));
        result
    };
    if separate && source == Status::Local {
        Status::Compose
    } else {
        source
    }
}

impl Status {
    pub(super) fn available(self) -> bool {
        self == Self::Local
    }

    pub(super) fn width(self) -> f32 {
        if self.available() { 62. } else { 222. }
    }

    pub(super) fn view(self, s: &Studio, t: Tokens) -> El {
        let (label, help) = match self {
            Self::Local => ("Forge", "Show or hide this track’s Forge controls"),
            Self::Compose => (
                "Forge in Compose",
                "Use the separate Forge panel in Compose",
            ),
            Self::Master => (
                "Forge needs a track",
                "Choose Track, then select a Forge instrument track instead of Master",
            ),
            Self::Synth => (
                "No Forge · Browser → Forge",
                "This track uses the clip synth. Choose a preset in Browser → Forge, then Apply to track to keep the MIDI and change its sound.",
            ),
            Self::NewTrack => (
                "No Forge · add via Tracks",
                "This track has no Forge instrument. Choose Tracks → + Forge instrument to start on a separate track.",
            ),
            Self::Unsupported => (
                "Unsupported Forge data",
                "Original preserved. Choose Tracks → + Forge instrument to start on a separate track.",
            ),
        };
        button(
            t,
            "fx-forge",
            label,
            self.width(),
            self.available() && s.forge.open,
            self.available(),
            toggle_for(s),
        )
        .help(help)
    }
}

// A late press must not toggle another track or a rehosted editor.
pub(super) fn toggle_for(s: &Studio) -> impl Fn(&mut Studio) + use<> {
    let target = s.song.doc().tracks().get(s.track).map(Arc::downgrade);
    let revision = s.song.ctl.document_revision();
    move |s| {
        if !s.fx.master
            && !in_compose(s)
            && !crate::forge::editing(s)
            && s.song.ctl.document_revision() == revision
            && let Some((old, now)) = target.as_ref().zip(s.song.doc().tracks().get(s.track))
            && old.as_ptr() == Arc::as_ptr(now)
        {
            s.forge.open = !s.forge.open;
        }
    }
}
