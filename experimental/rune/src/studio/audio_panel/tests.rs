use super::*;
use rizz_core::TempoBpm;
use rune::{Env, Runtime};
use std::path::Path;

#[test]
fn independent_endpoint_rounding_offset_and_eof() {
    let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), 44_100).unwrap();
    // At 22.96875 frames/tick, tick 16 rounds up to 368 while tick 17
    // rounds down to 390. A duration-only conversion gives 23, not 22.
    let trimmed = Mapping::new(map, Ticks(16), Ticks(17), 123, 900).unwrap();
    assert_eq!(
        trimmed.source,
        Span {
            start: 123,
            end: 145
        }
    );
    assert_eq!(trimmed.tick(123), 16);
    assert_eq!(trimmed.tick(145), 17);
    let short = Mapping::new(map, Ticks(960), Ticks(2880), 11_025, 33_075).unwrap();
    assert_eq!(short.source.len(), 22_050);
    assert_eq!(musical(short.tick(33_075)), "1:3:000");
    assert!(Mapping::new(map, Ticks(0), Ticks(960), 200, 200).is_none());
}

fn loaded() -> anyhow::Result<Studio> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/night-market/Night Market.rizz.json");
    let song = crate::Score::load(&path, true)?;
    let (track, clip) = song
        .doc()
        .tracks()
        .iter()
        .enumerate()
        .find_map(|(ti, track)| {
            track
                .clips()
                .iter()
                .position(|c| {
                    song.events(c).is_empty()
                        && !rizz_engine::freeze::has_pattern(c)
                        && song.peaks.contains_key(&c.media())
                        && song.ctl.sampler_region(c.id()).is_ok()
                })
                .map(|ci| (ti, ci))
        })
        .expect("Night Market contains a resident audio clip");
    let mut s = Studio::new(song);
    s.select_clip(track, clip);
    assert!(sync(&mut s));
    Ok(s)
}

#[test]
fn pointer_anchor_reverse_range_one_frame_fit_and_cancel() -> anyhow::Result<()> {
    let mut s = loaded()?;
    let source = s.audio_panel.source.as_mut().unwrap();
    let full = source.visible;
    let anchor = full.at(0.73);
    source.zoom(0.73, 0.25);
    assert_eq!(source.visible.at(0.73), anchor);
    assert!(source.visible.len() < full.len());
    source.move_head(anchor, false);
    assert!(source.key(&Key::Left, true));
    assert_eq!(
        source.selection.span(),
        Span {
            start: anchor - 1,
            end: anchor
        }
    );
    source.fit();
    assert_eq!(source.visible.len(), 1);
    source.zoom(0., 1.01);
    assert_eq!(source.visible.len(), 2);
    source.fit();
    source.fit();
    assert_eq!(source.visible, source.selection.span());
    assert!(source.key(&Key::Enter, true));
    assert_eq!(source.visible, full);
    assert!(Arc::ptr_eq(&source.overview, &source.detail));
    let before = source.selection;
    source.begin_drag(1, full.end, true);
    assert!(source.key(&Key::Escape, false));
    assert_eq!(source.selection, before);
    assert!(!sync(&mut s));
    Ok(())
}

#[test]
fn assisted_reverse_range_restores_after_interruption_and_never_collapses() -> anyhow::Result<()> {
    let mut s = loaded()?;
    let source = s.audio_panel.source.as_mut().unwrap();
    let mut samples = vec![0.1; 512];
    samples[100..400].fill(-0.1);
    let pcm = Arc::new(DecodedBuffer::new(vec![samples], 48_000).unwrap());
    source.pcm = Arc::downgrade(&pcm);
    source.mapping.source = Span { start: 0, end: 512 };
    source.visible = source.mapping.source;
    let original = Selection {
        anchor: 397,
        head: 102,
    };
    source.selection = original;
    source.toggle_crossings();
    let adjusted = Selection {
        anchor: 400,
        head: 100,
    };
    assert_eq!(source.selection, adjusted);
    let message = &source.assistance.as_ref().unwrap().message;
    assert!(message.contains("−2 samples") && message.contains("+3 samples"));
    source.begin_drag(10, 200, false);
    interrupt(&mut s);
    let source = s.audio_panel.source.as_mut().unwrap();
    assert_eq!(source.selection, adjusted);
    source.toggle_crossings();
    assert_eq!(source.selection, original);
    let short = Selection {
        anchor: 99,
        head: 101,
    };
    source.selection = short;
    source.toggle_crossings();
    assert_eq!(source.selection, short);
    source.move_head(250, false);
    assert!(source.assistance.is_none());
    source.toggle_crossings();
    assert_eq!(
        source.selection,
        Selection {
            anchor: 250,
            head: 250
        }
    );
    assert!(
        source
            .assistance
            .as_ref()
            .unwrap()
            .message
            .contains("no crossing")
    );
    Ok(())
}

#[test]
fn interrupted_drag_preserves_zoom_and_rejects_late_up_even_during_next_drag() -> anyhow::Result<()>
{
    let mut s = loaded()?;
    let source = s.audio_panel.source.as_mut().unwrap();
    source.zoom(0.5, 0.5);
    let view = source.visible;
    source.move_head(view.at(0.8), false);
    source.move_head(view.at(0.2), true);
    let accepted = source.selection;
    source.begin_drag(11, view.start, false);
    assert!(source.continue_drag(11, view.end, Phase::Move, false));
    interrupt(&mut s);
    assert!(!sync(&mut s));
    let source = s.audio_panel.source.as_mut().unwrap();
    assert_eq!(source.visible, view);
    assert_eq!(source.selection, accepted);
    assert!(!source.continue_drag(11, view.end, Phase::Up, false));
    source.begin_drag(12, view.start, false);
    assert!(!source.continue_drag(11, view.end, Phase::Up, false));
    assert!(source.continue_drag(12, view.start + 1, Phase::Up, false));
    assert_eq!(source.selection.span().len(), 1);
    Ok(())
}

#[test]
fn panning_preserves_the_range_and_rejects_a_retired_overview_release() -> anyhow::Result<()> {
    let mut s = loaded()?;
    let source = s.audio_panel.source.as_mut().unwrap();
    let full = source.visible;
    let overview = source.overview.clone();
    source.move_head(full.at(0.6), false);
    source.move_head(full.at(0.4), true);
    let accepted = source.selection;
    assert!(source.key(&Key::Enter, false));
    let view = source.visible;
    let grab = view.at(0.8);
    assert!(source.pan(7, grab, Phase::Down, false));
    assert_eq!(source.visible, view);
    assert!(source.pan(7, grab + 3, Phase::Move, false));
    assert_eq!(source.visible.start, view.start + 3);
    assert!(!source.continue_drag(7, full.start, Phase::Up, false));
    interrupt(&mut s);
    let source = s.audio_panel.source.as_mut().unwrap();
    assert_eq!(source.visible, view);
    assert!(source.pan(8, full.end, Phase::Down, false));
    assert!(!source.pan(7, full.start, Phase::Up, false));
    assert!(source.pan(8, full.end, Phase::Up, false));
    assert_eq!(source.visible.end, full.end);
    assert!(source.key(&Key::PageUp, false));
    assert!(source.visible.end < full.end);
    assert_eq!(source.visible.len(), view.len());
    assert_eq!(source.selection, accepted);
    assert!(Arc::ptr_eq(&source.overview, &overview));
    Ok(())
}

#[test]
fn runtime_drag_is_local_and_missing_peaks_retire_the_waveform() -> anyhow::Result<()> {
    let s = loaded()?;
    let doc = s.song.doc().clone();
    let anchor = s.anchor;
    let mut rt = Runtime::new(
        s,
        |s, cx: &mut Cx<Studio>| view(s, cx, 900., 320.),
        (900., 320.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    let (x, y) = rt.find("audio-wave").expect("mounted waveform");
    rt.pointer_down(x, y);
    rt.pointer_move(x + 120., y);
    rt.pointer_up(x + 120., y);
    rt.frame(0.016);
    let source = rt.state.audio_panel.source.as_ref().unwrap();
    assert!(source.selection.span().len() > 0);
    let selected = source.selection;
    let (fit_x, fit_y) = rt.find("audio-fit").unwrap();
    rt.pointer_down(fit_x, fit_y);
    rt.pointer_up(fit_x, fit_y);
    rt.frame(0.016);
    assert_eq!(
        rt.state.audio_panel.source.as_ref().unwrap().visible,
        selected.span()
    );
    let (ox, oy) = rt.find("audio-overview").unwrap();
    rt.pointer_down(ox - 211., oy);
    rt.pointer_up(ox - 211., oy);
    rt.frame(0.016);
    let source = rt.state.audio_panel.source.as_ref().unwrap();
    assert_eq!(
        source.visible.start,
        source.mapping.source.at(0.25) - selected.span().len() / 2
    );
    assert_eq!(source.selection, selected);
    let (reset_x, reset_y) = rt.find("audio-reset").unwrap();
    rt.pointer_down(reset_x, reset_y);
    rt.pointer_up(reset_x, reset_y);
    rt.frame(0.016);
    let source = rt.state.audio_panel.source.as_ref().unwrap();
    assert_eq!(source.visible, source.mapping.source);
    assert_eq!(source.selection, selected);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    let source = rt.state.audio_panel.source.as_ref().unwrap();
    let previous = source.selection.head;
    let key = rune::KeyEvent::from(Key::Left);
    rt.key(key.clone());
    rt.key_up(key);
    rt.frame(0.016);
    let source = rt.state.audio_panel.source.as_ref().unwrap();
    assert_eq!(source.selection.head, previous - 1);
    let full = source.visible;
    // 900 pt panel with a 38 pt left gutter and an 18 pt right gutter.
    // Dispatch to the waveform's on_wheel handler. Runtime::wheel drives
    // scroll viewports directly, bypassing custom wheel handlers.
    rt.wheel_event(rune::WheelEvent::new(0., 100.).at(x - 211., y));
    rt.frame(0.016);
    let source = rt.state.audio_panel.source.as_ref().unwrap();
    assert!(source.visible.len() < full.len());
    assert_eq!(source.visible.at(0.25), full.at(0.25));
    assert_eq!(rt.state.anchor, anchor);
    assert!(Arc::ptr_eq(&doc, rt.state.song.doc()));
    let id = source.stamp.media;
    let stamp = source.stamp;
    let peaks = rt.state.song.peaks.remove(&id).unwrap();
    assert!(active(&mut rt.state, stamp).is_none());
    assert!(sync(&mut rt.state));
    rt.invalidate();
    rt.frame(0.016);
    assert!(rt.find("audio-wave").is_none());
    assert!(rt.find("audio-unavailable").is_some());
    rt.state.song.peaks.insert(id, peaks);
    assert!(sync(&mut rt.state));
    assert_eq!(
        rt.state
            .audio_panel
            .source
            .as_ref()
            .unwrap()
            .selection
            .span()
            .len(),
        0
    );
    Ok(())
}

#[test]
fn changing_to_a_pattern_rejects_stale_waveform_controls() -> anyhow::Result<()> {
    let mut s = loaded()?;
    let previous = s.audio_panel.source.as_ref().unwrap().stamp;
    let (track, clip) = s
        .song
        .doc()
        .tracks()
        .iter()
        .enumerate()
        .find_map(|(i, t)| {
            t.clips()
                .iter()
                .position(|c| rizz_engine::freeze::has_pattern(c))
                .map(|j| (i, j))
        })
        .expect("Night Market has native patterns");
    s.select_clip(track, clip);
    assert!(active(&mut s, previous).is_none());
    assert!(sync(&mut s));
    assert!(s.audio_panel.source.is_none());
    assert_eq!(s.audio_panel.unavailable, Some(PATTERN));
    assert!(!sync(&mut s));
    Ok(())
}
