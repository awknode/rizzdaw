//! Compare gestures are scoped to the rendered editor, applied document and
//! draft revision. DraftCompare alone owns the patch and inspection phase.
use super::{Dock, Editor, Studio, compare_begin, compare_restore};
use rune::{El, Tx, row};

pub(super) struct Session {
    identity: u64,
    #[cfg(feature = "workspace-experimental")]
    ui: crate::workspace_ui::compare::CompareUi,
}

impl Default for Session {
    fn default() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            identity: NEXT.fetch_add(1, Ordering::Relaxed),
            #[cfg(feature = "workspace-experimental")]
            ui: Default::default(),
        }
    }
}

pub(super) fn key(e: &Editor) -> String {
    format!(
        "forge-ab-{}-{}-{}-{}",
        e.comparison.identity,
        e.source_revision,
        e.draft.edit_revision(),
        e.compare.compare_revision()
    )
}

pub(super) fn bind(e: &Editor, dock: &Dock, face: El, restore: bool) -> El {
    let control = if restore {
        "forge-compare-restore"
    } else {
        "forge-compare"
    };
    let binding = key(e);
    let scope = binding.clone();
    let revision = e.draft.edit_revision();
    let button = dock.button(face, control, move |s, tx| {
        activate(s, tx, &scope, revision, restore);
    });
    // A keyed parent also retires an already held pointer when Rune rebuilds
    // a same-name button for another draft. Keep the inner focus key stable.
    row().key(binding).child(button)
}

pub(super) fn activate(s: &mut Studio, tx: &mut Tx, scope: &str, revision: u64, restore: bool) {
    let Some(e) = s.forge.editor.as_ref() else {
        return;
    };
    let target = e.draft.target();
    if !e.current(s)
        || e.submitted
        || (!restore && (!e.writable(s, target) || super::super::control_edit_active(s)))
    {
        return;
    }
    #[cfg(feature = "workspace-experimental")]
    {
        use crate::workspace_ui::compare::{
            CompareAction, CompareHost, CompareIntent, CompareModel, CompareUi, reduce,
        };
        struct Host<'a> {
            model: CompareModel,
            ui: &'a mut CompareUi,
        }
        impl CompareHost for Host<'_> {
            fn compare_ui(&self) -> &CompareUi {
                self.ui
            }
            fn compare_ui_mut(&mut self) -> &mut CompareUi {
                self.ui
            }
            fn compare_model(&self, name: &str) -> Option<&CompareModel> {
                (self.model.key == name).then_some(&self.model)
            }
            fn emit_compare(&mut self, _: CompareIntent) {
                unreachable!("reducer returns the intent")
            }
        }
        let model = CompareModel {
            key: key(e),
            unavailable_reason: (!e.draft.dirty()).then(|| "No draft changes".into()),
            active: e.compare.comparing(),
            revision: e.draft.edit_revision(),
        };
        let compare = scope.to_owned();
        let action = if restore {
            CompareAction::Restore { compare, revision }
        } else {
            CompareAction::Begin { compare, revision }
        };
        let Some(e) = s.forge.editor.as_mut() else {
            return;
        };
        let mut host = Host {
            model,
            ui: &mut e.comparison.ui,
        };
        match reduce(&mut host, action).as_slice() {
            [CompareIntent::BeginCompare { .. }] => compare_begin(s, target, tx),
            [CompareIntent::RestoreOriginal { .. }] => compare_restore(s, target, tx),
            _ => {}
        }
    }
    #[cfg(not(feature = "workspace-experimental"))]
    if key(e) == scope && revision == e.draft.edit_revision() && restore == e.compare.comparing() {
        if restore {
            compare_restore(s, target, tx);
        } else {
            compare_begin(s, target, tx);
        }
    }
}
