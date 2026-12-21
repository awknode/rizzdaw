//! R-11: one synthetic clip and one local review at a time. No Link or editor.

#![forbid(unsafe_code)]

use model::{Action, Receipt, Review};
use rizzdaw_rune::design::{
    CAPTION, CONTROL_H, Direction, HAIRLINE, LABEL, NUMBER, SECTION, TITLE, Tokens,
};
use rune::tok::space::{S1, S2, S3, S6};
use rune::{AppSpec, Cx, El, ScrollSpec, Tx, WakeKey, col, row, text};

fn main() {
    rune::run(AppSpec::<Review> {
        min_size: Some((420.0, 400.0)),
        poll: Some(poll),
        scenes: &[
            ("pending", |s| s.example(&[])),
            ("applied", |s| s.example(&[Action::Accept])),
            ("rejected", |s| s.example(&[Action::Reject])),
            ("expired", |s| s.example(&[Action::Expire])),
            ("conflict", |s| s.example(&[Action::Edit])),
            ("stale", |s| s.example(&[Action::Edit, Action::Undo])),
            ("duplicate", |s| {
                s.example(&[Action::Accept, Action::Undo, Action::Duplicate])
            }),
        ],
        ..AppSpec::new(
            "RizzDAW / Offline review example",
            (780.0, 640.0),
            Review::default,
            view,
        )
    });
}

fn poll(s: &mut Review, now: f64, tx: &mut Tx) -> bool {
    const CLOCK: WakeKey = WakeKey::new(1);
    let changed = s.tick(now);
    if let Some(next) = s.next_tick() {
        tx.wake_at_key(CLOCK, next);
    } else {
        tx.cancel_wake(CLOCK);
    }
    changed
}

fn view(s: &Review, cx: &mut Cx<Review>) -> El {
    let t = Direction::Precision.tokens();
    let reduced = cx.system_reduced_motion();
    cx.reduced_motion(reduced);
    let heading = col()
        .gap(S1)
        .child(
            text("RIZZDAW    /    OFFLINE EXAMPLE")
                .font(NUMBER)
                .color(t.accent),
        )
        .child(
            text("Clip gain review")
                .role("heading")
                .level(1)
                .font(TITLE)
                .color(t.text),
        )
        .child(
            text("Simulated decisions only. No connection, project edits or audio preview.")
                .wrap()
                .font(LABEL)
                .color(t.secondary),
        );

    let mut values = row().flex_wrap().gap(S2);
    for (label, db) in [
        ("Before", model::BEFORE),
        ("Proposed", model::AFTER),
        ("Current", s.gain),
    ] {
        values = values.child(
            col()
                .key(label)
                .grow(1.0)
                .gap(S1)
                .padding(S3)
                .radius(t.control_radius)
                .fill(t.raised)
                .child(text(label).font(LABEL).color(t.secondary))
                .child(
                    text(format!("{db} dB"))
                        .font(TITLE)
                        .color(if label == "Proposed" {
                            t.accent
                        } else {
                            t.text
                        }),
                ),
        );
    }
    let mut facts = row()
        .flex_wrap()
        .gap(S3)
        .child(
            text(format!("Expected revision {}", model::BASE))
                .font(NUMBER)
                .color(t.secondary),
        )
        .child(
            text(format!("Current revision {}", s.revision))
                .font(NUMBER)
                .color(t.text),
        );
    if s.receipt == Receipt::Pending {
        facts = facts.child(
            text(format!("{} s left", s.remaining))
                .font(NUMBER)
                .color(t.warning),
        );
    }
    let accent = match s.receipt {
        Receipt::Applied(_) => t.ok,
        Receipt::Stale | Receipt::Expired => t.warning,
        _ => t.text,
    };
    let proposal = panel(t, "Example target")
        .child(
            text("Track 02   /   Clip 07   /   Bars 5–8")
                .wrap()
                .font(SECTION)
                .color(t.text),
        )
        .child(
            text("Absolute gain for the whole clip. Names, paths and identifiers are redacted.")
                .wrap()
                .font(CAPTION)
                .color(t.secondary),
        )
        .child(values)
        .child(facts)
        .child(
            text(s.summary())
                .key("receipt")
                .role("status")
                .font(LABEL)
                .color(accent)
                .wrap(),
        )
        .child(
            row()
                .gap(S2)
                .flex_wrap()
                .child(button(
                    s,
                    t,
                    if s.receipt == Receipt::Idle {
                        "Start example"
                    } else {
                        "New example"
                    },
                    Action::Start,
                ))
                .child(button(s, t, "Reject example", Action::Reject))
                .child(button(s, t, "Accept example", Action::Accept)),
        );

    let mut tools = row().gap(S2).flex_wrap();
    for (label, action) in [
        ("Simulate edit", Action::Edit),
        ("Undo example", Action::Undo),
        ("Expire now", Action::Expire),
        ("Check duplicate", Action::Duplicate),
        ("Check ID conflict", Action::Conflict),
    ] {
        tools = tools.child(button(s, t, label, action));
    }
    let checks = panel(t, "Fixture controls")
        .child(text("Fixture controls").font(SECTION).color(t.text))
        .child(tools)
        .child(
            text(s.note)
                .key("check-result")
                .role("status")
                .font(LABEL)
                .color(t.secondary)
                .wrap(),
        );
    let content = col()
        .gap(S3)
        .padding(S6)
        .child(heading)
        .child(proposal)
        .child(checks)
        .child(
            text("Tab moves focus. Space or Enter activates the focused control.")
                .font(CAPTION)
                .color(t.secondary)
                .wrap(),
        );
    let page = col()
        .key("review")
        .w_full()
        .h_full()
        .fill(t.background)
        .scroll(ScrollSpec::default())
        .child(content);
    if reduced {
        page.instant_changes()
    } else {
        page
    }
}

fn panel(t: Tokens, name: &'static str) -> El {
    col()
        .key(name)
        .role("group")
        .label(name)
        .gap(S3)
        .padding(t.inset)
        .radius(t.panel_radius)
        .border(HAIRLINE, t.stroke)
        .fill(t.panel)
}

fn button(s: &Review, t: Tokens, label: &'static str, action: Action) -> El {
    let enabled = s.enabled(action);
    let primary = enabled && matches!(action, Action::Start | Action::Accept);
    let ink = if primary {
        t.background
    } else if enabled {
        t.text
    } else {
        t.secondary
    };
    let face = row()
        .key(label)
        .role("button")
        .label(label)
        .h(CONTROL_H)
        .px(S3)
        .center()
        .radius(t.control_radius)
        .border(HAIRLINE, if primary { t.accent } else { t.stroke })
        .fill(if primary {
            t.accent
        } else if enabled {
            t.raised
        } else {
            t.panel
        })
        .child(text(label).font(LABEL).color(ink));
    if !enabled {
        return face.disabled(true);
    }
    let example = s.example_id;
    t.interactive(face)
        .press_on_return()
        .on_press(move |s: &mut Review, tx: &mut Tx| {
            s.dispatch(example, action, tx.clock());
        })
}

mod model {
    pub const BEFORE: i8 = -2;
    pub const AFTER: i8 = -3;
    pub const BASE: u64 = 42;
    const REVIEW_SECONDS: u32 = 120;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Receipt {
        Idle,
        Pending,
        Applied(u64),
        Rejected,
        Expired,
        Stale,
    }

    #[derive(Clone, Copy)]
    pub enum Action {
        Start,
        Accept,
        Reject,
        Edit,
        Undo,
        Expire,
        Duplicate,
        Conflict,
    }

    // The target and baseline are fixed. Only numeric example data can reach the view.
    pub struct Review {
        pub example_id: u64,
        pub receipt: Receipt,
        pub revision: u64,
        pub gain: i8,
        pub note: &'static str,
        pub remaining: u32,
        deadline: f64,
    }

    impl Default for Review {
        fn default() -> Self {
            Self {
                example_id: 0,
                receipt: Receipt::Idle,
                revision: BASE,
                gain: BEFORE,
                note: "Start an example to try a local edit, undo or duplicate request.",
                remaining: 0,
                deadline: 0.0,
            }
        }
    }

    impl Review {
        pub fn example(&mut self, actions: &[Action]) {
            self.dispatch(self.example_id, Action::Start, 0.0);
            for &action in actions {
                self.dispatch(self.example_id, action, 0.0);
            }
        }

        pub fn summary(&self) -> String {
            match self.receipt {
                Receipt::Idle => {
                    "No active review. Start a 120-second example to decide locally.".into()
                }
                Receipt::Pending => {
                    "Pending — accept or reject this example before it expires.".into()
                }
                Receipt::Applied(rev) => {
                    format!("Accepted — applied to example revision {rev}. Audio unavailable.")
                }
                Receipt::Rejected => "Rejected — the example gain is unchanged.".into(),
                Receipt::Expired => {
                    "Expired — no change. Start a new example to review again.".into()
                }
                Receipt::Stale if self.gain == BEFORE => {
                    "Stale after undo — the gain matches again, but the revision changed.".into()
                }
                Receipt::Stale => {
                    "Stale — revision conflict. This proposal cannot be applied.".into()
                }
            }
        }

        pub fn enabled(&self, action: Action) -> bool {
            match action {
                Action::Start => self.receipt != Receipt::Pending,
                Action::Accept | Action::Reject | Action::Edit | Action::Expire => {
                    self.receipt == Receipt::Pending
                }
                Action::Undo => self.gain != BEFORE,
                Action::Duplicate | Action::Conflict => self.receipt != Receipt::Idle,
            }
        }

        pub fn next_tick(&self) -> Option<f64> {
            (self.receipt == Receipt::Pending)
                .then(|| self.deadline - f64::from(self.remaining - 1))
        }

        // Revalidate even if the decision arrives before the next timer wake.
        pub fn tick(&mut self, now: f64) -> bool {
            if self.receipt != Receipt::Pending {
                return false;
            }
            let previous = self.remaining;
            self.remaining = (self.deadline - now).ceil() as u32;
            if self.remaining == 0 {
                self.receipt = Receipt::Expired;
                self.note = "The review window closed. A duplicate cannot renew it.";
            } else if self.revision != BASE {
                self.receipt = Receipt::Stale;
            }
            self.remaining != previous || self.receipt != Receipt::Pending
        }

        pub fn dispatch(&mut self, example: u64, action: Action, now: f64) {
            if example != self.example_id {
                return;
            }
            self.tick(now);
            if !self.enabled(action) {
                return;
            }
            match action {
                Action::Start => {
                    *self = Self {
                        example_id: example + 1,
                        receipt: Receipt::Pending,
                        deadline: now + f64::from(REVIEW_SECONDS),
                        remaining: REVIEW_SECONDS,
                        note: "Simulate an edit, then undo it to test a revision conflict.",
                        ..Self::default()
                    };
                }
                Action::Accept => {
                    self.gain = AFTER;
                    self.revision += 1;
                    self.receipt = Receipt::Applied(self.revision);
                    self.note = "Undo restores the old gain without reopening the receipt.";
                }
                Action::Reject => {
                    self.receipt = Receipt::Rejected;
                    self.note = "This decision is final for this example.";
                }
                Action::Edit => {
                    self.gain = -4;
                    self.revision += 1;
                    self.tick(now);
                    self.note = "Local example edit: -4 dB. Undo restores the previous value.";
                }
                Action::Undo => {
                    self.gain = BEFORE;
                    self.revision += 1;
                    self.note = "Undone. The original receipt still stands. Try Check duplicate.";
                }
                Action::Expire => {
                    self.tick(self.deadline);
                }
                Action::Duplicate => self.check_request(AFTER),
                Action::Conflict => self.check_request(-6),
            }
        }

        // Same example ID and fixed target/revision. Never dispatch an edit from a retry.
        fn check_request(&mut self, gain: i8) {
            self.note = if gain == AFTER {
                "Duplicate — same receipt. No replay or deadline extension."
            } else {
                "ID conflict — same ID with a different gain (-6 dB). Request refused."
            };
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use Action::*;

        #[test]
        fn requires_explicit_start_and_does_not_extend_on_duplicate() {
            let mut s = Review::default();
            for action in [Accept, Reject, Undo, Edit, Expire, Duplicate, Conflict] {
                s.dispatch(0, action, 0.0);
            }
            assert_eq!((s.receipt, s.next_tick()), (Receipt::Idle, None));
            s.dispatch(0, Start, 7.5);
            assert_eq!((s.remaining, s.next_tick()), (120, Some(8.5)));
            s.dispatch(1, Duplicate, 127.499);
            assert_eq!((s.remaining, s.next_tick()), (1, Some(127.5)));
            // No intervening poll: dispatch itself must enforce the inclusive deadline.
            s.dispatch(1, Accept, 127.5);
            assert_eq!((s.receipt, s.next_tick()), (Receipt::Expired, None));
            assert_eq!((s.gain, s.revision), (-2, 42));
        }

        #[test]
        fn edit_and_undo_still_conflict_even_when_the_values_match() {
            let mut s = Review::default();
            s.example(&[Edit]);
            assert_eq!((s.gain, s.revision), (-4, 43));
            assert!(s.summary().contains("revision conflict"));
            s.dispatch(1, Undo, 1.0);
            s.dispatch(1, Accept, 2.0);
            assert_eq!((s.gain, s.revision, s.receipt), (-2, 44, Receipt::Stale));
            assert!(s.summary().contains("Stale after undo"));
            assert!(!s.enabled(Undo));
        }

        #[test]
        fn accepted_once_and_receipt_survives_undo_and_duplicate() {
            let mut s = Review::default();
            s.example(&[Conflict]);
            assert!(s.note.contains("ID conflict"));
            assert_eq!((s.gain, s.revision, s.receipt), (-2, 42, Receipt::Pending));
            s.dispatch(1, Accept, 119.99);
            assert_eq!((s.gain, s.revision), (-3, 43));
            for action in [Accept, Undo, Duplicate, Accept, Reject] {
                s.dispatch(1, action, 121.0);
            }
            assert_eq!(
                (s.gain, s.revision, s.receipt),
                (-2, 44, Receipt::Applied(43))
            );
            assert!(s.note.contains("Duplicate"));
            assert_eq!(s.next_tick(), None);
        }

        #[test]
        fn closed_receipt_cannot_be_replayed_into_the_next_example() {
            for (close, receipt) in [(Reject, Receipt::Rejected), (Expire, Receipt::Expired)] {
                let mut s = Review::default();
                s.example(&[close, Duplicate, Accept]);
                assert_eq!((s.gain, s.revision, s.receipt), (-2, 42, receipt));
                s.dispatch(1, Start, 1.0);
                s.dispatch(1, Accept, 2.0);
                assert_eq!((s.gain, s.revision, s.receipt), (-2, 42, Receipt::Pending));
                s.dispatch(2, Reject, 2.0);
                assert_eq!(s.receipt, Receipt::Rejected);
            }
        }
    }
}
