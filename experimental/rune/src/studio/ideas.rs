//! Local mix ideas. Only the exact variation reviewed on screen can be applied.
use super::{Page, Palette, Studio};
use rizz_core::{TrackId, time::TICKS_PER_BAR};
use rizzdaw_rune::controller::ideas::{Plot, Preview};
use rune::{
    El, FileDialogOptions, LineCap, Shape, TextEdit, TextStyle, Tx, canvas, el, text_input,
};
use std::sync::Arc;

#[derive(Default)]
pub struct State {
    phrase: TextEdit,
    preview: Option<Preview>,
    revision: u64,
    feedback: String,
}

impl State {
    fn reset(&mut self) {
        self.preview = None;
        self.feedback.clear();
        self.revision = self.revision.wrapping_add(1);
    }
}

fn selected(s: &Studio) -> Option<TrackId> {
    s.song.doc().tracks().get(s.track).map(|t| t.id())
}

fn preview(s: &mut Studio) {
    s.ideas.reset();
    if let Some(id) = selected(s) {
        match s.song.ctl.preview_idea(id, &s.ideas.phrase.text) {
            Ok(plan) => s.ideas.preview = Some(plan),
            Err(e) => s.ideas.feedback = e.to_string(),
        }
    }
}

fn dialog(s: &mut Studio, tx: &mut Tx, save: bool) {
    let Some(id) = selected(s) else { return };
    let snapshot = Arc::downgrade(s.song.doc());
    let revision = s.ideas.revision;
    let options = FileDialogOptions {
        title: if save {
            "Save a new Ideas recipe"
        } else {
            "Preview Ideas recipe"
        }
        .into(),
        file_name: save.then(|| "recipe.json".into()),
        ..Default::default()
    }
    .filter("JSON recipe", &["json"]);
    let valid = move |s: &Studio| {
        s.page == Page::Ideas
            && s.prompt.is_none()
            && selected(s) == Some(id)
            && revision == s.ideas.revision
            && snapshot.ptr_eq(&Arc::downgrade(s.song.doc()))
    };
    if save {
        tx.save_file(options, move |s: &mut Studio, result, _| {
            if !valid(s) {
                return;
            }
            let Some(plan) = s
                .ideas
                .preview
                .as_ref()
                .filter(|p| p.matches(s.song.doc(), id))
            else {
                return;
            };
            s.ideas.feedback = match result {
                Ok(Some(path)) => match plan.save_recipe(path) {
                    Ok(()) => "Recipe saved".into(),
                    Err(e) => e.to_string(),
                },
                Ok(None) => return,
                Err(e) => e.to_string(),
            };
        });
    } else {
        tx.open_file(options, move |s: &mut Studio, result, _| {
            if !valid(s) {
                return;
            }
            let path = match result {
                Ok(Some(path)) => path,
                Ok(None) => return,
                Err(e) => {
                    s.ideas.feedback = e.to_string();
                    return;
                }
            };
            s.ideas.reset();
            match s.song.ctl.load_idea(id, &path) {
                Ok((phrase, plan)) => {
                    s.ideas.phrase = TextEdit::new(&phrase);
                    s.ideas.preview = Some(plan);
                    s.ideas.feedback = "Recipe loaded · Review before applying".into();
                }
                Err(e) => s.ideas.feedback = e.to_string(),
            }
        });
    }
}

fn chart(p: &Palette, plot: Plot<'_>, w: f32, h: f32) -> El {
    let u = p.scale;
    let mut panel = el().size(w * u, h * u).radius(6. * u).fill(p.bg);
    let grid = p.dim.mix(p.bg, 0.72);
    let mut shape = Shape::new();
    let left = 82.;
    let span = w - left - 36.;
    let bottom = h - 36.;
    for i in 0..=4 {
        let x = left + span * i as f32 / 4.;
        shape = shape.line([x, 20.], [x, bottom], 1., LineCap::Butt, grid);
        let label = match &plot {
            Plot::Curve(..) if i == 4 => continue,
            Plot::Curve(..) => format!("Bar {}", i + 1),
            Plot::Level(_) => format!("{} dB", -24 + i * 6),
        };
        panel = panel.child(
            p.label(label, 11., 550., p.dim)
                .absolute((x - 12.) * u, (bottom + 9.) * u),
        );
    }
    match plot {
        Plot::Level(db) => {
            let y = bottom / 2. + 10.;
            shape = shape
                .line([left, y], [left + span, y], 3., LineCap::Round, grid)
                .line(
                    [left + span * (1. + db / 24.), y],
                    [left + span, y],
                    6.,
                    LineCap::Round,
                    p.accent,
                );
        }
        Plot::Curve(points, min, max, unit) => {
            for (y, v) in [(20., max), (bottom, min)] {
                shape = shape.line([left, y], [left + span, y], 1., LineCap::Butt, grid);
                panel = panel.child(
                    p.label(format!("{v} {unit}"), 11., 550., p.dim)
                        .absolute(12. * u, (y - 7.) * u),
                );
            }
            let mut last = None;
            for point in points {
                let value = if unit == "Hz" {
                    (point.value / min).log2() / (max / min).log2()
                } else {
                    (point.value - min) / (max - min)
                };
                let x = left + span * point.tick as f32 / (4 * TICKS_PER_BAR) as f32;
                let y = bottom - (bottom - 20.) * value;
                if let Some(from) = last {
                    shape = shape.line(from, [x, y], 3., LineCap::Round, p.accent);
                }
                shape = shape.rounded_rect([x - 4., y - 4., 8., 8.], 4., p.accent);
                last = Some([x, y]);
            }
            if let Some([x, y]) = last {
                shape = shape.line([x, y], [left + span, y], 2., LineCap::Round, p.accent);
            }
        }
    }
    panel.child(
        canvas(shape.view_box(w, h))
            .size(w * u, h * u)
            .absolute(0., 0.),
    )
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let width = w / u;
    let height = h / u;
    let mut panel = el().key("ideas-panel").size(w, h).fill(p.bg);
    let Some(track) = s.song.doc().tracks().get(s.track) else {
        return panel.child(
            p.label("Select a track to preview mix ideas.", 16., 650., p.dim)
                .absolute(32. * u, 32. * u),
        );
    };
    let id = track.id();
    let state = &s.ideas;
    let revision = state.revision;
    let right = width - 450.;
    panel = panel
        .child(
            el().size(370. * u, h - 24. * u)
                .radius(8. * u)
                .fill(p.panel)
                .absolute(12. * u, 12. * u),
        )
        .child(
            el().size((right + 44.) * u, h - 24. * u)
                .radius(8. * u)
                .fill(p.panel)
                .absolute(394. * u, 12. * u),
        )
        .child(
            p.label("IDEAS    /    LOCAL MIX ASSISTANT", 12., 700., p.accent)
                .absolute(30. * u, 28. * u),
        )
        .child(
            p.label(
                track.name().chars().take(27).collect::<String>(),
                18.,
                700.,
                p.dim,
            )
            .absolute(30. * u, 55. * u),
        )
        .child(
            text_input(&state.phrase, TextStyle::new(14. * u, 550.))
                .key("ideas-phrase")
                .label("Mix phrase")
                .single_line()
                .max_len(160)
                .placeholder("Type a phrase", p.dim)
                .size(240. * u, 34. * u)
                .padding(7. * u)
                .color(p.accent)
                .fill(p.bg)
                .radius(4. * u)
                .on_edit(|s: &mut Studio| {
                    s.ideas.reset();
                    &mut s.ideas.phrase
                })
                .on_submit(|s: &mut Studio, _| preview(s))
                .absolute(30. * u, 94. * u),
        )
        .child(
            p.control("ideas-preview", "Preview", 86., false, preview)
                .absolute(278. * u, 97. * u),
        )
        .child(
            p.label(
                "Or type: Make space for [track]  /  Send to [bus]",
                12.,
                500.,
                p.dim,
            )
            .absolute(30. * u, 335. * u),
        )
        .child(
            p.control("ideas-load", "Load recipe…", 134., false, |_| {})
                .on_press(|s: &mut Studio, tx: &mut Tx| dialog(s, tx, false))
                .absolute(230. * u, h - 57. * u),
        );
    for (key, label, x, index) in [
        ("ideas-prev", "‹ Track", 30., s.track.checked_sub(1)),
        ("ideas-next", "Track ›", 122., s.track.checked_add(1)),
    ] {
        let index = index.filter(|i| *i < s.song.doc().tracks().len());
        panel = panel.child(
            p.control(key, label, 84., false, move |s| {
                if let Some(i) = index.filter(|i| *i < s.song.doc().tracks().len()) {
                    s.select_track(i);
                    s.ideas.reset();
                }
            })
            .disabled(index.is_none())
            .absolute(x * u, h - 57. * u),
        );
    }
    for (i, phrase) in s.song.ctl.idea_suggestions(id).into_iter().enumerate() {
        let (x, y, bw) = if i < 6 {
            (
                30. + 171. * (i % 2) as f32,
                147. + 37. * (i / 2) as f32,
                163.,
            )
        } else {
            (30., 258. + 37. * (i - 6) as f32, 334.)
        };
        let label = phrase.chars().take(42).collect::<String>();
        panel = panel.child(
            p.control(
                &format!("ideas-chip-{i}"),
                &label,
                bw,
                state.phrase.text.eq_ignore_ascii_case(&phrase),
                move |s| {
                    s.ideas.phrase = TextEdit::new(&phrase);
                    preview(s);
                },
            )
            .absolute(x * u, y * u),
        );
    }
    let x = 416. * u;
    let current = state
        .preview
        .as_ref()
        .filter(|plan| plan.matches(s.song.doc(), id));
    let feedback = if current.is_none() && state.preview.is_some() {
        "Project or track changed · Preview again"
    } else {
        &state.feedback
    };
    panel = panel.child(
        p.label(
            feedback.chars().take(90).collect::<String>(),
            12.,
            600.,
            p.accent,
        )
        .absolute(x, h - 91. * u),
    );
    let Some(plan) = current else {
        return panel
            .child(
                p.label("Compare three variations", 23., 700., p.accent)
                    .absolute(x, 55. * u),
            )
            .child(
                p.label(
                    "Choose a phrase or load a recipe. Nothing changes until you apply.",
                    14.,
                    500.,
                    p.dim,
                )
                .absolute(x, 105. * u),
            );
    };
    let (title, plot) = plan.plot();
    panel = panel
        .child(p.label(title, 21., 700., p.accent).absolute(x, 29. * u))
        .child(chart(p, plot, right, height - 273.).absolute(x, 115. * u))
        .child(
            p.label(
                plan.summary().chars().take(90).collect::<String>(),
                13.,
                550.,
                p.dim,
            )
            .absolute(x, h - 136. * u),
        );
    for (i, label) in plan.labels().into_iter().enumerate() {
        let step = (right + 8.) / 3.;
        panel = panel.child(
            p.control(
                &format!("ideas-choice-{i}"),
                label,
                step - 8.,
                i == plan.active(),
                move |s| {
                    if let Some(plan) = s.ideas.preview.as_mut() {
                        plan.choose(i);
                        s.ideas.revision = s.ideas.revision.wrapping_add(1);
                        s.ideas.feedback.clear();
                    }
                },
            )
            .absolute(x + i as f32 * step * u, 69. * u),
        );
    }
    panel
        .child(
            p.control("ideas-save", "Save recipe…", 132., false, |_| {})
                .on_press(|s: &mut Studio, tx: &mut Tx| dialog(s, tx, true))
                .absolute(x, h - 57. * u),
        )
        .child(
            p.label("One undo step", 12., 550., p.dim)
                .absolute(w - 270. * u, h - 52. * u),
        )
        .child(
            p.control("ideas-apply", "Apply", 125., true, move |s| {
                if s.page != Page::Ideas
                    || s.prompt.is_some()
                    || revision != s.ideas.revision
                    || selected(s) != Some(id)
                {
                    return;
                }
                let Some(plan) = s.ideas.preview.take() else {
                    return;
                };
                s.run(|c| c.apply_idea(id, &plan));
                s.ideas.reset();
                if s.notice.is_empty() {
                    s.ideas.feedback = "Idea applied · Ctrl+Z to undo".into();
                } else {
                    s.ideas.preview = Some(plan);
                    s.ideas.feedback = s.notice.clone();
                }
            })
            .absolute(w - 159. * u, h - 57. * u),
        )
}
