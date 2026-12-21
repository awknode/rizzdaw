//! Take lanes with a common phrase grid. All decisions come from the live document.
use super::{Palette, Studio};
use rizz_core::ClipId;
use rune::{El, el};
use std::{ops::Range, sync::Arc};

#[derive(Default)]
pub struct State {
    page: usize,
    fine: bool,
}

pub fn toggle_auto(s: &mut Studio) {
    s.song.ctl.toggle_auto_crossfade();
    s.notice = if s.song.ctl.auto_crossfade() {
        "Automatic crossfades on · Move or trim clips into a partial overlap"
    } else {
        "Automatic crossfades off"
    }
    .into();
}

pub fn crossfade(s: &mut Studio) {
    let mut ids = s.edit.group.clone();
    if ids.is_empty()
        && let Some(c) = s.selected()
    {
        ids.insert(c.id());
    }
    let group = s.edit.group.clone();
    s.run(|ctl| ctl.toggle_crossfade(&ids));
    s.edit.group = group;
}

fn pick(s: &Studio, id: ClipId, span: Option<Range<i64>>) -> impl Fn(&mut Studio) + use<> {
    let doc = s.song.doc().clone();
    move |s| {
        s.run(|ctl| {
            anyhow::ensure!(
                Arc::ptr_eq(&doc, ctl.project()),
                "Take stack changed; choose again"
            );
            ctl.comp_take(id, span.clone())
        });
        if !Arc::ptr_eq(&doc, s.song.doc())
            && let Some(i) = s
                .song
                .doc()
                .tracks()
                .get(s.track)
                .and_then(|t| t.clips().iter().position(|c| c.id() == id))
        {
            s.select_clip(s.track, i);
        }
    }
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let width = w / u;
    let mut panel = el().size(w, h).fill(p.panel).child(
        p.label("Comp  /  Crossfade", 22., 700., p.accent)
            .absolute(24. * u, 16. * u),
    );
    let auto = s.song.ctl.auto_crossfade();
    panel = panel.child(
        p.control(
            "comp-auto",
            if auto { "Auto on" } else { "Auto off" },
            86.,
            auto,
            toggle_auto,
        )
        .label("Automatic crossfades on move and trim")
        .absolute(264. * u, 16. * u),
    );
    let tracks = s.song.doc().tracks();
    let Some(track) = tracks.get(s.track) else {
        return panel.child(
            p.label("Add an audio track to begin.", 15., 550., p.dim)
                .absolute(24. * u, 72. * u),
        );
    };
    let short = |name: &str| name.chars().take(17).collect::<String>();
    let title = format!(
        "{:02}  {}    /    Clip {} of {}",
        s.track + 1,
        short(track.name()),
        (s.clip + 1).min(track.clips().len()),
        track.clips().len()
    );
    if width >= 1040. {
        panel = panel.child(p.label(title, 14., 600., p.dim).absolute(362. * u, 21. * u));
    }
    for (j, (label, delta)) in [
        ("‹ Track", -1),
        ("Track ›", 1),
        ("‹ Clip", -1),
        ("Clip ›", 1),
    ]
    .into_iter()
    .enumerate()
    {
        panel = panel.child(
            p.control(&format!("comp-nav-{j}"), label, 78., false, move |s| {
                if j < 2 {
                    if let Some(i) = s.track.checked_add_signed(delta)
                        && i < s.song.doc().tracks().len()
                    {
                        s.select_track(i);
                    }
                } else if let Some(i) = s.clip.checked_add_signed(delta)
                    && s.song
                        .doc()
                        .tracks()
                        .get(s.track)
                        .is_some_and(|t| i < t.clips().len())
                {
                    s.select_clip(s.track, i);
                }
                s.comp.page = 0;
            })
            .absolute((width - 356. + 84. * j as f32) * u, 16. * u),
        );
    }
    let Some(clip) = s.selected() else {
        return panel.child(
            p.label("Choose a track containing audio clips.", 15., 550., p.dim)
                .absolute(24. * u, 72. * u),
        );
    };
    let ctl = &s.song.ctl;
    let stack = match ctl.take_stack(clip.id()) {
        Ok(stack) => stack,
        Err(reason) => {
            let hint = "Overlap two clips in Arrange. The incoming clip must extend past the first; keep other layers clear.";
            panel = panel
                .child(
                    p.label("Equal-power transitions", 18., 650., p.accent)
                        .absolute(24. * u, 74. * u),
                )
                .child(p.label(hint, 14., 500., p.dim).absolute(24. * u, 108. * u));
            let mut y = 154.;
            for i in [s.clip.checked_sub(1), Some(s.clip)].into_iter().flatten() {
                let Some(b) = track.clips().get(i + 1) else {
                    continue;
                };
                let a = &track.clips()[i];
                if b.start() >= a.end() {
                    continue;
                }
                let (left, right) = (a.id(), b.id());
                let text = format!(
                    "{:02}   {}    →    {:02}   {}     /     {}–{} ticks",
                    i + 1,
                    short(a.name()),
                    i + 2,
                    short(b.name()),
                    b.start().get(),
                    a.end().get().min(b.end().get())
                );
                panel = panel.child(p.label(text, 15., 600., p.dim).absolute(24. * u, y * u));
                panel = match ctl.crossfade_state(left, right) {
                    Ok(on) => panel.child(
                        p.control(
                            &format!("comp-crossfade-{i}"),
                            if on {
                                "Remove crossfade"
                            } else {
                                "Crossfade overlap"
                            },
                            170.,
                            on,
                            move |s| s.run(|c| c.set_crossfade(left, right, !on)),
                        )
                        .absolute((width - 194.) * u, (y - 4.) * u),
                    ),
                    Err(e) => panel.child(
                        p.label(e.to_string(), 13., 550., p.dim)
                            .absolute(24. * u, (y + 22.) * u),
                    ),
                };
                y += 60.;
            }
            return panel.child(
                p.label(format!("Take lanes    /    {reason}"), 14., 600., p.dim)
                    .absolute(24. * u, (y + 8.) * u),
            );
        }
    };
    let first = stack.takes[0];
    let start = first.start().get();
    let end = first.end().get();
    let columns = first.length().get().min(if s.comp.fine { 16 } else { 8 });
    let edge = |i: i64| {
        start + (i128::from(first.length().get()) * i128::from(i) / i128::from(columns)) as i64
    };
    let rows = ((h / u - 158.) / 40.).floor().max(1.) as usize;
    let pages = stack.takes.len().div_ceil(rows);
    let page = s.comp.page.min(pages - 1);
    let status = format!(
        "{} takes    /    {}–{} ticks    /    {} regions",
        stack.takes.len(),
        start,
        end,
        stack.regions.len()
    );
    let hint = "Pick a numbered phrase or use a whole take.  •  Mixed phrase     /     Loop picks the intersection with your loop range.";
    let resolution = if s.comp.fine { "16 slices" } else { "8 slices" };
    panel = panel
        .child(p.label(status, 14., 600., p.dim).absolute(24. * u, 66. * u))
        .child(
            p.control("comp-resolution", resolution, 90., false, |s| {
                s.comp.fine = !s.comp.fine
            })
            .absolute((width - 230.) * u, 60. * u),
        )
        .child(
            p.control(
                "comp-revert",
                "Revert",
                104.,
                false,
                pick(s, first.id(), None),
            )
            .absolute((width - 128.) * u, 60. * u),
        )
        .child(p.label(hint, 13., 500., p.dim).absolute(24. * u, 108. * u));
    if pages > 1 {
        panel = panel
            .child(
                p.control("comp-prev", "Prev", 60., false, move |s| {
                    s.comp.page = page.saturating_sub(1)
                })
                .absolute((width - 478.) * u, 60. * u),
            )
            .child(
                p.label(format!("{} / {pages}", page + 1), 13., 600., p.dim)
                    .absolute((width - 408.) * u, 65. * u),
            )
            .child(
                p.control("comp-next", "Next", 60., false, move |s| {
                    s.comp.page = (page + 1).min(pages - 1)
                })
                .absolute((width - 300.) * u, 60. * u),
            );
    }
    let step = (width - 402.) / columns as f32;
    for (i, take) in stack.takes.iter().enumerate().skip(page * rows).take(rows) {
        let y = (144. + 40. * (i % rows) as f32) * u;
        let id = take.id();
        let title = format!("{:02}   {}", i + 1, short(take.name()));
        panel = panel
            .child(
                p.label(title, 14., 600., p.dim)
                    .absolute(24. * u, y + 5. * u),
            )
            .child(
                p.control(
                    &format!("comp-all-{i}"),
                    "Use all",
                    80.,
                    stack.regions.len() == 1 && stack.regions[0].0 == i,
                    pick(s, id, Some(start..end)),
                )
                .absolute((width - 188.) * u, y),
            );
        if let Some((a, b)) = s.song.doc().loop_range() {
            let span = a.get().max(start)..b.get().min(end);
            if !span.is_empty() {
                panel = panel.child(
                    p.control(
                        &format!("comp-loop-{i}"),
                        "Loop",
                        76.,
                        false,
                        pick(s, id, Some(span.clone())),
                    )
                    .label(format!(
                        "Pick take {} for ticks {}–{}",
                        i + 1,
                        span.start,
                        span.end
                    ))
                    .absolute((width - 100.) * u, y),
                );
            }
        }
        for j in 0..columns {
            let span = edge(j)..edge(j + 1);
            let mut active = false;
            let mut partial = false;
            for (pass, r) in &stack.regions {
                if *pass == i && r.start < span.end && span.start < r.end {
                    active = r.start <= span.start && r.end >= span.end;
                    partial = !active;
                    break;
                }
            }
            let label = if partial {
                "•".to_owned()
            } else {
                (j + 1).to_string()
            };
            panel = panel.child(
                p.control(
                    &format!("comp-pick-{i}-{j}"),
                    &label,
                    step - 4.,
                    active,
                    pick(s, id, Some(span.clone())),
                )
                .label(format!("Take {} ticks {}–{}", i + 1, span.start, span.end))
                .absolute((206. + step * j as f32) * u, y),
            );
        }
    }
    panel
}
