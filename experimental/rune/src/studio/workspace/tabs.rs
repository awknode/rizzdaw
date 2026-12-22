//! Compose has a single-row header. Only the faces scroll; the overflow
//! button stays put and its chooser belongs to the window's overlay layer.
use super::{Studio, active, ui};
use crate::design::{CAPTION, LABEL, Tokens};
use rune::tok::space::S2;
use rune::{Align, El, HasPopup, Key, ScrollSpec, Side, Tx, col, el, row, text};

const TRIGGER: &str = "wui-overflow";
const LIST: &str = "wui-overflow-list";
const SLOT: f32 = 48.;
const ITEM: f32 = 28.;

fn budget(width: f32) -> f32 {
    // Zero means unbounded to UIW36. Always reveal at least the focused face.
    (width - SLOT - 2. * S2).floor().max(1.)
}

fn window(chrome: &ui::State, width: f32) -> (usize, usize) {
    let measured = chrome.strip_width;
    let available = if measured > 0. {
        measured.min(budget(width))
    } else {
        budget(width)
    };
    ui::strip::visible_window_width(&chrome.tabs, chrome.focus, available)
}

fn dismiss(s: &mut Studio, tx: &mut Tx) {
    s.workspace.chrome.overflow_open = false;
    tx.focus(TRIGGER, true);
    tx.instant();
}

pub(super) fn escape(s: &mut Studio, tx: &mut Tx) -> bool {
    if !s.workspace.chrome.overflow_open {
        return false;
    }
    dismiss(s, tx);
    true
}

fn select(s: &mut Studio, tx: &mut Tx, key: &str) {
    let chrome = &s.workspace.chrome;
    if !active(s)
        || !chrome.overflow_open
        || !chrome
            .tabs
            .iter()
            .any(|tab| tab.key == key && tab.disabled.is_none())
    {
        return;
    }
    // ClickTab moves the strip window and applies the same disabled-tab and
    // Studio activation gates for both pointer and keyboard selection.
    s.workspace.chrome.overflow_open = false;
    ui::dispatch(s, ui::Action::ClickTab(key.to_owned()));
    tx.focus_when_shown(format!("wui-tab-{key}"), true);
    tx.instant();
}

fn popup(chrome: &ui::State, t: Tokens, (start, end): (usize, usize)) -> El {
    let mut keys = Vec::new();
    let mut items = col();
    for tab in chrome.tabs[..start].iter().chain(&chrome.tabs[end..]) {
        let key = tab.key.clone();
        keys.push(key.clone());
        let disabled = tab.disabled.is_some();
        let mut item = row()
            .key(format!("wui-of-{key}"))
            .role("menuitem")
            .label(tab.title.clone())
            .aria_disabled(disabled)
            .focusable(true)
            .focus_fill(t.accent.alpha(0.2))
            .hover_fill(t.raised)
            .radius(4.)
            .h(ITEM)
            .min_h(ITEM)
            .px(S2)
            .center_y()
            .child(
                text(tab.title.clone())
                    .key(format!("wui-of-label-{key}"))
                    .font(LABEL)
                    .color(if disabled { t.secondary } else { t.text }),
            );
        if let Some(reason) = &tab.disabled {
            item = item.help(reason.clone());
        }
        items = items.child(item.on_press(move |s: &mut Studio, tx: &mut Tx| select(s, tx, &key)));
    }
    let first = format!("wui-of-{}", keys[0]);
    let height = ITEM * keys.len().min(8) as f32 + 2. * S2;
    col()
        .key(LIST)
        .role("menu")
        .label("Hidden editor tabs")
        .a11y_modal()
        .modal_tx(true, dismiss)
        .size(196., height)
        .padding(S2)
        .fill(t.panel)
        .border(1., t.stroke)
        .radius(6.)
        .scroll(ScrollSpec::default())
        .anchored_fit(TRIGGER, Side::Bottom, Align::Start, 3.)
        .anchored_round()
        .on_mount(move |_: &mut Studio, tx| tx.focus(first.clone(), true))
        .on_key_preview(move |s: &mut Studio, ev, tx| {
            if ev.mods.alt || ev.mods.cmd || ev.mods.ctrl || ev.mods.logo {
                return false;
            }
            if ev.key == Key::Escape {
                return escape(s, tx);
            }
            let current = tx
                .focused()
                .and_then(|id| id.strip_prefix("wui-of-"))
                .and_then(|key| keys.iter().position(|k| k == key));
            let count = keys.len();
            if ev.key == Key::Enter || matches!(&ev.key, Key::Text(k) if k == " ") {
                if let Some(index) = current {
                    select(s, tx, &keys[index]);
                }
                return true;
            }
            let next = match ev.key {
                Key::Home => 0,
                Key::End => count - 1,
                Key::Up | Key::Down | Key::Tab => {
                    let back = ev.key == Key::Up || (ev.key == Key::Tab && ev.mods.shift);
                    if back {
                        (current.unwrap_or(0) + count - 1) % count
                    } else {
                        (current.unwrap_or(count - 1) + 1) % count
                    }
                }
                _ => return false,
            };
            let id = format!("wui-of-{}", keys[next]);
            tx.focus(id.clone(), true);
            tx.scroll_into_view_in(LIST, id);
            true
        })
        .child(items)
}

pub(super) fn view(s: &Studio, t: Tokens, width: f32, height: f32) -> El {
    let chrome = &s.workspace.chrome;
    let visible = window(chrome, width);
    let hidden = chrome.tabs.len() - (visible.1 - visible.0);
    let faces = row()
        .size((width - SLOT).max(1.), height)
        .scroll_x()
        .child(ui::strip::faces::<Studio>(chrome, t, visible));
    let mut root = el()
        .key("compose-tabs")
        .size(width, height)
        .on_layout_tx(|s: &mut Studio, [_, _, w, _], tx| {
            let next = budget(w);
            if s.workspace.chrome.strip_width != next {
                // A resize can move the focused option into the inline row.
                if s.workspace.chrome.strip_width > 0. {
                    escape(s, tx);
                }
                s.workspace.chrome.strip_width = next;
                s.pending = s.pending.max(1);
                tx.request_poll();
            }
        })
        .child(faces);
    if hidden == 0 {
        return root;
    }
    let open = chrome.overflow_open;
    let trigger = row()
        .key(TRIGGER)
        .role("button")
        .has_popup(HasPopup::Menu)
        .expanded(open)
        .label(format!("Show {hidden} hidden editor tabs"))
        .size((SLOT - 6.).min(width), ITEM)
        .absolute((width - SLOT + 2.).max(0.), (height - ITEM) * 0.5)
        .center()
        .radius(4.)
        .border(1., if open { t.accent } else { t.stroke })
        .fill(if open { t.raised } else { t.panel })
        .child(
            text(format!("+{hidden}"))
                .key("wui-overflow-count")
                .font(CAPTION)
                .color(t.text),
        );
    root = root.child(
        t.interactive(trigger)
            .press_on_return()
            .on_press(|s: &mut Studio| {
                if active(s) {
                    ui::dispatch(s, ui::Action::ToggleOverflow);
                }
            }),
    );
    if open {
        root = root.child(popup(chrome, t, visible));
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    // settle_all only requests settling on the next frame. Drive that frame
    // to deliver queued layout reports or input and commit the focus handoff.
    fn settle_frame(rt: &mut Runtime<Studio>) {
        rt.settle_all();
        rt.frame(0.);
    }

    fn press(rt: &mut Runtime<Studio>, key: Key) {
        let event = rune::KeyEvent::from(key);
        rt.key(event.clone());
        rt.key_up(event);
        settle_frame(rt);
    }

    #[test]
    fn short_header_selects_exact_hidden_tab_and_escape_preserves_it() -> anyhow::Result<()> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let mut s = Studio::new(crate::Score::load(&path, true)?);
        s.switch(crate::Page::Arrange);
        s.layout = Default::default();
        crate::workspace::open(&mut s);
        let mut rt = Runtime::new(
            s,
            |s, _| {
                el().size(640., 400.)
                    .child(view(s, s.direction().tokens(), 240., 54.).absolute(0., 0.))
            },
            (640., 400.),
            Env::new(true, 1.),
        );
        rt.frame(0.);
        settle_frame(&mut rt);
        assert!(rt.state.workspace.chrome.strip_width > 0.);
        assert!(rt.find("wui-tab-drums").is_none());
        rt.click(TRIGGER);
        settle_frame(&mut rt);
        press(&mut rt, Key::End);
        assert_eq!(rt.presented_focus_key(), Some("wui-of-drums"));
        press(&mut rt, Key::Enter);
        assert_eq!(rt.state.workspace.lower.left(), super::super::Panel::Drums);
        assert!(rt.find("wui-tab-drums").is_some());
        assert_eq!(rt.presented_focus_key(), Some("wui-tab-drums"));
        assert!(rt.find(LIST).is_none());
        rt.click(TRIGGER);
        settle_frame(&mut rt);
        press(&mut rt, Key::Escape);
        assert!(rt.find(LIST).is_none());
        assert_eq!(rt.state.workspace.lower.left(), super::super::Panel::Drums);
        assert_eq!(rt.presented_focus_key(), Some(TRIGGER));
        press(&mut rt, Key::Enter); // Escape returned focus to the trigger.
        assert!(rt.find(LIST).is_some());
        rt.click("wui-of-automation");
        settle_frame(&mut rt);
        assert_eq!(
            rt.state.workspace.lower.left(),
            super::super::Panel::Automation
        );
        assert!(rt.find("wui-tab-automation").is_some());
        Ok(())
    }
}
