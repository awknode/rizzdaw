// WI-EDGE-56: explicit previous/next navigation in the note editor.
use super::*;

const PREV: &str = "notes-clip-prev";
const NEXT: &str = "notes-clip-next";

fn history(s: &Studio) -> (usize, usize) {
    let stack = s.song.ctl.undo_stack();
    (stack.undo_len(), stack.redo_len())
}

fn check_title_band(w: f32, h: f32) -> anyhow::Result<()> {
    let mut rt = studio_runtime_sized(w, h)?;
    rt.frame(0.);
    // Show the selection controls too, when the title has the least room.
    rt.click(&cell_key(&rt.state, 64, 240));
    rt.frame(0.016);
    let elements = rt.elements();
    let title = elements
        .iter()
        .find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with("01    ")))
        .expect("track title")
        .rect;
    assert!(title[2] > 0., "{w}x{h}: title still has room");
    for id in [PREV, NEXT] {
        let button = elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(id))
            .unwrap_or_else(|| panic!("{w}x{h}: missing {id}"));
        assert_eq!(button.role, "button");
        assert!(!button.focusable && !button.disabled, "{w}x{h}: {id}");
        let [x, y, bw, bh] = button.rect;
        assert!(bw > 0. && bh > 0. && x >= 0. && y >= 0. && x + bw <= w && y + bh <= h);
        let clear = |[a, b, width, height]: [f32; 4]| {
            x + bw <= a || a + width <= x || y + bh <= b || b + height <= y
        };
        assert!(clear(title), "{w}x{h}: {id} overlaps the title");
        for other in elements
            .iter()
            .filter(|e| !e.exiting && e.role == "button" && e.key.as_deref() != Some(id))
        {
            assert!(clear(other.rect), "{w}x{h}: {id} overlaps {:?}", other.key);
        }
    }
    Ok(())
}

#[test]
fn clip_navigation_moves_between_editable_clips_retaining_the_musical_cursor() -> anyhow::Result<()>
{
    let mut rt = step_runtime()?;
    rt.frame(0.);
    assert_eq!((rt.state.track, rt.state.clip), (0, 1));
    // Change both axes from the default view, then write two eighths.
    for id in [
        "notes-zoom-in",
        "notes-down",
        "notes-step-insert",
        "notes-step-insert",
    ] {
        rt.click(id);
        rt.frame(0.016);
    }
    let source = current(&rt.state).unwrap();
    assert_eq!(step_tick(&rt.state, source), 960);
    let window = viewport(&rt.state, source, &step_grid(&rt.state));
    assert_eq!((window.zoom, window.low), (2, 48));
    let depth = history(&rt.state);
    rt.click(NEXT);
    rt.frame(0.016);
    assert_eq!((rt.state.track, rt.state.clip), (0, 2));
    assert_eq!(history(&rt.state), depth);
    assert!(rt.state.notice.contains("Over the roofs"));
    assert!(rt.state.notice.contains("adjacent"), "{}", rt.state.notice);
    let dest = current(&rt.state).unwrap();
    let grid = step_grid(&rt.state);
    assert_eq!(step_tick(&rt.state, dest), 960);
    assert_eq!(
        viewport(&rt.state, dest, &grid),
        Viewport {
            clip: dest.id(),
            ..window
        }
    );

    // Over the roofs already has an attack at 960. Only a new note counts.
    let mut expected = grid.notes;
    expected.push(MidiNote {
        start: 960,
        duration: 480,
        key: 60,
        velocity: 96,
    });
    rt.click("notes-step-insert");
    rt.frame(0.016);
    assert_eq!(step_grid(&rt.state).notes, expected);
    assert_eq!(history(&rt.state), (depth.0 + 1, 0));

    rt.update(|s, tx| {
        s.notes.toolbar_cursor = Some(PREV.to_owned());
        tx.focus("notes-toolbar", true);
    });
    rt.frame(0.016);
    key(&mut rt, rune::Key::Enter);
    assert_eq!((rt.state.track, rt.state.clip), (0, 1));
    assert_eq!(history(&rt.state), (depth.0 + 1, 0));
    assert_eq!(step_tick(&rt.state, current(&rt.state).unwrap()), 1440);
    assert_eq!(rt.state.notes.window, Some(window));

    for (w, h) in [(1100., 620.), (860., 330.), (640., 133.)] {
        check_title_band(w, h)?;
    }
    Ok(())
}

#[test]
fn clip_navigation_skips_audio_and_shows_the_gap() -> anyhow::Result<()> {
    let mut rt = step_runtime()?;
    rt.frame(0.);
    // Paste Sparks into the two-bar gap between Around the corner and Teahouse.
    rt.update(|s, _| {
        let audio = s.song.doc().tracks()[1].clips()[0].id();
        let contents = s.song.ctl.copy_clip(audio).expect("copy Sparks");
        let answer = s.song.doc().tracks()[5].id();
        s.song
            .ctl
            .paste_clip(&contents, answer, 11520)
            .expect("paste into gap");
        s.select_clip(5, 0);
    });
    rt.frame(0.016);
    let depth = history(&rt.state);
    for (id, name) in [(NEXT, "Teahouse"), (PREV, "Around the corner")] {
        rt.click(id);
        rt.frame(0.016);
        assert_eq!(rt.state.track, 5);
        assert_eq!(current(&rt.state).unwrap().name(), name);
        assert_eq!(history(&rt.state), depth);
        let notice = &rt.state.notice;
        assert!(
            notice.contains("2 bars") && notice.contains("audio"),
            "{notice}"
        );
    }
    Ok(())
}

#[test]
fn clip_navigation_stops_visibly_at_track_edges_and_clamps_the_cursor() -> anyhow::Result<()> {
    let mut rt = step_runtime()?;
    rt.frame(0.);
    let depth = history(&rt.state);
    for (from, to, id) in [(5, 6, NEXT), (1, 0, PREV)] {
        rt.update(|s, tx| {
            s.select_clip(0, from);
            s.notes.step_cursor = Some((current(s).unwrap().id(), 14400));
            s.notes.toolbar_cursor = Some(id.to_owned());
            tx.focus("notes-toolbar", true);
        });
        rt.frame(0.016);
        key(&mut rt, rune::Key::Enter);
        assert_eq!((rt.state.track, rt.state.clip), (0, to));
        assert_eq!(history(&rt.state), depth);
        let elements = rt.elements();
        let disabled = |key: &str| {
            elements
                .iter()
                .any(|e| !e.exiting && e.key.as_deref() == Some(key) && e.disabled)
        };
        assert!(disabled(id), "{id} must disable at the edge");
        if id == NEXT {
            // Lights out lasts three bars: carry right up to its visible stop.
            assert_eq!(step_tick(&rt.state, current(&rt.state).unwrap()), 11520);
            assert!(disabled("notes-step-insert"));
            assert!(
                elements
                    .iter()
                    .any(|e| !e.exiting && e.key.as_deref() == Some("notes-step-cursor"))
            );
        }

        // Repeated activation must not fall back to the first enabled item.
        let items = toolbar_model(&rt.state);
        let index = toolbar_cursor_index(&rt.state, &items).unwrap();
        assert_eq!(items[index], (id.to_owned(), false));
        assert_eq!(focused_key(&rt).as_deref(), Some("notes-toolbar"));
        key(&mut rt, rune::Key::Enter);
        rt.click(id);
        rt.frame(0.016);
        assert_eq!((rt.state.track, rt.state.clip), (0, to));
        assert_eq!(history(&rt.state), depth);
    }
    Ok(())
}
