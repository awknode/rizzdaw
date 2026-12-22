//! A slot is an address for one revision only. Keep the source/destination
//! pair as the selection, and bind each edit to the rendered mixer revision.

use std::sync::Arc;

use rizz_core::{Track, TrackId};
use rizz_engine::mix::v2::MAX_SENDS;
use rizzdaw_rune::mixer::{Action, Intent, SendSlot, Strip};
use rune::{El, Key, el};

use super::{Palette, Studio};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Selection {
    owner: TrackId,
    // None is the explicit append choice, never a request to overwrite #1.
    target: Option<TrackId>,
}

impl Selection {
    fn choose(self, s: &mut Studio, revision: u64) -> bool {
        if s.song.ctl.document_revision() != revision
            || s.song
                .doc()
                .tracks()
                .get(s.track)
                .is_none_or(|t| t.id() != self.owner)
        {
            s.notice = "Channel changed; choose the send again".into();
            return false;
        }
        s.routing.send = Some(self);
        true
    }
}

pub(super) fn open(s: &mut Studio, owner: TrackId, target: TrackId, revision: u64) {
    let selection = Selection {
        owner,
        target: Some(target),
    };
    if selection.choose(s, revision) {
        s.routing.editing = true;
        s.routing.hovered = None;
        s.routing.page = 0;
    }
}

pub(super) struct Editor {
    strip: Strip,
    pub edit: Option<Edit>,
}

impl Editor {
    pub fn new(s: &Studio, owner: TrackId, idle_db: f32) -> Option<Self> {
        let strip = s
            .song
            .ctl
            .mixer_strips()
            .into_iter()
            .find(|strip| strip.track == owner)?;
        let count = strip.sends.len();
        let index = match s.routing.send {
            Some(selection) if selection.owner == owner => match selection.target {
                Some(target) => strip.sends.iter().position(|slot| slot.target == target),
                None => (count < MAX_SENDS).then_some(count),
            },
            // A single existing send or an empty channel is unambiguous.
            _ => (count <= 1).then_some(0),
        };
        let edit = index.map(|index| {
            let slot = strip.sends.get(index);
            Edit {
                revision: strip.revision,
                selection: s.routing.send,
                original: slot.copied(),
                index,
                db: slot.map_or(idle_db, |s| s.db),
                pre: slot.is_some_and(|s| s.pre),
            }
        });
        Some(Self { strip, edit })
    }

    pub fn target(&self) -> Option<TrackId> {
        self.strip.sends.get(self.edit?.index).map(|s| s.target)
    }

    pub fn permits(&self, id: TrackId) -> bool {
        self.edit
            .is_some_and(|edit| self.strip.permits_send(edit.index, id))
    }

    pub fn selector(&self, p: &Palette) -> El {
        let u = p.scale;
        let revision = self.strip.revision;
        let owner = self.strip.track;
        let choices: Vec<_> = self
            .strip
            .sends
            .iter()
            .map(|s| Some(s.target))
            .chain(std::iter::once(None))
            .take(MAX_SENDS)
            .map(|target| Selection { owner, target })
            .collect();
        let mut group = el()
            .key("route-sends")
            .role("group")
            .label("Edit send")
            .size(390. * u, 28. * u)
            .absolute(276. * u, 16. * u)
            .child(p.label("SEND", 11., 650., p.dim).absolute(0., 6. * u));
        for (i, &choice) in choices.iter().enumerate() {
            let number = i + 1;
            let (text, label) = if let Some(target) = choice.target {
                let name = self
                    .strip
                    .destinations
                    .iter()
                    .find(|(id, _)| *id == target)
                    .map_or("Missing", |(_, name)| name.as_str());
                (number.to_string(), format!("Edit send {number} to {name}"))
            } else {
                ("+".into(), format!("Add send {number}"))
            };
            let keys = choices.clone();
            let active = self.edit.is_some_and(|e| e.index == i);
            group = group.child(
                p.control(
                    &format!("route-send-{number}"),
                    &text,
                    36.,
                    active,
                    move |s| {
                        choice.choose(s, revision);
                    },
                )
                .label(label.clone())
                .help(label)
                .absolute((46. + i as f32 * 42.) * u, 0.)
                .on_key(move |s: &mut Studio, event, tx| {
                    if event.mods.cmd || event.mods.alt || event.mods.ctrl || event.mods.logo {
                        return false;
                    }
                    let next = match event.key {
                        Key::Left => i.saturating_sub(1),
                        Key::Right => (i + 1).min(keys.len() - 1),
                        Key::Home => 0,
                        Key::End => keys.len() - 1,
                        _ => return false,
                    };
                    if keys[next].choose(s, revision) {
                        tx.focus(format!("route-send-{}", next + 1), true);
                        tx.instant();
                    }
                    true
                }),
            );
        }
        group
    }
}

#[derive(Clone, Copy)]
pub(super) struct Edit {
    pub index: usize,
    pub db: f32,
    pub pre: bool,
    pub revision: u64,
    pub selection: Option<Selection>,
    pub original: Option<SendSlot>,
}

impl Edit {
    pub fn commit(self, s: &mut Studio, source: &Arc<Track>, target: Option<TrackId>) {
        let owner = source.id();
        if !s.routing.editing
            || s.routing.send != self.selection
            || s.song
                .doc()
                .tracks()
                .get(s.track)
                .is_none_or(|t| !Arc::ptr_eq(t, source))
        {
            s.notice = "Channel or send changed; choose the send again".into();
            return;
        }
        let value = target.map(|target| SendSlot {
            target,
            db: self.db,
            pre: self.pre,
        });
        if value == self.original {
            return;
        }
        let intent = Intent {
            revision: self.revision,
            track: owner,
            action: Action::Send {
                index: self.index,
                value,
            },
        };
        // The controller rechecks revision, destination, duplicate and cycle
        // constraints and swaps the plan before publishing one undo entry.
        let mut applied = false;
        s.run(|ctl| {
            ctl.apply_mixer_intent(intent)?;
            applied = true;
            Ok(())
        });
        if applied {
            s.routing.send = Some(Selection { owner, target });
        }
    }

    pub fn controls(
        self,
        p: &Palette,
        source: &Arc<Track>,
        x: f32,
        width: f32,
        target: Option<TrackId>,
    ) -> El {
        let u = p.scale;
        let number = self.index + 1;
        let tap = if self.pre { "Pre" } else { "Post" };
        let owner = source.clone();
        let toggle = Self {
            pre: !self.pre,
            ..self
        };
        let remove = source.clone();
        el().size(width * u, 28. * u)
            .absolute(x, 154. * u)
            .child(
                p.control("route-send-tap", tap, 68., self.pre, move |s| {
                    toggle.commit(s, &owner, target)
                })
                .label(format!("Send {number}: {tap}-fader · toggle tap")),
            )
            .child(
                p.control(
                    "clear-route-1",
                    &format!("Remove send {number}"),
                    width - 74.,
                    false,
                    move |s| self.commit(s, &remove, None),
                )
                .absolute(74. * u, 0.),
            )
    }
}
