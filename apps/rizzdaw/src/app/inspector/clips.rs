use super::*;
use rizz_core::{Clip, ClipId, Document, FadeShape, Ticks, edit::TrimEdge};
use rizzdaw_cli::clip_gain::ClipGain;
use std::collections::HashSet;

pub(super) fn clip_level(text: &str) -> Result<Db, String> {
    if text == ClipGain::SILENCE {
        return Ok(Db::NEG_INF);
    }
    // Validate before narrowing to f32, as the recipe catalog does.
    text.parse::<f64>()
        .ok()
        .filter(|v| (f64::from(ClipGain::MIN_DB)..=f64::from(ClipGain::MAX_DB)).contains(v))
        .and_then(|v| Db::new(v as f32))
        .ok_or_else(|| {
            format!(
                "Enter {} to +{} dB, or -inf for silence",
                ClipGain::MIN_DB,
                ClipGain::MAX_DB
            )
        })
}

#[derive(Clone, Copy)]
enum Property {
    Move(i64),
    Duration(i64),
    Trim(i64),
    Gain(Db),
    In(i64),
    Out(i64),
    Shape(FadeShape),
}

impl Property {
    fn command(self, c: &Clip) -> Option<EditCommand> {
        let clip = c.id();
        match self {
            Self::Move(dx) => (dx != 0).then_some(EditCommand::MoveClip {
                clip,
                dx: Ticks(dx),
                to_track: None,
            }),
            Self::Duration(len) => (len != c.length().get()).then(|| EditCommand::TrimClip {
                clip,
                edge: TrimEdge::End,
                delta: Ticks(len - c.length().get()),
            }),
            Self::Trim(dx) => (dx != 0).then_some(EditCommand::TrimClip {
                clip,
                edge: TrimEdge::Start,
                delta: Ticks(dx),
            }),
            Self::Gain(_) => None, // Planned against the parent track before filtering no-ops.
            Self::In(_) | Self::Out(_) | Self::Shape(_) => {
                let before = (c.fade_in(), c.fade_out(), c.fade_shape());
                let (mut fade_in, mut fade_out, mut shape) = before;
                match self {
                    Self::In(n) => fade_in = Ticks(n),
                    Self::Out(n) => fade_out = Ticks(n),
                    Self::Shape(s) => shape = s,
                    _ => return None,
                }
                (before != (fade_in, fade_out, shape)).then_some(EditCommand::SetFade {
                    clip,
                    fade_in,
                    fade_out,
                    shape,
                })
            }
        }
    }
}

fn ticks(text: &str) -> Result<i64, String> {
    text.parse::<u32>()
        .map(i64::from)
        .map_err(|_| "Enter a whole number of ticks (960 per beat)".into())
}

fn common<T: PartialEq>(clips: &[&Clip], get: impl Fn(&Clip) -> T) -> Option<T> {
    let value = get(clips.first()?);
    clips.iter().all(|c| get(c) == value).then_some(value)
}

pub(super) fn show(
    ui: &mut Ui,
    doc: &Document,
    selected: &[ClipId],
    intents: &mut Intents,
) -> Result<Option<Change>, String> {
    let ids: HashSet<_> = selected.iter().copied().collect();
    let mut clips = Vec::with_capacity(ids.len());
    let mut color = AQUA;
    for track in doc.tracks() {
        for clip in track.clips().iter().filter(|c| ids.contains(&c.id())) {
            color = color32(clip.color().unwrap_or(track.color()));
            clips.push(clip.as_ref());
        }
    }
    let Some(first) = clips.iter().min_by_key(|c| c.start()) else {
        return Ok(None);
    };
    let single = clips.len() == 1;
    let start = first.start().get();
    let media = doc.media().get(&first.media());
    if single {
        let name = if first.name().is_empty() {
            media
                .and_then(|m| m.path_absolute().rsplit(['/', '\\']).next())
                .unwrap_or("Audio")
        } else {
            first.name()
        };
        title(ui, "CLIP", name, color);
    } else {
        title(ui, "CLIPS", &format!("{} selected", clips.len()), AQUA);
        ui.label(signal::hint(
            "Start moves the group. Other values apply to each clip.",
        ));
    }
    let mut property = None;
    signal::inset().show(ui, |ui| -> Result<(), String> {
        ui.horizontal(|ui| {
            signal::section(ui, "TIMING", AQUA);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(signal::value(format!("{}.{:02}.{:03}", start/3840+1, start%3840/960+1, start%960)))
                    .on_hover_text("Start · bar.beat.tick");
            });
        });
        if let Some(s) = field(ui, "Start", start.to_string(), "ticks", "Move the selection · tick 0 is bar 1") {
            property = Some(Property::Move(ticks(&s)? - start));
        }
        if let Some(s) = field(ui, "Duration", common(&clips, Clip::length).map(|n| n.get().to_string()).unwrap_or_default(), "ticks", "Trim the right edge · 960 ticks per beat") {
            property = Some(Property::Duration(ticks(&s)?));
        }
        if let Some(s) = field(ui, "Trim left", "0".into(), "ticks", "Signed change · positive removes the beginning, negative restores it. Keeps the end fixed.") {
            property = Some(Property::Trim(s.parse::<i32>().map(i64::from).map_err(|_| "Enter a signed number of ticks")?));
        }
        ui.label(signal::hint("960 ticks = 1 beat  ·  4 beats = 1 bar"));
        Ok(())
    }).inner?;
    signal::inset()
        .show(ui, |ui| -> Result<(), String> {
            ui.horizontal(|ui| {
                signal::section(ui, "LEVEL & FADES", LILAC);
            });
            if let Some(s) = field(
                ui,
                "Gain",
                common(&clips, Clip::gain_db)
                    .map(|v| v.get().to_string())
                    .unwrap_or_default(),
                "dB",
                "Clip gain before devices · maximum +24 dB",
            ) {
                property = Some(Property::Gain(clip_level(&s)?));
            }
            if single {
                envelope(ui, first, color);
            }
            if let Some(s) = field(
                ui,
                "Fade in",
                common(&clips, Clip::fade_in)
                    .map(|v| v.get().to_string())
                    .unwrap_or_default(),
                "ticks",
                "Fade up from silence",
            ) {
                property = Some(Property::In(ticks(&s)?));
            }
            if let Some(s) = field(
                ui,
                "Fade out",
                common(&clips, Clip::fade_out)
                    .map(|v| v.get().to_string())
                    .unwrap_or_default(),
                "ticks",
                "Fade down to silence",
            ) {
                property = Some(Property::Out(ticks(&s)?));
            }
            let shape = common(&clips, Clip::fade_shape);
            ui.columns(2, |cols| {
                for (col, (name, s)) in cols.iter_mut().zip([
                    ("Linear", FadeShape::Linear),
                    ("Equal power", FadeShape::EqualPower),
                ]) {
                    if col
                        .add_sized(
                            [col.available_width(), 26.],
                            Button::new(name).selected(shape == Some(s)),
                        )
                        .clicked()
                    {
                        property = Some(Property::Shape(s));
                    }
                }
            });
            Ok(())
        })
        .inner?;
    if single && let Some(media) = media {
        ui.horizontal(|ui| {
            signal::section(ui, "SOURCE", AQUA);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .button("Edit in Studio")
                    .on_hover_text("Open the source editor · sampler pitch, notes or drums")
                    .clicked()
                {
                    intents.command(CommandId::EditSelectedClip);
                }
            });
        });
        signal::summary(ui, media.path_absolute());
        ui.label(signal::value(format!(
            "{} Hz  ·  {} ch",
            media.native_rate(),
            media.channels()
        )));
        ui.label(signal::value(format!(
            "Offset  {} frames",
            first.source_offset().get()
        )));
    }
    if let Some(Property::Gain(db)) = property {
        let mut commands = Vec::new();
        for track in doc.tracks() {
            for clip in track.clips().iter().filter(|c| ids.contains(&c.id())) {
                commands.extend(ClipGain::plan(track, clip.id(), db)?.command());
            }
        }
        if ids.len() != clips.len() {
            return Err("Selection changed. Select the clips again.".into());
        }
        return Ok(Some(Change::Clips(commands)));
    }
    Ok(property.map(|p| Change::Clips(clips.iter().filter_map(|c| p.command(c)).collect())))
}

/// Miniature amplitude envelope; widths are fractions of the clip, not grid steps.
fn envelope(ui: &mut Ui, clip: &Clip, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 5., theme::BG);
    let r = rect.shrink(5.);
    let scale = r.width() / clip.length().get() as f32;
    let mut points = Vec::with_capacity(34);
    for (x, width) in [
        (r.left(), scale * clip.fade_in().get() as f32),
        (r.right(), -scale * clip.fade_out().get() as f32),
    ] {
        for i in 0..=16 {
            let t = if width.is_sign_negative() { 16 - i } else { i } as f32 / 16.;
            let y = if width == 0. {
                1.
            } else if clip.fade_shape() == FadeShape::Linear {
                t
            } else {
                (t * std::f32::consts::FRAC_PI_2).sin()
            };
            points.push(egui::pos2(x + width * t, r.bottom() - y * r.height()));
        }
    }
    p.line(
        points,
        egui::Stroke::new(2., theme::lerp_color(color, theme::TEXT, 0.35)),
    );
}
