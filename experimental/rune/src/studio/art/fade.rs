//! WI-FADEUNIT-85. Type milliseconds, store ticks, preview the interval
//! between the two absolute sample boundaries used by the render plan.
use super::{Clip, Color, El, Palette, Studio, TextStyle, el};
use crate::edit::{FadeEdge, FadeEntry};
use rizz_core::{ConstantTempoMap, Samples, TempoBpm, Ticks, TimeMap};
use std::sync::Arc;

const NS: u32 = 1_000_000_000;

fn ticks(text: &str, tempo: TempoBpm) -> Option<i64> {
    // Use the project's exact half-away clock on decimal nanoseconds.
    // Never round to a device frame before resolving the musical duration.
    if text.len() > 32 {
        return None;
    }
    let text = text.trim();
    let (whole, fractional) = text.split_once('.').unwrap_or((text, ""));
    if fractional.len() > 6 || whole.is_empty() && fractional.is_empty() {
        return None;
    }
    let mut ns = 0i64;
    for digit in whole.bytes().chain(fractional.bytes()) {
        if !digit.is_ascii_digit() {
            return None;
        }
        ns = ns.checked_mul(10)?.checked_add(i64::from(digit - b'0'))?;
    }
    ns = ns.checked_mul(10i64.pow(6 - fractional.len() as u32))?;
    Some(
        ConstantTempoMap::new(tempo, NS)
            .ok()?
            .samples_to_ticks(Samples(ns))
            .get(),
    )
}

fn edge_ticks(c: &Clip, edge: FadeEdge) -> i64 {
    match edge {
        FadeEdge::In => c.fade_in().get(),
        FadeEdge::Out => c.fade_out().get(),
    }
}

pub(super) fn frames(
    map: &ConstantTempoMap,
    edge: FadeEdge,
    start: Ticks,
    end: Ticks,
    length: i64,
    playable: i64,
) -> i64 {
    let sample = |at| map.ticks_to_samples(at).get();
    // schedule_clip rounds each absolute boundary before clamping each
    // fade independently to the PCM span that survives the source cut.
    match edge {
        FadeEdge::In => sample(start + Ticks(length)) - sample(start),
        FadeEdge::Out => sample(end) - sample(end - Ticks(length)),
    }
    .min(playable)
}

struct Preview {
    ends: (i64, i64),
    ticks: i64,
    frames: i64,
    rate: u32,
}

impl Preview {
    fn caption(&self) -> String {
        let ms = self.frames as f64 * 1000. / f64::from(self.rate);
        format!("{} ticks · {ms:.2} ms", self.ticks)
    }
}

fn selected(s: &Studio) -> Option<&Clip> {
    Some(
        s.song
            .doc()
            .tracks()
            .get(s.track)?
            .clips()
            .get(s.clip)?
            .as_ref(),
    )
}

const STALE: &str = "Clip or clock changed · reopen the fade";

fn can_edit(s: &Studio, floating: bool) -> bool {
    floating == s.layout.float_editor
        && (floating || s.page == crate::Page::Arrange)
        && !s.lost
        && !s.automation.active()
        && s.prompt.is_none()
        && s.forge.replace.is_none()
        && !s.dock.modal()
}

fn return_focus(tx: &mut rune::Tx, floating: bool, edge: FadeEdge) {
    let key = match (floating, edge) {
        (false, _) => "arrangement",
        (true, FadeEdge::In) => "inspector-fade-in",
        (true, FadeEdge::Out) => "inspector-fade-out",
    };
    tx.focus(key, true);
}

fn preview(s: &Studio, entry: &FadeEntry) -> Result<Preview, &'static str> {
    let c = selected(s).ok_or(STALE)?;
    if !can_edit(s, entry.floating)
        || !Arc::ptr_eq(s.song.doc(), &entry.snapshot)
        || entry.revision != s.song.ctl.document_revision()
        || entry.clip != c.id()
        || entry.rate != s.song.ctl.render_rate()
    {
        return Err(STALE);
    }
    let tempo = entry.snapshot.tempo();
    let n = ticks(&entry.edit.text, tempo).ok_or("Enter milliseconds · up to 6 decimals")?;
    let length = c.length().get();
    if n > length {
        return Err("Longer than clip");
    }
    let ends = match entry.edge {
        FadeEdge::In => (n, c.fade_out().get()),
        FadeEdge::Out => (c.fade_in().get(), n),
    };
    if ends.0 > length - ends.1 {
        return Err("Overlaps opposite fade");
    }
    let map = ConstantTempoMap::new(tempo, entry.rate).map_err(|_| STALE)?;
    Ok(Preview {
        ends,
        ticks: n,
        frames: frames(
            &map,
            entry.edge,
            c.start(),
            c.end(),
            n,
            s.song.ctl.audio_clip_frames(c),
        ),
        rate: entry.rate,
    })
}

fn submit(s: &mut Studio, tx: &mut rune::Tx) {
    let Some(mut entry) = s.edit.fade_entry.take() else {
        return;
    };
    match preview(s, &entry) {
        Ok(plan) => {
            let Some(c) = selected(s) else { return };
            let shape = c.fade_shape();
            s.run(|ctl| ctl.set_fade(entry.clip, plan.ends.0, plan.ends.1, shape));
            if s.notice.is_empty() {
                s.notice = format!(
                    "Fade · {} · {} frames at {} Hz",
                    plan.caption(),
                    plan.frames,
                    plan.rate
                );
                return_focus(tx, entry.floating, entry.edge);
                return;
            }
        }
        Err(STALE) => {
            s.notice = STALE.into();
            return_focus(tx, entry.floating, entry.edge);
            return;
        }
        Err(reason) => s.notice = reason.into(),
    }
    entry.rejected = Some(entry.edit.text.clone());
    s.edit.fade_entry = Some(entry);
}

pub(super) fn row(p: &Palette, s: &Studio, c: &Clip) -> El {
    let u = p.scale;
    let clip = c.id();
    let floating = s.layout.float_editor;
    let revision = s.song.ctl.document_revision();
    let mut row = el().size(245. * u, 26. * u);
    if let Some(entry) = s
        .edit
        .fade_entry
        .as_ref()
        .filter(|e| e.clip == clip && e.floating == floating)
    {
        let edge = entry.edge;
        let suffix = if edge == FadeEdge::In { "in" } else { "out" };
        let matches =
            move |e: &FadeEntry| e.clip == clip && e.edge == edge && e.floating == floating;
        let plan = preview(s, entry);
        let invalid = plan.is_err() || entry.rejected.as_ref() == Some(&entry.edit.text);
        let caption = match plan {
            Ok(plan) => plan.caption(),
            Err(reason) => reason.to_owned(),
        };
        let color = if invalid {
            Color::srgb(0xff647e)
        } else {
            p.accent
        };
        return row
            .key("inspector-fade-editor")
            .child(
                p.label(format!("{suffix} ms"), 10., 600., p.dim)
                    .absolute(0., 6. * u),
            )
            .child(
                rune::text_input(&entry.edit, TextStyle::new(12., 650.).lh(15.))
                    .key(format!("inspector-fade-{suffix}-entry"))
                    .label(format!("Fade {suffix} in milliseconds · {caption}"))
                    .single_line()
                    .size(71. * u, 22. * u)
                    .padding(2. * u)
                    .color(p.ink)
                    .fill(p.bg)
                    .radius(3.)
                    .border(1., color)
                    .focus_ring(2., 1., p.ink)
                    .help("Type milliseconds · Enter applies · Escape cancels")
                    .on_edit_opt(move |s: &mut Studio| {
                        let entry = s.edit.fade_entry.as_mut().filter(|e| matches(e))?;
                        Some(&mut entry.edit)
                    })
                    .on_submit(move |s: &mut Studio, tx| {
                        if s.edit.fade_entry.as_ref().is_some_and(matches) {
                            submit(s, tx);
                        }
                    })
                    .on_focus_change(move |s: &mut Studio, focused, _| {
                        if !focused && s.edit.fade_entry.as_ref().is_some_and(matches) {
                            s.edit.fade_entry = None;
                        }
                    })
                    .on_key_preview(move |s: &mut Studio, event, tx: &mut rune::Tx| {
                        if event.key != rune::Key::Escape
                            || !s.edit.fade_entry.as_ref().is_some_and(matches)
                        {
                            return false;
                        }
                        s.edit.fade_entry = None;
                        return_focus(tx, floating, edge);
                        true
                    })
                    .absolute(40. * u, 0.),
            )
            .child(
                p.label(&caption, 10., 550., color)
                    .max_w(126. * u)
                    .truncate()
                    .help(caption)
                    .absolute(117. * u, 6. * u),
            );
    }
    row = row.child(p.label("Fades", 11.5, 550., p.dim).absolute(0., 6. * u));
    let rate = s.song.ctl.render_rate();
    let Ok(map) = ConstantTempoMap::new(s.song.doc().tempo(), rate) else {
        return row;
    };
    let playable = s.song.ctl.audio_clip_frames(c);
    for (edge, suffix, x) in [(FadeEdge::In, "in", 63.), (FadeEdge::Out, "out", 155.)] {
        let n = edge_ticks(c, edge);
        let span = frames(&map, edge, c.start(), c.end(), n, playable);
        let ms = span as f64 * 1000. / f64::from(rate);
        // Seed from the tick length, not the rounded frame readout. A
        // submit without typing must round-trip at every session rate.
        let seed = n as f64 * 60000. / (rizz_core::PPQ as f64 * s.song.doc().tempo().get());
        row = row.child(
            el().key(format!("inspector-fade-{suffix}"))
                .focusable(true)
                .focus_ring(2., 1., p.ink)
                .disabled(!can_edit(s, floating))
                .size(86. * u, 22. * u)
                .radius(3.)
                .fill(p.bg)
                .clip_soft(0.)
                .label(format!(
                    "Fade {suffix} · {n} ticks · {span} frames · edit milliseconds"
                ))
                .child(
                    p.label(format!("{suffix} {ms:.2} ms"), 10.5, 600., p.ink)
                        .max_w(82. * u)
                        .truncate(),
                )
                .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                    if !can_edit(s, floating)
                        || s.song.ctl.document_revision() != revision
                        || s.song.ctl.render_rate() != rate
                        || selected(s).is_none_or(|c| c.id() != clip)
                    {
                        return;
                    }
                    let mut edit = rune::TextEdit::new(format!("{seed:.6}"));
                    edit.anchor = 0;
                    edit.focus = edit.text.len();
                    s.edit.fade_entry = Some(FadeEntry {
                        snapshot: s.song.doc().clone(),
                        revision,
                        rate,
                        clip,
                        edge,
                        floating,
                        edit,
                        rejected: None,
                    });
                    let key = format!("inspector-fade-{suffix}-entry");
                    tx.focus(key.clone(), false);
                    tx.select_all_text(key);
                })
                .absolute(x * u, 0.),
        );
    }
    row
}

#[test]
fn inspector_fade_decimal_half_ticks_and_rounded_endpoints() {
    let tempo = TempoBpm::DEFAULT;
    assert_eq!(ticks("101", tempo), Some(194));
    assert_eq!(ticks(".25", tempo), Some(0));
    assert_eq!(ticks("100", TempoBpm::new(140.).unwrap()), Some(224));
    let slow = TempoBpm::new(125.).unwrap();
    for (input, expected) in [(".249999", 0), (".25", 1), ("0.250001", 1), ("10.75", 22)] {
        assert_eq!(ticks(input, slow), Some(expected));
    }
    for bad in [
        "",
        ".",
        "-0.1",
        "inf",
        "NaN",
        "1e-9",
        "0.1234567",
        "9223372036854.775808",
    ] {
        assert_eq!(ticks(bad, tempo), None, "{bad}");
    }
    // At 44.1 kHz the edges are 345, 368 and 390. The two one-tick
    // fades touch and must consume exactly 45 frames, not 2 × 23.
    let map = ConstantTempoMap::new(tempo, 44_100).unwrap();
    assert_eq!(frames(&map, FadeEdge::In, Ticks(15), Ticks(17), 1, 45), 23);
    assert_eq!(frames(&map, FadeEdge::Out, Ticks(15), Ticks(17), 1, 45), 22);
    for edge in [FadeEdge::In, FadeEdge::Out] {
        assert_eq!(frames(&map, edge, Ticks(17), Ticks(34), 17, 391), 391);
        assert_eq!(frames(&map, edge, Ticks(17), Ticks(34), 17, 390), 390);
    }
}
