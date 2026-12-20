use super::{Duration, ExportProgress, Page, Studio, clock, tests::runtime};
use rune::Runtime;
use std::{sync::mpsc, thread, time::Instant};

#[test]
fn render_clocks_keep_minutes_and_hours_distinct() {
    assert_eq!(clock(Duration::from_millis(999)), "00:00");
    assert_eq!(clock(Duration::from_secs(3599)), "59:59");
    assert_eq!(clock(Duration::from_secs(3723)), "1:02:03");
}

// Hold the worker in cleanup so even a fast machine exercises the interval
// between an accepted cancel request and the final join.
fn hold_worker(rt: &mut Runtime<Studio>) -> mpsc::Sender<()> {
    let (release, wait) = mpsc::channel();
    rt.poll = Some(crate::poll);
    rt.update(|s, tx| {
        s.output.progress = ExportProgress::default();
        s.output.job = Some(thread::spawn(move || {
            let _ = wait.recv();
            anyhow::bail!("Export cancelled")
        }));
        tx.request_poll();
    });
    rt.frame(0.016);
    release
}

fn finish(rt: &mut Runtime<Studio>) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while rt.state.output.busy() {
        assert!(Instant::now() < deadline, "export did not retire");
        thread::yield_now();
        rt.frame(0.11);
    }
}

#[test]
fn timer_repaints_worker_status_without_input() -> anyhow::Result<()> {
    let mut rt = runtime()?;
    assert!(rt.find("cancel-render").is_none());
    let release = hold_worker(&mut rt);
    assert!(rt.find("export-status").is_some());
    let message = &rt.state.output.message;
    assert!(message.contains("0%") && message.contains(rt.state.output.progress.stage()));
    assert!(message.contains("Elapsed ") && message.contains("ETA —"));
    assert!(
        rt.next_wake()
            .is_some_and(|d| d <= Duration::from_millis(100))
    );
    assert!(rt.find("cancel-render").is_some());
    assert!(rt.state.output.progress.cancel());
    rt.frame(0.11);
    assert!(rt.state.output.message.contains("Cancelling"));
    assert!(rt.find("cancel-render").is_none());
    drop(release);
    finish(&mut rt);
    assert_eq!(rt.state.notice, "Export cancelled");
    Ok(())
}

#[test]
fn master_ceiling_measurement_keeps_the_rendered_gain_after_edits() -> anyhow::Result<()> {
    let mut rt = runtime()?;
    rt.poll = Some(crate::poll);
    rt.state.song.ctl.set_master_volume(-6.)?;
    rt.state.song.ctl.set_loop(Some((240, 480)), true)?;
    rt.click("range-loop");
    rt.click("render");
    let path = std::env::temp_dir().join(format!("gain-{}.wav", rizz_core::ProjectId::new()));
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    rt.frame(0.016);
    finish(&mut rt);
    rt.frame(0.016);
    assert!(rt.state.output.progress.completed_master().is_some());
    let measurement = rt.state.output.message.clone();
    let status = |rt: &Runtime<Studio>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("export-status"))
            .unwrap()
            .text
            .clone()
            .unwrap()
    };
    assert!(status(&rt).starts_with("Rendered master -6.00 dB gain"));
    rt.update(|s, _| s.song.ctl.set_master_volume(6.).unwrap());
    rt.frame(0.016);
    let previous = format!("Earlier mix -6.00 dB gain · {measurement}");
    assert_eq!(status(&rt), previous);
    assert!(
        super::master_preview(&rt.state)
            .0
            .contains("master +6.00 dB")
    );
    rt.update(|s, _| assert!(s.song.ctl.undo().unwrap()));
    rt.frame(0.016);
    assert_eq!(status(&rt), previous);
    std::fs::remove_file(path)?;
    Ok(())
}

#[test]
fn cancel_keeps_session_guarded_until_join_and_retry_has_fresh_progress() -> anyhow::Result<()> {
    let mut rt = runtime()?;
    let last = rt.state.song.ctl.source().with_file_name("previous.wav");
    rt.state.output.last = Some(last.clone());
    let release = hold_worker(&mut rt);
    let token = rt.state.output.progress.clone();
    rt.click("cancel-render");
    rt.frame(0.016);
    assert!(token.cancelled() && rt.state.output.busy());
    rt.update(|s, tx| {
        s.switch(Page::Arrange);
        assert!(matches!(
            crate::session::close_request(s, tx),
            rune::CloseResponse::Defer
        ));
        assert!(s.prompt.is_none());
    });
    rt.frame(0.11);
    assert!(rt.state.output.busy());
    drop(release);
    finish(&mut rt);
    assert_eq!(rt.state.notice, "Export cancelled");
    assert_eq!(rt.state.output.last, Some(last));

    rt.state.song.ctl.set_loop(Some((240, 480)), true)?;
    rt.update(|s, _| s.switch(Page::Output));
    rt.frame(0.016);
    assert!(rt.find("cancel-render").is_none());
    rt.click("range-loop");
    rt.click("render");
    let path = std::env::temp_dir().join(format!("retry-{}.wav", rizz_core::ProjectId::new()));
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    rt.frame(0.016);
    finish(&mut rt);
    assert!(token.cancelled() && !rt.state.output.progress.cancelled());
    assert_eq!(rt.state.output.last.as_ref(), Some(&path));
    assert!(token.completed_phases().is_none());
    let progress = &rt.state.output.progress;
    let total: Duration = progress.completed_phases().unwrap().into_iter().sum();
    assert_eq!(progress.elapsed(), total);
    assert!(
        rt.state
            .output
            .message
            .starts_with(&format!("Rendered in {:.2} s", total.as_secs_f64()))
    );
    std::fs::remove_file(path)?;
    Ok(())
}
