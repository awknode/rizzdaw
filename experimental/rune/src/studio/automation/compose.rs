//! Compose supplies the viewport (including minimum size and scrolling). The
//! graph, recorded-lane catalog and pass polling all belong to Studio.
use super::{El, Palette, Studio, Tx, el};
use crate::workspace::{self, Panel};
use rune::{Key, KeyEvent};

const ROOT: &str = "compose-automation";

pub(super) fn mounted(s: &Studio) -> bool {
    workspace::mounted(s, Panel::Automation)
}

pub(crate) fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    el().key(ROOT)
        .role("group")
        .label("Automation editor")
        .size(w, h)
        .on_key_preview(|s: &mut Studio, event, tx| blocks_shortcut(s, event, tx))
        .child(super::surface(s, p, w, h))
}

/// Also check this in `studio_key` before its Arrange commands: the window
/// can receive a shortcut before the focused element. Text edits, transport,
/// undo/redo and explicit page navigation still use the normal routes.
pub(crate) fn blocks_shortcut(s: &Studio, event: &KeyEvent, tx: &Tx) -> bool {
    if !mounted(s) || !tx.focus_within(ROOT) || tx.text_focused() {
        return false;
    }
    match &event.key {
        Key::Delete
        | Key::Command('a' | 'c' | 'x' | 'v' | 'd' | 'e' | 'j' | '+' | '=' | '-' | '0') => true,
        Key::Text(k) => k == "s" || k == "l" || k == "i",
        _ => false,
    }
}

/// Called on workspace changes and blur, even if this split stays mounted.
/// Retire previews, not the selected lane, range fields or a recorded pass.
pub(crate) fn interrupt(s: &mut Studio) {
    if s.page == crate::Page::Arrange {
        s.automation.navigator.dismiss();
        s.automation.drag = None;
    }
}

pub(super) fn escape_drag(s: &mut Studio, tx: &mut Tx) -> bool {
    if !mounted(s) || s.automation.drag.is_none() {
        return false;
    }
    interrupt(s);
    tx.instant();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Page, Score, automation, layout::BottomTab};
    use rizz_core::{BuiltinKind, DeviceId, PPQ, TrackId, edit::DeviceTarget};
    use rizz_engine::{
        automation::{Point, Shape},
        mix::{Point as MixPoint, v2::Patch},
    };
    use rizzdaw_rune::controller::routing::MixAutomationLane;
    use rune::{Env, Runtime};
    use std::sync::Arc;

    fn fixture() -> anyhow::Result<(Runtime<Studio>, TrackId, DeviceId)> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let mut song = Score::load(&path, true)?;
        let track = song.ctl.add_track("Compose viola")?;
        song.ctl.edit_mix_automation(
            track,
            MixAutomationLane::Pan,
            None,
            Some(MixPoint {
                tick: 48 * PPQ,
                value: 0.25,
            }),
        )?;
        let fx = song
            .ctl
            .insert_builtin(DeviceTarget::Master, 0, BuiltinKind::Filter)?;
        song.ctl.edit_automation(
            DeviceTarget::Master,
            fx,
            "freq_hz",
            None,
            Some(Point {
                tick: 0,
                value: 500.,
                shape: Shape::Linear,
            }),
        )?;
        let mut s = Studio::new(song);
        s.switch(Page::Arrange);
        s.layout = Default::default();
        s.layout.bottom_open = true;
        s.layout.bottom_tab = BottomTab::Editor;
        s.layout.set_bottom_tab_height(BottomTab::Editor, 506.);
        workspace::open(&mut s);
        let mut rt = Runtime::new(s, crate::view, (1920., 1080.), Env::new(true, 1.));
        rt.frame(0.);
        rt.settle_all();
        rt.click("wui-tab-automation");
        rt.settle_all();
        assert_in_place(&rt);
        Ok((rt, track, fx))
    }

    fn assert_in_place(rt: &Runtime<Studio>) {
        assert!(rt.state.page == Page::Arrange && mounted(&rt.state));
        for key in ["arrangement", "compose-pane-forge", ROOT] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
    }

    fn key(rt: &mut Runtime<Studio>, key: Key) {
        let event = KeyEvent::from(key);
        rt.key(event.clone());
        rt.key_up(event);
        settle(rt);
    }

    // Settling requests zero animation on the next frame. It doesn't drain
    // the queued paste, Enter/Escape, pointer release or focus transfer.
    fn settle(rt: &mut Runtime<Studio>) {
        rt.settle_all();
        rt.frame(0.016);
    }

    fn search(rt: &mut Runtime<Studio>, query: &str) {
        rt.click("auto-nav-open");
        settle(rt);
        assert_eq!(rt.presented_focus_key(), Some("auto-nav-search"));
        rt.paste(query);
        settle(rt);
        assert!(rt.find("automation-graph").is_none());
        assert_in_place(rt);
    }

    #[test]
    fn recorded_pan_reveals_in_place_and_one_graph_edit_uses_studio_undo() -> anyhow::Result<()> {
        let (mut rt, track, _) = fixture()?;
        let doc = rt.state.song.doc().clone();
        let depth = rt.state.song.ctl.undo_stack().undo_len();
        search(&mut rt, "compose viola");
        rt.update(|s, tx| {
            let delete = KeyEvent::from(Key::Delete);
            assert!(!blocks_shortcut(s, &delete, tx));
            assert!(!crate::studio_key(s, &delete, tx));
        });
        key(&mut rt, Key::Enter);
        assert_in_place(&rt);
        assert_eq!(doc.tracks()[rt.state.track].id(), track);
        assert_eq!(rt.state.automation.mixer, Some(MixAutomationLane::Pan));
        let start = rt.state.automation.start;
        assert!((start..=start + 16 * PPQ).contains(&(48 * PPQ)));
        assert!(Arc::ptr_eq(&doc, rt.state.song.doc()));
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth);
        let (x, y) = rt.find("automation-graph").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x + 32., y - 12.);
        rt.frame(0.016);
        assert!(rt.state.automation.drag.is_some());
        assert!(Arc::ptr_eq(&doc, rt.state.song.doc()));
        rt.pointer_up(x + 32., y - 12.);
        settle(&mut rt);
        let patch =
            Patch::read(rt.state.song.doc().track(track).unwrap()).map_err(anyhow::Error::msg)?;
        assert_eq!(patch.pan.len(), 2);
        assert_eq!(patch.pan[0].tick, 48 * PPQ);
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth + 1);
        rt.update(|s, tx| {
            assert!(blocks_shortcut(s, &KeyEvent::from(Key::Delete), tx));
            assert!(blocks_shortcut(s, &KeyEvent::from(Key::Command('e')), tx));
            assert!(!blocks_shortcut(s, &KeyEvent::from(Key::Command('z')), tx));
            assert!(crate::studio_key(s, &KeyEvent::from(Key::Command('z')), tx));
        });
        settle(&mut rt);
        assert!(Arc::ptr_eq(&doc, rt.state.song.doc()));
        assert_in_place(&rt);
        Ok(())
    }

    #[test]
    fn track_fx_reveal_replaces_mixer_without_inserting_another_effect() -> anyhow::Result<()> {
        let (mut rt, track, _) = fixture()?;
        let target = DeviceTarget::Track(track);
        let fx = rt
            .state
            .song
            .ctl
            .insert_builtin(target, 0, BuiltinKind::Filter)?;
        rt.state.song.ctl.edit_automation(
            target,
            fx,
            "freq_hz",
            None,
            Some(Point {
                tick: PPQ,
                value: 800.,
                shape: Shape::Linear,
            }),
        )?;
        let doc = rt.state.song.doc().clone();
        rt.click("auto-mixer");
        rt.settle_all();
        assert!(rt.state.automation.mixer.is_some());
        search(&mut rt, "Compose viola");
        rt.click(&format!("auto-nav-row-fx-{fx}-freq_hz"));
        rt.settle_all();
        assert_in_place(&rt);
        assert_eq!(doc.tracks()[rt.state.track].id(), track);
        assert!(rt.state.automation.mixer.is_none());
        let control = rt.state.automation.selected.unwrap();
        assert_eq!(control.target, target);
        assert_eq!(control.device, fx);
        rt.click("auto-cutoff");
        rt.settle_all();
        assert_eq!(rt.state.automation.selected.unwrap().device, fx);
        assert!(Arc::ptr_eq(&doc, rt.state.song.doc()));
        Ok(())
    }

    #[test]
    fn master_fx_reveal_keeps_track_and_poll_owns_the_armed_pass() -> anyhow::Result<()> {
        let (mut rt, _, fx) = fixture()?;
        let doc = rt.state.song.doc().clone();
        let selected = (rt.state.track, rt.state.clip);
        search(&mut rt, "Master output");
        rt.click(&format!("auto-nav-row-fx-{fx}-freq_hz"));
        rt.settle_all();
        let control = rt.state.automation.selected.unwrap();
        assert_eq!(control.target, DeviceTarget::Master);
        assert_eq!(control.device, fx);
        assert_eq!(control.desc.key, "freq_hz");
        assert_eq!((rt.state.track, rt.state.clip), selected);
        rt.click("auto-write");
        rt.settle_all();
        assert!(rt.state.automation.active());
        rt.update(|s, tx| {
            interrupt(s);
            assert!(!workspace::can_leave(s));
            s.switch(Page::Notes);
            assert!(!automation::poll(s, tx));
        });
        rt.settle_all();
        assert_in_place(&rt);
        assert!(rt.state.automation.active());
        rt.click("auto-discard");
        rt.settle_all();
        assert!(!rt.state.automation.active());
        assert!(Arc::ptr_eq(&doc, rt.state.song.doc()));
        Ok(())
    }

    #[test]
    fn interrupt_and_escape_retire_live_graph_captures_before_release() -> anyhow::Result<()> {
        let (mut rt, _, _) = fixture()?;
        let doc = rt.state.song.doc().clone();
        let depth = rt.state.song.ctl.undo_stack().undo_len();
        search(&mut rt, "Compose viola");
        key(&mut rt, Key::Enter);
        for escape in [false, true] {
            let (x, y) = rt.find("automation-graph").unwrap();
            rt.pointer_down(x, y);
            rt.pointer_move(x + 36., y);
            rt.frame(0.016);
            assert!(rt.state.automation.drag.is_some());
            if escape {
                key(&mut rt, Key::Escape);
            } else {
                rt.update(|s, _| interrupt(s));
            }
            assert!(rt.state.automation.drag.is_none());
            rt.pointer_up(x + 36., y);
            settle(&mut rt);
            assert_in_place(&rt);
            assert_eq!(rt.state.automation.mixer, Some(MixAutomationLane::Pan));
            assert!(Arc::ptr_eq(&doc, rt.state.song.doc()));
            assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), depth);
        }
        Ok(())
    }

    #[test]
    fn search_escape_and_page_command_return_to_the_docked_editor() -> anyhow::Result<()> {
        let (mut rt, _, _) = fixture()?;
        search(&mut rt, "unmatched lane 711");
        assert!(rt.find("auto-nav-empty").is_some());
        key(&mut rt, Key::Escape);
        assert!(rt.find("auto-nav-empty").is_none());
        assert_eq!(rt.presented_focus_key(), Some("auto-nav-search"));
        key(&mut rt, Key::Escape);
        assert_eq!(rt.presented_focus_key(), Some("auto-nav-open"));
        // The measured strip follows Automation. At 1080p Piano Roll can
        // be in the overflow menu rather than the inline window of faces.
        if rt.find("wui-tab-notes").is_some() {
            rt.click("wui-tab-notes");
        } else {
            rt.click("wui-overflow");
            settle(&mut rt);
            rt.click("wui-of-notes");
        }
        settle(&mut rt);
        assert!(workspace::mounted(&rt.state, workspace::Panel::Notes));
        assert!(rt.find("wui-tab-notes").is_some());
        assert!(rt.find("wui-overflow-list").is_none());
        assert!(rt.find("arrangement").is_some());
        assert!(!rt.state.automation_visible());
        rt.update(|s, _| s.switch(Page::Automation));
        settle(&mut rt);
        assert_in_place(&rt);
        assert!(rt.find("auto-nav-open").is_some());
        Ok(())
    }
}
