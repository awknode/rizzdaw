//! Mount Studio's real Notes page, including the toolbar outside the editor.
use super::*;
use crate::{Controller, Score};
use rizzdaw_cli::Staging;
use rune::{Env, Runtime};
use std::time::Instant;

fn click(rt: &mut Runtime<Studio>, key: &str) {
    assert!(rt.find(key).is_some(), "missing {key}");
    rt.click(key);
    rt.frame(0.016);
}

fn notes(dir: &Staging) -> anyhow::Result<Runtime<Studio>> {
    let path = Controller::create(&dir.path().join("Strings.rizz"))?;
    let mut studio = Studio::new(Score::load(&path, true)?);
    studio.switch(Page::Tracks);
    let mut rt = Runtime::new(
        studio,
        |s: &Studio, cx| {
            #[cfg(feature = "workspace-experimental")]
            if s.page == Page::Arrange {
                return workspace_view(s, cx, 760., 340.);
            }
            crate::view(s, cx)
        },
        (1920., 1080.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    click(&mut rt, "track-manifold");
    assert!(rt.state.page == Page::Notes);
    Ok(rt)
}

fn assert_print(rt: &Runtime<Studio>, key: &str, reason: Option<&str>) {
    let elements = rt.elements();
    let mut buttons = elements.iter().filter(|e| {
        !e.exiting
            && matches!(
                e.key.as_deref(),
                Some("part-print" | "manifold-btn-Print" | "strings-print")
            )
    });
    let button = buttons.next().expect("one print action");
    assert_eq!(button.key.as_deref(), Some(key));
    assert!(buttons.next().is_none(), "duplicate print action");
    assert_eq!(button.disabled, reason.is_some());
    if let Some(reason) = reason {
        assert_eq!(button.help, Some(format!("Print unavailable: {reason}")));
    }
    let panel = rt.state.native.panel.as_ref().unwrap();
    assert_eq!(panel.print_status().err(), reason);
}

#[test]
fn notes_print_follows_the_editor_and_submits_only_one_native_job() -> anyhow::Result<()> {
    let dir = Staging::new(&std::env::temp_dir())?;
    let mut rt = notes(&dir)?;
    assert_print(&rt, "part-print", Some("Add notes before printing"));
    click(&mut rt, "part-12-0");
    assert_print(&rt, "part-print", None);
    click(&mut rt, "part-tone");
    assert!(rt.find("manifold-panel").is_some());
    assert_print(&rt, "part-print", None);
    let before = print_target(&rt.state).unwrap();
    click(&mut rt, "manifold-preset-1");
    assert_print(
        &rt,
        "part-print",
        Some("Apply or cancel the instrument draft before printing"),
    );
    click(&mut rt, "part-print");
    assert!(rt.state.native.job.is_none());
    click(&mut rt, "manifold-btn-Apply");
    assert_print(&rt, "part-print", None);
    let current = print_target(&rt.state).unwrap();
    assert_eq!(current.revision, before.revision + 1);
    // The same editor handle survives Apply. Reject both delayed toolbar
    // callbacks and delayed typed intents even when only the revision changed.
    assert_eq!(before.instance, current.instance);
    request_print(&mut rt.state, before);
    let emit = |s: &mut Studio, target: PrintTarget| {
        ui::Host::emit_batch(
            s,
            vec![ui::Intent::PrintRequested {
                instance: target.instance,
                revision: target.revision,
            }],
        );
    };
    emit(&mut rt.state, before);
    emit(
        &mut rt.state,
        PrintTarget {
            instance: ui::InstanceId(0),
            ..current
        },
    );
    assert!(rt.state.native.job.is_none());
    click(&mut rt, "part-print");
    assert!(rt.state.native.job.is_some(), "{}", rt.state.notice);
    assert_print(&rt, "part-print", Some("Printing Strings…"));
    rt.state.notice = "first job retained".into();
    request_print(&mut rt.state, current);
    emit(&mut rt.state, current);
    assert_eq!(rt.state.notice, "first job retained");
    let deadline = Instant::now() + Duration::from_secs(15);
    while rt.state.native.job.is_some() {
        assert!(Instant::now() < deadline, "{}", rt.state.notice);
        rt.update(|s, tx| {
            poll(s, tx);
        });
        std::thread::sleep(Duration::from_millis(4));
    }
    rt.frame(0.016);
    assert_eq!(
        rt.state
            .song
            .doc()
            .track(current.track)
            .unwrap()
            .clips()
            .len(),
        1
    );
    assert!(rt.find("part-restore").is_some());
    assert!(rt.find("part-print").is_none());
    assert!(rt.find("manifold-btn-Print").is_none());
    click(&mut rt, "part-restore");
    assert_print(&rt, "part-print", None);
    request_print(&mut rt.state, current);
    assert!(rt.state.native.job.is_none());
    Ok(())
}

#[cfg(feature = "workspace-experimental")]
#[test]
fn notes_and_strings_share_the_controller_refusal_and_editor() -> anyhow::Result<()> {
    let dir = Staging::new(&std::env::temp_dir())?;
    let mut rt = notes(&dir)?;
    click(&mut rt, "part-12-0");
    let old = print_target(&rt.state).unwrap();
    rt.state.song.ctl.set_track_locked(old.track, true)?;
    let reason = rt
        .state
        .song
        .ctl
        .check_manifold_print(old.track, old.owner, 1200)
        .unwrap_err()
        .to_string();
    rt.update(|s, _| {
        sync(s);
    });
    rt.frame(0.016);
    click(&mut rt, "part-tone");
    assert_print(&rt, "part-print", Some(&reason));
    let locked = print_target(&rt.state).unwrap();
    rt.update(|s, _| {
        s.switch(Page::Arrange);
        workspace_sync(s);
    });
    rt.frame(0.016);
    assert_eq!(print_target(&rt.state).unwrap().instance, locked.instance);
    assert_print(&rt, "strings-print", Some(&reason));
    rt.state.song.ctl.set_track_locked(old.track, false)?;
    rt.update(|s, _| {
        workspace_sync(s);
    });
    rt.frame(0.016);
    assert_print(&rt, "strings-print", None);
    request_print(&mut rt.state, old);
    assert!(rt.state.native.job.is_none());
    Ok(())
}
