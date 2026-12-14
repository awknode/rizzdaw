//! Browse project audio without touching the transport or reopening source files.
use super::{Page, Palette, Studio, Transition, session};
use rizz_core::{MediaId, MediaRef};
use rizz_media::PeakPyramid;
use rune::{El, Shape, TextEdit, TextStyle, Tx, canvas, el, text_input};
use std::{cell::RefCell, path::Path};

const EXAMPLES: [(&str, &str); 5] = [
    ("Night Market", "night-market/Night Market.rizz.json"),
    ("Afterglow Mix", "afterglow/Afterglow-Mix.rizz.json"),
    ("Gravity", "showcase/gravity/Gravity.rizz.json"),
    (
        "Neon Cathedral",
        "showcase/neon-cathedral/Neon Cathedral.rizz.json",
    ),
    (
        "Paper Lanterns",
        "showcase/paper-lanterns/Paper Lanterns.rizz.json",
    ),
];

#[derive(Default)]
pub struct State {
    search: TextEdit,
    selected: Option<MediaId>,
    // Score indexes arranged audio only. Keep one preview for unplaced sources.
    extra: RefCell<Option<(MediaId, PeakPyramid)>>,
}

fn place(s: &mut Studio, media: MediaId) {
    let Some(track) = s.song.doc().tracks().get(s.track).map(|t| t.id()) else {
        s.notice = "Select a track first".into();
        return;
    };
    let tick = s.position;
    let mut placed = None;
    s.run(|ctl| {
        placed = Some(ctl.place_media(media, track, tick)?);
        Ok(())
    });
    if let Some(id) = placed
        && let Some(index) = s.song.doc().tracks()[s.track]
            .clips()
            .iter()
            .position(|c| c.id() == id)
    {
        s.select_clip(s.track, index);
        s.switch(Page::Arrange);
        s.notice = "Placed project audio at playhead".into();
    }
}

fn waveform(s: &Studio, p: &Palette, id: MediaId, w: f32, h: f32) -> El {
    let mut extra = s.browser.extra.borrow_mut();
    let arranged = s.song.peaks.get(&id);
    if arranged.is_none() && extra.as_ref().is_none_or(|(cached, _)| *cached != id) {
        *extra = s
            .song
            .ctl
            .native_audio(id)
            .map(|pcm| (id, PeakPyramid::from_buffer(&pcm)));
    }
    let peaks = arranged.or_else(|| extra.as_ref().map(|(_, peaks)| peaks));
    let Some(peaks) = peaks else {
        return p.label("Audio offline", 13., 600., p.dim);
    };
    let mut shape = Shape::new().rect([0., h / 2., w, 1.], p.dim.alpha(0.4));
    let spp = peaks.frames() as f64 / f64::from(w);
    if let Some(level) = peaks.level(peaks.level_for_samples_per_pixel(spp)) {
        let step = spp / level.samples_per_pair() as f64;
        for x in 0..w as usize {
            let from = (x as f64 * step) as usize;
            let to = ((x + 1) as f64 * step).ceil() as usize;
            let mut peak = 0_f32;
            for ch in 0..peaks.channels() {
                for i in from..to {
                    if let Some((lo, hi)) = level.min_max(ch as usize, i) {
                        peak = peak.max(lo.abs()).max(hi.abs());
                    }
                }
            }
            let height = h * peak.min(1.);
            if height > 0. {
                shape = shape.rect([x as f32, (h - height) / 2., 1., height], p.accent);
            }
        }
    }
    canvas(shape.view_box(w, h)).size(w, h)
}

fn filename(m: &MediaRef) -> &str {
    m.path_relative()
        .unwrap_or(m.path_absolute())
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("Audio")
}

fn short(name: &str) -> String {
    if name.chars().count() > 28 {
        format!("{}…", name.chars().take(27).collect::<String>())
    } else {
        name.to_owned()
    }
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let list_w = 342. * u;
    let x = 388. * u;
    let preview_w = w - x - 244. * u;
    let query = s.browser.search.text.trim().to_lowercase();
    let mut items: Vec<&MediaRef> = s
        .song
        .doc()
        .media()
        .values()
        .map(|m| m.as_ref())
        .filter(|m| filename(m).to_lowercase().contains(&query))
        .collect();
    items.sort_by_cached_key(|m| filename(m).to_lowercase());
    let selected = items
        .iter()
        .position(|m| Some(m.id()) == s.browser.selected)
        .unwrap_or(0);
    let rows = ((h / u - 152.) / 34.).max(1.) as usize;
    let first = selected / rows * rows;
    let mut tree = el()
        .size(w, h)
        .fill(p.panel)
        .child(
            p.label(
                format!("PROJECT AUDIO    /    {}", items.len()),
                12.,
                700.,
                p.accent,
            )
            .absolute(18. * u, 18. * u),
        )
        .child(
            text_input(&s.browser.search, TextStyle::new(13. * u, 500.))
                .key("media-search")
                .label("Search project audio")
                .single_line()
                .placeholder("Search by filename", p.dim)
                .size(list_w, 34. * u)
                .padding(8. * u)
                .color(p.accent)
                .fill(p.bg)
                .radius(4. * u)
                .focus_ring(1., 1., p.accent)
                .on_edit(|s: &mut Studio| {
                    s.browser.selected = None;
                    &mut s.browser.search
                })
                .absolute(18. * u, 49. * u),
        )
        .child(
            p.label("OPEN EXAMPLE", 12., 700., p.accent)
                .absolute(w - 202. * u, 18. * u),
        );
    for (i, (title, relative)) in EXAMPLES.into_iter().enumerate() {
        tree = tree.child(
            p.control(&format!("example-{i}"), title, 184., false, |_| {})
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../../examples")
                        .join(relative);
                    s.request(Transition::Open(path), tx);
                })
                .absolute(w - 202. * u, (52. + i as f32 * 38.) * u),
        );
    }
    tree = tree
        .child(
            p.control("browser-open", "Open project…", 184., false, |_| {})
                .on_press(|s: &mut Studio, tx: &mut Tx| session::open(s, tx))
                .absolute(w - 202. * u, 260. * u),
        )
        .child(
            p.control("browser-import", "Import audio…", 184., false, |_| {})
                .on_press(|s: &mut Studio, tx: &mut Tx| session::import_dialog(s, tx))
                .absolute(w - 202. * u, 298. * u),
        );

    for (i, m) in items.iter().enumerate().skip(first).take(rows) {
        let id = m.id();
        tree = tree.child(
            p.control(
                &format!("media-{id}"),
                &short(filename(m)),
                list_w / u,
                i == selected,
                move |s| s.browser.selected = Some(id),
            )
            .label(filename(m).to_owned())
            .focus_selected(i == selected)
            .absolute(18. * u, (96. + (i - first) as f32 * 34.) * u),
        );
    }
    for (key, title, index, left) in [
        ("media-prev", "Previous", first.checked_sub(rows), 18.),
        ("media-next", "Next", Some(first + rows), 265.),
    ] {
        if let Some(m) = index.and_then(|i| items.get(i)) {
            let id = m.id();
            tree = tree.child(
                p.control(key, title, 95., false, move |s| {
                    s.browser.selected = Some(id)
                })
                .absolute(left * u, h - 44. * u),
            );
        }
    }
    let Some(m) = items.get(selected) else {
        let message = if query.is_empty() {
            "Import audio to add a source."
        } else {
            "No matching files."
        };
        return tree.child(
            p.label(message, 14., 500., p.dim)
                .absolute(18. * u, 102. * u),
        );
    };
    let id = m.id();
    let duration = m.length_frames() as f64 / f64::from(m.native_rate());
    let uses = s
        .song
        .doc()
        .tracks()
        .iter()
        .flat_map(|t| t.clips())
        .filter(|c| c.media() == id)
        .count();
    let track = s
        .song
        .doc()
        .tracks()
        .get(s.track)
        .map(|t| short(t.name()))
        .unwrap_or_else(|| "No track selected".into());
    let wave_h = h - 256. * u;
    tree.child(
        p.label("SOURCE PREVIEW", 12., 700., p.accent)
            .absolute(x, 18. * u),
    )
    .child(
        p.label(short(filename(m)), 19., 700., p.accent)
            .absolute(x, 48. * u),
    )
    .child(
        p.label(
            format!(
                "{duration:.2} s     /     {} Hz     /     {} ch     /     {uses} clips",
                m.native_rate(),
                m.channels()
            ),
            13.,
            500.,
            p.dim,
        )
        .absolute(x, 82. * u),
    )
    .child(
        el().size(preview_w, wave_h)
            .fill(p.bg)
            .absolute(x, 118. * u)
            .center()
            .child(waveform(s, p, id, preview_w - 20. * u, wave_h - 24. * u)),
    )
    .child(
        p.label(format!("Destination    /    {track}"), 14., 600., p.dim)
            .absolute(x, h - 104. * u),
    )
    .child(
        p.control("place-media", "Place at playhead", 170., true, move |s| {
            place(s, id)
        })
        .absolute(x, h - 64. * u),
    )
}
