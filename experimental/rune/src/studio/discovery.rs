//! Workspace sound palette. Browsing only moves a local cursor. An explicit
//! review binds one catalogue item to one existing track and history revision.

#[path = "discovery/panel.rs"]
mod panel;
#[cfg(test)]
#[path = "discovery/tests.rs"]
mod tests;

use std::{
    cell::RefCell,
    sync::{Arc, Weak},
};

use rizz_core::{BuiltinKind, DeviceKind, Document, Track, TrackId, edit::DeviceTarget};
use rizz_dsp::forge::presets;
use rizzdaw_rune::controller::{Controller, forge as model};
use rune::TextEdit;

use super::{Studio, browser_forge, forge, workspace};
pub(crate) use panel::view;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Category {
    All,
    Forge,
    #[cfg(feature = "manifold-experimental")]
    Strings,
    Effects,
}

impl Category {
    const TABS: &'static [Self] = &[
        Self::All,
        Self::Forge,
        #[cfg(feature = "manifold-experimental")]
        Self::Strings,
        Self::Effects,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Forge => "Forge",
            #[cfg(feature = "manifold-experimental")]
            Self::Strings => "Strings",
            Self::Effects => "Effects",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Forge(&'static str),
    #[cfg(feature = "manifold-experimental")]
    Strings(&'static str),
    Effect(BuiltinKind),
}

impl Item {
    fn category(self) -> Category {
        match self {
            Self::Forge(_) => Category::Forge,
            #[cfg(feature = "manifold-experimental")]
            Self::Strings(_) => Category::Strings,
            Self::Effect(_) => Category::Effects,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Forge(name) => name,
            #[cfg(feature = "manifold-experimental")]
            Self::Strings(name) => name,
            Self::Effect(kind) => kind.label(),
        }
    }

    fn detail(self) -> String {
        match self {
            Self::Forge(name) => presets::find(name).map_or_else(
                || "Unavailable".into(),
                |p| {
                    format!(
                        "{} · {} · {} · {}",
                        p.bank,
                        p.genre,
                        p.character,
                        browser_forge::key_range_name(p)
                    )
                },
            ),
            #[cfg(feature = "manifold-experimental")]
            Self::Strings(_) => "Factory preset · review the draft in Strings".into(),
            Self::Effect(kind) => format!(
                "Built-in insert · {} parameters",
                rizz_dsp::builtin_params(kind).len()
            ),
        }
    }

    fn action(self) -> &'static str {
        match self {
            Self::Forge(_) => "Apply to MIDI",
            #[cfg(feature = "manifold-experimental")]
            Self::Strings(_) => "Stage draft",
            Self::Effect(_) => "Append effect",
        }
    }
}

fn results(category: Category, query: &str) -> Vec<Item> {
    let mut items = Vec::new();
    if matches!(category, Category::All | Category::Forge) {
        items.extend(
            browser_forge::filtered(query, "", "", "", "")
                .into_iter()
                .map(|p| Item::Forge(p.name)),
        );
    }
    let needle = query.to_lowercase();
    let matches = |label: &str| {
        let label = label.to_lowercase();
        needle.split_whitespace().all(|word| label.contains(word))
    };
    #[cfg(feature = "manifold-experimental")]
    if matches!(category, Category::All | Category::Strings) {
        items.extend(
            rizz_manifold_instrument::FACTORY_PRESETS
                .into_iter()
                .filter(|p| {
                    matches(p.name)
                        && crate::manifold::descriptor::parse_core_state(p.state_json).is_ok()
                })
                .map(|p| Item::Strings(p.name)),
        );
    }
    if matches!(category, Category::All | Category::Effects) {
        items.extend(
            rizz_dsp::available_builtins()
                .filter(|k| matches(k.label()))
                .map(Item::Effect),
        );
    }
    items
}

/// A callback can outlive its workspace tab, even if the same tab is reopened
/// with identical text, selection and document. Never recycle that authority.
#[derive(Clone, Default)]
struct Mount(Arc<()>);

impl Mount {
    fn current(&self, s: &Studio) -> bool {
        Arc::ptr_eq(&self.0, &s.discovery.mount.0)
            && workspace::mounted(s, workspace::Panel::Sounds)
    }
}

pub(crate) struct State {
    mount: Mount,
    destination: Option<TrackId>,
    query: TextEdit,
    filtered: String,
    category: Category,
    rows: Vec<Item>,
    cursor: usize,
    wheel: f32,
    review: Option<Arc<Ticket>>,
    midi: RefCell<Option<(Weak<Track>, bool)>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            mount: Mount::default(),
            destination: None,
            query: TextEdit::default(),
            filtered: String::new(),
            category: Category::All,
            rows: results(Category::All, ""),
            cursor: 0,
            wheel: 0.,
            review: None,
            midi: RefCell::default(),
        }
    }
}

impl State {
    fn selected(&self) -> Option<Item> {
        self.rows.get(self.cursor).copied()
    }

    fn filter(&mut self, category: Category) {
        let selected = self.selected();
        self.category = category;
        self.filtered.clone_from(&self.query.text);
        self.rows = results(category, &self.query.text);
        self.cursor = self
            .rows
            .iter()
            .position(|row| Some(*row) == selected)
            .unwrap_or(0);
        self.wheel = 0.;
        self.review = None;
    }

    fn move_to(&mut self, index: usize) {
        self.cursor = index.min(self.rows.len().saturating_sub(1));
        self.review = None;
    }

    // Decoding every clip on every frame would make a large MIDI track
    // expensive to browse. Only cache the immutable track's own eligibility.
    fn forge_target(&self, track: &Arc<Track>) -> bool {
        let mut cached = self.midi.borrow_mut();
        if let Some((old, eligible)) = &*cached
            && old.as_ptr() == Arc::as_ptr(track)
        {
            return *eligible;
        }
        let eligible = !track
            .devices()
            .iter()
            .any(|slot| matches!(slot.kind(), DeviceKind::Clap { .. }))
            && match model::read_forge_slot(track) {
                Ok(Some(slot)) => slot.enabled && !slot.opaque && model::live_midi(track),
                Ok(None) => {
                    !track.clips().is_empty()
                        && track
                            .clips()
                            .iter()
                            .all(|clip| Controller::editable_midi_grid(track, clip).is_ok())
                }
                Err(_) => false,
            };
        *cached = Some((Arc::downgrade(track), eligible));
        eligible
    }
}

/// Do not keep an entire old project alive while the palette is hidden.
struct Ticket {
    mount: Mount,
    doc: Weak<Document>,
    revision: u64,
    owner: TrackId,
    item: Item,
    category: Category,
    query: String,
}

impl Ticket {
    fn capture(s: &Studio) -> Result<Self, &'static str> {
        if !workspace::mounted(s, workspace::Panel::Sounds) {
            return Err("Open Sounds to review");
        }
        if s.discovery.query.text != s.discovery.filtered {
            return Err("Search changed");
        }
        let item = s.discovery.selected().ok_or("No matching sound")?;
        let track = s.song.doc().tracks().get(s.track).ok_or("Select a track")?;
        let ctl = &s.song.ctl;
        if ctl.extensions().newer_schema.is_some()
            || ctl.track_locked(track.id()).unwrap_or(true)
            || rizz_engine::freeze::is_frozen(track)
        {
            return Err("Select an editable, unfrozen track");
        }
        if s.lost {
            return Err("Restore audio before editing");
        }
        if ctl.undo_stack().in_gesture()
            || ctl.plugin_changes_pending()
            || s.automation.active()
            || s.record.active()
            || s.midiin.active()
        {
            return Err("Finish the active edit or recording first");
        }
        if forge::pending(s) || forge::editing(s) || s.forge.replace.is_some() {
            return Err("Finish the Forge editor or print first");
        }
        #[cfg(feature = "manifold-experimental")]
        if crate::native_part::discovery::busy(s) {
            return Err("Finish the Strings draft or print first");
        }
        match item {
            Item::Forge(name) => {
                if presets::find(name).is_none() {
                    return Err("Preset unavailable");
                }
                if !s.discovery.forge_target(track) {
                    return Err("Select an editable MIDI phrase or live Forge track");
                }
            }
            #[cfg(feature = "manifold-experimental")]
            Item::Strings(_) => {
                if !crate::native_part::discovery::eligible(s) {
                    return Err("Select a live Strings track");
                }
            }
            Item::Effect(kind) if !rizz_dsp::available_builtins().any(|k| k == kind) => {
                return Err("Effect unavailable");
            }
            Item::Effect(_) => (),
        }
        Ok(Self {
            mount: s.discovery.mount.clone(),
            doc: Arc::downgrade(s.song.doc()),
            revision: ctl.document_revision(),
            owner: track.id(),
            item,
            category: s.discovery.category,
            query: s.discovery.query.text.clone(),
        })
    }

    fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.mount.0, &other.mount.0)
            && self.doc.ptr_eq(&other.doc)
            && self.revision == other.revision
            && self.owner == other.owner
            && self.item == other.item
            && self.category == other.category
            && self.query == other.query
    }

    fn activate(self: &Arc<Self>, s: &mut Studio, confirm: bool) {
        if !self.mount.current(s) {
            return;
        }
        // Even a new review of the very same item has a different token.
        if confirm
            && !s
                .discovery
                .review
                .as_ref()
                .is_some_and(|old| Arc::ptr_eq(old, self))
        {
            return;
        }
        let Some(current) = Self::capture(s).ok().filter(|current| self.same(current)) else {
            sync(s);
            s.notice = "Sound or destination changed · review again".into();
            return;
        };
        if !confirm {
            if s.discovery.review.is_none() {
                s.discovery.review = Some(Arc::new(current));
            }
            return;
        }
        s.discovery.review = None;
        #[cfg(feature = "manifold-experimental")]
        if let Item::Strings(name) = self.item {
            s.notice = match crate::native_part::discovery::stage(s, name) {
                Ok(()) => format!("{name} · open Strings to apply or cancel"),
                Err(reason) => reason.into(),
            };
            return;
        }
        s.run(|ctl| {
            anyhow::ensure!(
                self.doc.as_ptr() == Arc::as_ptr(ctl.project())
                    && self.revision == ctl.document_revision(),
                "Destination changed · review again"
            );
            match self.item {
                Item::Forge(name) => ctl.assign_live_preset(self.owner, name),
                Item::Effect(kind) => {
                    let index = ctl
                        .project()
                        .track(self.owner)
                        .ok_or_else(|| anyhow::anyhow!("Missing track"))?
                        .devices()
                        .len();
                    ctl.insert_builtin(DeviceTarget::Track(self.owner), index, kind)
                        .map(drop)
                }
                #[cfg(feature = "manifold-experimental")]
                Item::Strings(_) => anyhow::bail!("Use the Strings draft editor"),
            }
        });
        if s.notice.is_empty() {
            if matches!(self.item, Item::Forge(_)) {
                crate::browser::stop_preview(s);
            }
            s.notice = format!(
                "{} · {}",
                self.item.name(),
                s.song.doc().tracks()[s.track].name()
            );
        }
    }
}

pub(crate) fn interrupt(s: &mut Studio) {
    s.discovery.mount = Mount::default();
    s.discovery.wheel = 0.;
    s.discovery.review = None;
}

pub(crate) fn sync(s: &mut Studio) -> bool {
    // A → B → A is a new destination even when the document never changed.
    // Invalidate unarmed Review handlers as well as the armed confirmation.
    let destination = s.song.doc().tracks().get(s.track).map(|track| track.id());
    let moved = destination != s.discovery.destination;
    if moved {
        interrupt(s);
        s.discovery.destination = destination;
    }
    if s.discovery.filtered != s.discovery.query.text {
        s.discovery.filter(s.discovery.category);
        return true;
    }
    let stale = s
        .discovery
        .review
        .as_ref()
        .is_some_and(|old| !Ticket::capture(s).is_ok_and(|ticket| old.same(&ticket)));
    if stale {
        s.discovery.review = None;
    }
    moved || stale
}
