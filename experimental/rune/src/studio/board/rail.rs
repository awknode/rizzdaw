//! UIW22 for the existing, responsive board. Rune owns payload capture and
//! scroll; the shared reducer resolves gaps. Only board::reorder edits a slot.
use super::{
    DeviceDrag, DeviceId, DeviceKind, DeviceTarget, Metrics, NodeMenu, Studio, chain, reorder,
};
use crate::workspace_ui::rack_gaps::{
    AUTOSCROLL_BAND, GAP_WIDTH, RackAction, RackGapsHost, RackIntent, RackModel, RackSlot, RackUi,
    SLOT_WIDTH, dispatch_rack,
};
use rune::{DragAutoScroll, El, Key, KeyEvent, PayloadHover, Tx};
use std::sync::{Arc, Weak};

const RACK: &str = "board";
pub(super) const CHOOSER: &str = "wui-rack-board-chooser";
pub(super) const HELP: &str =
    "Left/right choose a gap. Home/End choose first/last. Enter moves, Escape cancels.";

/// The revision alone cannot distinguish another project opened at the same
/// revision. Keep a weak identity, never a second editable chain.
#[derive(Clone)]
pub(crate) struct Binding {
    doc: Weak<rizz_core::Document>,
    revision: u64,
    target: DeviceTarget,
}

impl Binding {
    pub(super) fn new(s: &Studio, target: DeviceTarget) -> Self {
        Self {
            doc: Arc::downgrade(s.song.doc()),
            revision: s.song.ctl.document_revision(),
            target,
        }
    }

    pub(super) fn current(&self, s: &Studio, target: DeviceTarget, locked: bool) -> bool {
        !locked
            && !s.lost
            && self.target == target
            && self.revision == s.song.ctl.document_revision()
            && std::ptr::eq(self.doc.as_ptr(), Arc::as_ptr(s.song.doc()))
            && match target {
                DeviceTarget::Master => true,
                DeviceTarget::Track(id) => s
                    .song
                    .doc()
                    .tracks()
                    .get(s.track)
                    .is_some_and(|t| t.id() == id && !rizz_engine::freeze::is_frozen(t)),
            }
    }
}

// Rune's payload edge pump steps on elapsed frames, including while stationary,
// and re-delivers hover after layout. Don't also step the offset per event.
pub(super) fn scroll(viewport: El, locked: bool) -> El {
    viewport.scroll_drag_auto_scroll(if locked {
        DragAutoScroll::disabled()
    } else {
        DragAutoScroll::default().edge_zone(AUTOSCROLL_BAND)
    })
}

pub(super) fn hover(
    s: &mut Studio,
    target: DeviceTarget,
    event: &PayloadHover,
    locked: bool,
) -> bool {
    if let Some(drag) = event.downcast_ref::<DeviceDrag>() {
        return s.fx.dragging == Some(drag.device) && drag.source.current(s, target, locked);
    }
    // The library is not a chain. Bind its destination on entry; an intervening
    // edit must not silently reinterpret a previously previewed insertion.
    if event.entered() {
        s.fx.board_menu = Some(NodeMenu::Library(Binding::new(s, target)));
    }
    matches!(&s.fx.board_menu, Some(NodeMenu::Library(binding)) if binding.current(s, target, locked))
}

pub(crate) struct Choice {
    source: Binding,
    device: DeviceId,
    model: RackModel,
    ui: RackUi,
    requested: Option<usize>,
}

impl RackGapsHost for Choice {
    fn rack_ui(&self) -> &RackUi {
        &self.ui
    }
    fn rack_ui_mut(&mut self) -> &mut RackUi {
        &mut self.ui
    }
    fn rack_model(&self, key: &str) -> Option<&RackModel> {
        (key == self.model.key).then_some(&self.model)
    }
    fn emit_rack(&mut self, intent: RackIntent) {
        // The keyboard chooser inserts the picked-up slot at a gap. Never
        // interpret Insert as permission to create another instance.
        self.requested = match intent {
            RackIntent::Insert { gap, .. } => Some(gap),
            RackIntent::Reorder { slot, gap, .. } if slot == self.device.to_string() => Some(gap),
            _ => None,
        };
    }
}

impl Choice {
    fn begin(s: &Studio, source: Binding, device: DeviceId) -> Option<Self> {
        let slots = chain(s, source.target)?;
        let index = slots.iter().position(|slot| {
            slot.id() == device && matches!(slot.kind(), DeviceKind::Builtin(_))
        })?;
        let model = RackModel {
            key: RACK.into(),
            revision: source.revision,
            width: GAP_WIDTH + slots.len() as f32 * (SLOT_WIDTH + GAP_WIDTH),
            slots: slots
                .iter()
                .map(|slot| RackSlot {
                    slot_id: slot.id().to_string(),
                    label: match slot.kind() {
                        DeviceKind::Builtin(kind) => kind.label().into(),
                        DeviceKind::Clap { plugin_name, .. } => plugin_name.to_string(),
                    },
                    bypassed: !slot.enabled(),
                    locked: !matches!(slot.kind(), DeviceKind::Builtin(_)),
                })
                .collect(),
        };
        Some(Self {
            source,
            device,
            model,
            ui: RackUi {
                focused_gap: Some(index),
                ..Default::default()
            },
            requested: None,
        })
    }

    fn finish(mut self, s: &mut Studio, action: RackAction) {
        dispatch_rack(&mut self, action);
        if let Some(gap) = self.requested {
            reorder(s, self.source.target, self.device, gap);
        }
    }
}

pub(super) fn release(
    s: &mut Studio,
    target: DeviceTarget,
    drag: &DeviceDrag,
    m: Metrics,
    x: f32,
    locked: bool,
) {
    if !x.is_finite()
        || s.fx.dragging != Some(drag.device)
        || !drag.source.current(s, target, locked)
    {
        return;
    }
    let Some(choice) = Choice::begin(s, drag.source.clone(), drag.device) else {
        return;
    };
    // Affine mapping between gap centers also maps every card midpoint
    // exactly, independent of compact card width and the IN/OUT padding.
    let x = GAP_WIDTH * 0.5 + (x - m.gap_x(0)) * (SLOT_WIDTH + GAP_WIDTH) / m.stride();
    choice.finish(
        s,
        RackAction::DragEnd {
            rack: RACK.into(),
            slot: drag.device.to_string(),
            x,
            revision: drag.source.revision,
        },
    );
}

pub(super) fn chosen_gap(s: &Studio, target: DeviceTarget, locked: bool) -> Option<usize> {
    match &s.fx.board_menu {
        Some(NodeMenu::Gaps(choice))
            if choice.source.current(s, target, locked) && s.fx.device == Some(choice.device) =>
        {
            choice.ui.focused_gap
        }
        _ => None,
    }
}

fn cancel(s: &mut Studio) {
    if matches!(s.fx.board_menu, Some(NodeMenu::Gaps(_))) {
        s.fx.board_menu = None;
    }
}

/// Studio previews Escape before focused controls. Let an active gap choice
/// close first, without swallowing Escape elsewhere on the Devices surface.
pub(crate) fn escape(s: &mut Studio, tx: &mut Tx) -> bool {
    let Some(NodeMenu::Gaps(choice)) = &s.fx.board_menu else {
        return false;
    };
    let node = format!("board-node-{}", choice.device);
    cancel(s);
    tx.focus(node.clone(), true);
    tx.scroll_into_view_in("fx-board-strip", node);
    tx.instant();
    true
}

fn choose(s: &mut Studio, tx: &mut Tx, source: &Binding, device: DeviceId, key: &Key) {
    let target = source.target;
    if !source.current(s, target, false) || s.fx.dragging.is_some() {
        return;
    }
    let mut choice = match s.fx.board_menu.take() {
        Some(NodeMenu::Gaps(choice)) => {
            if choice.device != device
                || s.fx.device != Some(device)
                || !choice.source.current(s, target, false)
            {
                return;
            }
            if *key == Key::Enter {
                choice.finish(
                    s,
                    RackAction::GapConfirm {
                        rack: RACK.into(),
                        revision: source.revision,
                    },
                );
                tx.focus(format!("board-node-{device}"), true);
                tx.scroll_into_view_in("fx-board-strip", format!("board-node-{device}"));
                tx.instant();
                return;
            }
            choice
        }
        None => {
            let Some(mut choice) = Choice::begin(s, source.clone(), device) else {
                return;
            };
            // Start on the near side of the picked-up card in the requested direction.
            if *key == Key::Right {
                choice.ui.focused_gap = choice.ui.focused_gap.map(|i| i + 1);
            }
            if s.fx.device != Some(device) {
                s.fx.select(Some(device));
            }
            s.fx.reveal = None;
            choice
        }
        other => {
            s.fx.board_menu = other;
            return;
        }
    };
    let count = choice.model.slots.len() as i32;
    let dir = match key {
        Key::Left => -1,
        Key::Right => 1,
        Key::Home => -count,
        Key::End => count,
        _ => 0,
    };
    dispatch_rack(
        &mut choice,
        RackAction::GapKey {
            rack: RACK.into(),
            dir,
            revision: source.revision,
        },
    );
    if let Some(gap) = choice.ui.focused_gap {
        tx.focus(CHOOSER, true);
        tx.scroll_into_view_in("fx-board-strip", format!("wui-rack-board-gap-{gap}"));
        s.fx.board_menu = Some(NodeMenu::Gaps(choice));
        tx.instant();
    }
}

pub(super) fn keys(
    face: El,
    s: &Studio,
    target: DeviceTarget,
    device: DeviceId,
    chooser: bool,
) -> El {
    let source = Binding::new(s, target);
    let press = source.clone();
    let face = if chooser {
        face.on_press(move |s: &mut Studio, tx: &mut Tx| choose(s, tx, &press, device, &Key::Enter))
            .on_focus_change(|s: &mut Studio, focused, _| {
                if !focused {
                    cancel(s)
                }
            })
    } else {
        face
    };
    face.on_key_preview(move |s: &mut Studio, ev: &KeyEvent, tx| {
        if ev.key == Key::Escape {
            return super::escape(s, tx);
        }
        if ev.mods.cmd
            || ev.mods.alt
            || !(matches!(ev.key, Key::Left | Key::Right | Key::Home | Key::End)
                || chooser && ev.key == Key::Enter)
        {
            return false;
        }
        choose(s, tx, &source, device, &ev.key);
        true
    })
}
