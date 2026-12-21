use super::{
    Studio,
    edit::ctxmenu,
    score::{BAR, Score},
};
use rizz_core::{Clip, Track, TrackId};
use rune::{Anim, Color, Curve, Easing, El, Shape, TextStyle, canvas, el, text};

/// Quick ease-out hovers: fast enough to feel immediate, smooth enough that
/// the interface reads as alive rather than binary. Enter is snappier than exit.
pub(super) fn hover_enter() -> Anim {
    Curve::tween(0.08, Easing::EASE_OUT).into()
}
pub(super) fn hover_exit() -> Anim {
    Curve::tween(0.18, Easing::EASE_OUT).into()
}

/// A clip length's exact span in source frames at the media's native rate.
/// The conversion is rounded once over the whole length — never accumulated
/// per tick — so bar-aligned lengths stay exact at every sample rate.
fn length_frames(ticks: i64, bpm: f64, rate: u32) -> u64 {
    (ticks as f64 * rizzdaw_rune::timeline::frames_per_tick(bpm, rate)).round() as u64
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Precision,
    Instrument,
    Minimal,
}

pub struct Palette {
    pub bg: Color,
    pub panel: Color,
    pub accent: Color,
    pub dim: Color,
    pub scale: f32,
    device_scale: f32,
    pub ink: Color,
    pub grid: Color,
    style: Style,
}

fn tint(track: &Track) -> Color {
    let rgb = track.color();
    Color::srgb_u8(rgb.r, rgb.g, rgb.b)
}

/// Commit the inspector's clip-name entry: the exact typed text validated
/// by the controller - a single non-empty line - as one undo entry. A
/// rejected draft stays open with error styling; a committed or canceled
/// draft closes with nothing partial ever written.
fn submit_clip_name(s: &mut Studio) {
    let Some(entry) = s.edit.rename_entry.take() else {
        return;
    };
    let name = entry.edit.text.clone();
    if name.trim().is_empty() || name.contains(char::is_control) {
        s.notice = "Enter a single-line clip name · nothing was written".to_owned();
        s.edit.rename_entry = Some(super::edit::RenameEntry {
            clip: entry.clip,
            edit: entry.edit,
            error: true,
        });
        return;
    }
    s.run(|c| c.rename_clip(entry.clip, &name));
    if !s.notice.is_empty() {
        s.edit.rename_entry = Some(super::edit::RenameEntry {
            clip: entry.clip,
            edit: entry.edit,
            error: true,
        });
    }
}

fn short(name: &str, max: usize) -> String {
    if name.chars().count() <= max {
        return name.to_owned();
    }
    format!(
        "{}…",
        name.chars().take(max.saturating_sub(1)).collect::<String>()
    )
}

fn arrangement_entries(s: &Studio) -> Vec<ctxmenu::Entry> {
    use ctxmenu::Entry as Menu;
    match s.edit.context.open_target() {
        Some(ctxmenu::Target::Clip) => {
            let Some(clip) = s.selected() else {
                return Vec::new();
            };
            let Some(track) = s.song.doc().tracks().get(s.track) else {
                return Vec::new();
            };
            let locked = s.song.ctl.track_locked(track.id()).unwrap_or(true);
            let editable = !locked && !rizz_engine::freeze::is_frozen(track);
            let multi = s.edit.group.len() > 1 && s.edit.group.contains(&clip.id());
            let position = s.position;
            let can_split =
                editable && !multi && clip.start().get() < position && position < clip.end().get();
            // WI-SPLITFADE-92: the split item tells the truth before the
            // cut commits. Inside the clip, both resulting automatic fades
            // display exactly - the document contract clamps each end to
            // its own part, so a cut inside a fade truncates it - while a
            // playhead outside the clip is a blocked cut that says so
            // instead of just greying out.
            let split_label = if clip.start().get() < position && position < clip.end().get() {
                let fade_in = clip.fade_in().get();
                let fade_out = clip.fade_out().get();
                if fade_in > 0 || fade_out > 0 {
                    let cut = position - clip.start().get();
                    let (left_in, right_out) =
                        super::edit::split_fades(fade_in, fade_out, clip.length().get(), cut);
                    format!(
                        "Split at playhead  ·  left fades in {left_in}t  ·  right fades out {right_out}t"
                    )
                } else {
                    "Split at playhead".to_owned()
                }
            } else {
                "Split at playhead  ·  playhead outside the clip".to_owned()
            };
            let step = s.drag_step_name();
            // The overlap the clip participates in, as either member. Its
            // length is derived geometry — the only length a crossfade can
            // ever have — and the pair state reads off the incoming clip.
            let overlap = rizzdaw_rune::controller::overlaps(track.clips())
                .into_iter()
                .find(|ov| {
                    let clips = track.clips();
                    clips[ov.left].id() == clip.id() || clips[ov.left + 1].id() == clip.id()
                });
            let mut entries = vec![
                Menu::item("ctx-clip-cut", "Cut", "Ctrl+X", editable),
                Menu::item("ctx-clip-copy", "Copy", "Ctrl+C", editable),
                Menu::item("ctx-clip-duplicate", "Duplicate", "Ctrl+D", editable),
                Menu::item("ctx-clip-delete", "Delete", "Delete", editable),
                Menu::separator(),
                Menu::item("ctx-clip-split", split_label, "S", can_split),
                Menu::item(
                    "ctx-clip-consolidate",
                    "Consolidate clips",
                    "Ctrl+J",
                    editable && multi,
                ),
                Menu::item("ctx-clip-loop", "Loop clip", "", editable),
            ];
            if let Some(ov) = overlap {
                let length = ov.end - ov.start;
                entries.push(Menu::item(
                    "ctx-clip-crossfade",
                    format!(
                        "{}  ·  {length} ticks",
                        if ov.paired {
                            "Remove crossfade"
                        } else {
                            "Crossfade overlap"
                        }
                    ),
                    "",
                    editable,
                ));
            }
            entries.extend([
                Menu::separator(),
                Menu::item(
                    "ctx-clip-start-earlier",
                    format!("Trim start earlier  ·  {step}"),
                    "",
                    editable,
                ),
                Menu::item(
                    "ctx-clip-start-later",
                    format!("Trim start later  ·  {step}"),
                    "",
                    editable,
                ),
                Menu::item(
                    "ctx-clip-end-earlier",
                    format!("Trim end earlier  ·  {step}"),
                    "",
                    editable,
                ),
                Menu::item(
                    "ctx-clip-end-later",
                    format!("Trim end later  ·  {step}"),
                    "",
                    editable,
                ),
            ]);
            entries
        }
        Some(ctxmenu::Target::Track) => {
            let Some(track) = s.song.doc().tracks().get(s.track) else {
                return Vec::new();
            };
            let locked = s.song.ctl.track_locked(track.id()).unwrap_or(false);
            let frozen = rizz_engine::freeze::is_frozen(track);
            let freezable = frozen
                || track
                    .clips()
                    .iter()
                    .any(|clip| rizz_engine::freeze::has_pattern(clip));
            let printable = !locked && !frozen && !track.clips().is_empty();
            vec![
                Menu::check("ctx-track-mute", "Mute", "", track.mute()),
                Menu::check("ctx-track-solo", "Solo", "", track.solo()),
                Menu::separator(),
                Menu::item(
                    "ctx-track-freeze",
                    if frozen { "Thaw track" } else { "Freeze track" },
                    "",
                    !locked && freezable,
                ),
                Menu::item("ctx-track-bounce", "Bounce track in place", "", printable),
                Menu::item("ctx-track-print", "Print track to new lane", "", printable),
                Menu::separator(),
                Menu::check("ctx-track-lock", "Lock track", "", locked),
                Menu::item(
                    "ctx-track-properties",
                    "Rename / track properties…",
                    "",
                    true,
                ),
            ]
        }
        Some(ctxmenu::Target::Empty { lane, .. }) => {
            let lane_valid = lane.is_some_and(|lane| lane < s.song.doc().tracks().len());
            vec![
                Menu::item(
                    "ctx-empty-paste",
                    "Paste at clicked position",
                    "",
                    lane_valid && !s.clipboard_is_empty(),
                ),
                Menu::separator(),
                Menu::item("ctx-empty-insert-track", "Insert track", "", true),
            ]
        }
        _ => Vec::new(),
    }
}

/// Run the existing whole-track print/replace render operations with the same
/// post-render selection and feedback the Bounce page applies.
fn print_or_bounce_track(s: &mut Studio, track: TrackId, print: bool) {
    let mut result = None;
    s.run(|ctl| {
        result = Some(if print {
            ctl.print_track(track)?
        } else {
            ctl.bounce_in_place(track)?
        });
        Ok(())
    });
    if let Some(id) = result
        && let Some((lane, index)) =
            s.song
                .doc()
                .tracks()
                .iter()
                .enumerate()
                .find_map(|(lane, track)| {
                    track
                        .clips()
                        .iter()
                        .position(|clip| clip.id() == id)
                        .map(|index| (lane, index))
                })
    {
        s.select_clip(lane, index);
        s.first = s
            .first
            .min(lane)
            .max((lane + 1).saturating_sub(s.visible_rows.get()));
        s.notice = if print {
            "Print created · unmute the new lane to audition it"
        } else {
            "Bounced in place · Undo restores the source"
        }
        .into();
    }
}

fn arrangement_execute(s: &mut Studio, _tx: &mut rune::Tx, key: &str, target: &ctxmenu::Target) {
    match key {
        "ctx-clip-cut" => s.apply_action("cut"),
        "ctx-clip-copy" => s.apply_action("copy"),
        "ctx-clip-duplicate" => s.apply_action("duplicate"),
        "ctx-clip-delete" => s.apply_action("delete"),
        "ctx-clip-split" => s.apply_action("split"),
        "ctx-clip-consolidate" => super::bounce::consolidate(s),
        "ctx-clip-loop" => s.apply_action("loop-clip"),
        "ctx-clip-crossfade" => super::comp::crossfade(s),
        "ctx-clip-start-earlier" => s.apply_action("start-earlier"),
        "ctx-clip-start-later" => s.apply_action("start-later"),
        "ctx-clip-end-earlier" => s.apply_action("end-earlier"),
        "ctx-clip-end-later" => s.apply_action("end-later"),
        "ctx-track-mute" | "ctx-track-solo" | "ctx-track-freeze" | "ctx-track-bounce"
        | "ctx-track-print" | "ctx-track-lock" => {
            let Some(track) = s.song.doc().tracks().get(s.track) else {
                return;
            };
            let id = track.id();
            let (mute, solo) = (track.mute(), track.solo());
            let frozen = rizz_engine::freeze::is_frozen(track);
            let locked = s.song.ctl.track_locked(id).unwrap_or(false);
            match key {
                "ctx-track-mute" => s.run(|ctl| ctl.set_mute(id, !mute)),
                "ctx-track-solo" => s.run(|ctl| ctl.set_solo(id, !solo)),
                "ctx-track-freeze" if frozen => s.run(|ctl| ctl.thaw_track(id)),
                "ctx-track-freeze" => s.run(|ctl| ctl.freeze_track(id)),
                "ctx-track-bounce" => print_or_bounce_track(s, id, false),
                "ctx-track-print" => print_or_bounce_track(s, id, true),
                "ctx-track-lock" => s.run(|ctl| ctl.set_track_locked(id, !locked)),
                _ => {}
            }
        }
        "ctx-track-properties" => s.switch(super::Page::Tracks),
        "ctx-empty-paste" => {
            if let ctxmenu::Target::Empty {
                lane: Some(lane),
                tick,
            } = target
            {
                s.paste_clip_at(*lane, *tick);
            }
        }
        "ctx-empty-insert-track" => s.apply_action("track-add"),
        _ => {}
    }
}

/// Open the clip menu while preserving an existing multi-selection when the
/// pressed clip belongs to it, as desktop arrange pages do.
fn open_clip_menu(
    s: &mut Studio,
    tx: &mut rune::Tx,
    row: usize,
    index: usize,
    clip: rizz_core::ClipId,
    anchor: [f32; 2],
) {
    if s.edit.group.len() > 1 && s.edit.group.contains(&clip) {
        s.track = row;
        s.clip = index;
    } else {
        s.select_clip(row, index);
    }
    ctxmenu::open(
        s,
        ctxmenu::Surface::Arrange,
        ctxmenu::Target::Clip,
        anchor,
        "arrangement",
        tx,
    );
}

impl Palette {
    pub fn new(style: Style, w: f32, h: f32, device_scale: f32) -> Self {
        use rizzdaw_rune::design::Direction;
        let t = match style {
            Style::Precision => Direction::Precision,
            Style::Instrument => Direction::Instrument,
            Style::Minimal => Direction::Technical,
        }
        .tokens();
        Self {
            bg: t.background,
            panel: t.panel,
            ink: t.text,
            accent: t.accent,
            grid: t.stroke,
            dim: t.secondary,
            scale: (w / 1440.).min(h / 860.).clamp(1., 1.55),
            style,
            device_scale,
        }
    }

    pub fn label(&self, msg: impl AsRef<str>, size: f32, weight: f32, c: Color) -> El {
        text(msg.as_ref().to_owned())
            .font(TextStyle::new(size * self.scale, weight))
            .color(c)
    }

    pub(super) fn control(
        &self,
        key: &str,
        name: &str,
        width: f32,
        active: bool,
        action: impl Fn(&mut Studio) + 'static,
    ) -> El {
        self.control_tx(key, name, width, active, move |s, _| action(s))
    }

    pub(super) fn control_tx(
        &self,
        key: &str,
        name: &str,
        width: f32,
        active: bool,
        action: impl Fn(&mut Studio, &mut rune::Tx) + 'static,
    ) -> El {
        let u = self.scale;
        el().key(key.to_owned())
            .size(width * u, 28. * u)
            .center()
            .radius(if self.style == Style::Minimal {
                0.
            } else {
                4. * u
            })
            .role("button")
            .label(name.to_owned())
            .focusable(true)
            .focus_ring(2., 1., self.accent)
            .fill(if active { self.accent } else { self.grid })
            .hover_motion(hover_enter(), hover_exit())
            .hover_fill(if active {
                self.ink
            } else {
                self.grid.mix(self.ink, 0.1)
            })
            .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                let before = (s.first, s.zoom, s.left);
                action(s, tx);
                if before != (s.first, s.zoom, s.left) {
                    tx.instant();
                }
            })
            .child(self.label(name, 12., 650., if active { self.bg } else { self.ink }))
    }

    pub fn header(&self, s: &Studio, w: f32) -> El {
        let u = self.scale;
        let mut logo = Shape::new();
        for (i, height) in [10., 19., 28., 13., 23., 7.].into_iter().enumerate() {
            logo = logo.rounded_rect(
                [i as f32 * 5., (28. - height) / 2., 3., height],
                1.5,
                self.accent,
            );
        }
        // Three rows in the same 124-point budget the chrome always had:
        // the menu bar, the transport/identity header, and the contextual
        // strip. File, edit and workspace actions live in the menus now.
        let mut head = el()
            .size(w, 124. * u)
            .fill(self.bg)
            .child(super::menus::bar(s, self, w).absolute(0., 0.))
            .child(
                canvas(logo.view_box(30., 28.))
                    .size(30. * u, 28. * u)
                    .absolute(16. * u, 44. * u),
            );
        // Compact tier: below 1000xscale the fixed transport cluster
        // collides with the edit transport anchored at w-158 (at the 640
        // floor the stop button and position readout overflow the panel).
        // Identity text and the BPM readout hide, and the cluster slides
        // left into the freed space, ending ahead of w-158 at the floor.
        let narrow = w < 1000. * u;
        if !narrow {
            head = head
                .child(
                    self.label("RizzDAW", 20., 780., self.ink)
                        .absolute(55. * u, 45. * u),
                )
                .child(
                    self.label(short(&s.song.doc().meta().title, 21), 16., 600., self.ink)
                        .absolute(180. * u, 48. * u),
                )
                .child(
                    self.label(
                        format!("{:.1} BPM    /    4/4", s.song.doc().tempo().get()),
                        13.,
                        650.,
                        self.accent,
                    )
                    .absolute(390. * u, 50. * u),
                );
        }
        let (play_x, stop_x, pos_x) = if narrow {
            (180., 251., 321.)
        } else {
            (530., 601., 671.)
        };
        head = head
            .child(
                self.control(
                    "play",
                    if s.playing { "Pause" } else { "Play" },
                    66.,
                    s.playing,
                    Studio::toggle,
                )
                .absolute(play_x * u, 44. * u),
            )
            .child(
                self.control("stop", "Stop", 58., false, |s| {
                    s.run(|c| {
                        c.stop()?;
                        c.seek(0)
                    })
                })
                .absolute(stop_x * u, 44. * u),
            );
        if !narrow || w >= 620. * u {
            head = head.child(
                self.label("001.1    /    – dB", 12., 650., self.accent)
                    .key("transport-position")
                    .size(125. * u, 20. * u)
                    .live_text(&s.readout)
                    .absolute(pos_x * u, 50. * u),
            );
        }
        let meter_width = (w - 980. * u).clamp(0., 230. * u);
        s.meter_width.set(meter_width);
        if meter_width > 60. * u {
            for (side, level) in s.master.iter().enumerate() {
                let y = (50. + 9. * side as f32) * u;
                let mut meter = el()
                    .size(meter_width, 5. * u)
                    .absolute(800. * u, y)
                    .fill(self.grid)
                    .clip_soft(1.);
                if s.playing {
                    meter = meter.child(
                        el().size(meter_width, 5. * u)
                            .absolute(0., 0.)
                            .fill(self.accent)
                            .live_offset(level),
                    );
                }
                head = head.child(meter);
                for db in [12., 6., 3.] {
                    head = head.child(
                        el().size(1., 5. * u)
                            .absolute(800. * u + meter_width * (1. - db / 60.), y)
                            .fill(self.bg),
                    );
                }
            }
        }
        head = head.child(super::edit::transport(s, self).absolute(w - 158. * u, 44. * u));
        let mut strip = el()
            .size(w, 36. * u)
            .absolute(0., 88. * u)
            .fill(self.panel)
            .child(
                self.label(super::menus::page_name(s.page), 13., 700., self.accent)
                    .key("view-title")
                    .absolute(16. * u, 10. * u),
            );
        let timeline = matches!(s.page, super::Page::Arrange | super::Page::Edit);
        if timeline {
            strip = strip
                .child(
                    self.control("tracks-up", "Up", 46., false, |s| s.scroll(-1))
                        .absolute(116. * u, 4. * u),
                )
                .child(
                    self.control("tracks-down", "Down", 56., false, |s| s.scroll(1))
                        .absolute(168. * u, 4. * u),
                )
                .child(
                    self.label(
                        format!("{} bars   /   {}x", (s.song.end / BAR) as u32, s.zoom),
                        12.,
                        550.,
                        self.dim,
                    )
                    .absolute(252. * u, 10. * u),
                )
                .child(
                    self.control("zoom-out", "Zoom out", 87., false, |s| {
                        s.zoom_at(false, None)
                    })
                    .absolute(w - 320. * u, 4. * u),
                )
                .child(
                    self.control("zoom-in", "Zoom in", 80., false, |s| s.zoom_at(true, None))
                        .absolute(w - 228. * u, 4. * u),
                )
                .child(
                    self.control(
                        "detail",
                        "Clip inspector",
                        125.,
                        s.layout.bottom_open
                            && s.layout.bottom_tab == super::layout::BottomTab::Editor
                            && s.page == super::Page::Arrange,
                        |s| {
                            super::bottom::select_keep_editor(s);
                        },
                    )
                    .absolute(w - 143. * u, 4. * u),
                );
        } else {
            if let Some(track) = s.song.doc().tracks().get(s.track) {
                let frozen = rizz_engine::freeze::is_frozen(track);
                strip = strip
                    .child(
                        self.label(
                            format!("{:02}    {}", s.track + 1, short(track.name(), 22)),
                            13.,
                            600.,
                            self.ink,
                        )
                        .absolute(116. * u, 10. * u),
                    )
                    .child(
                        self.control(
                            "freeze-toggle",
                            if frozen { "Thaw" } else { "Freeze" },
                            81.,
                            frozen,
                            move |s| {
                                if frozen {
                                    s.thaw_track()
                                } else {
                                    s.freeze_track()
                                }
                            },
                        )
                        .absolute(w - 230. * u, 4. * u),
                    );
            }
            strip = strip.child(
                self.control("back-arrange", "Arrange   Esc", 125., false, |s| {
                    s.switch(super::Page::Arrange)
                })
                .accepts_payload(|_: &Studio, payload| {
                    payload.is::<super::browser::BrowserFileDrag>()
                })
                .on_payload_hover(|s: &mut Studio, hover, tx: &mut rune::Tx| {
                    if hover.over() && s.page == super::Page::Browser {
                        s.switch(super::Page::Arrange);
                        tx.instant();
                    }
                })
                .label("Return to arrangement; while dragging a browser file, hover here then drop on a track")
                .absolute(w - 143. * u, 4. * u),
            );
        }
        if timeline && s.zoom > 1 && !s.settings.hide_overview {
            let width = w - 748. * u;
            if width >= 72. * u {
                strip = strip.child(self.navigator(s, width).absolute(420. * u, 4. * u));
            }
        }
        head.child(strip)
    }

    fn navigator(&self, s: &Studio, width: f32) -> El {
        let u = self.scale;
        let span = s.song.end / s.zoom as f32;
        let max = s.song.end - span;
        let step = BAR.min(span / 4.);
        let height = 28. * u;
        let thumb = (width / s.zoom as f32).max(6. * u);
        let travel = width - thumb;
        let start = travel * s.left / max;
        let mut overview = Shape::new();
        let bin = width / s.song.activity.len() as f32;
        for (i, &v) in s.song.activity.iter().enumerate() {
            if v > 0. {
                let x = i as f32 * bin;
                let h = (3. + v * 15.) * u;
                let color = if x + bin > start && x < start + thumb {
                    self.accent
                } else {
                    self.dim.alpha(0.4)
                };
                overview = overview.rect([x, (height - h) / 2., bin * 0.76, h], color);
            }
        }
        el().key("song-overview")
            .role("slider")
            .focusable(true)
            .label("Visible timeline start, in bars")
            .a11y_value(format!(
                "Bar {:.2} of {}",
                1. + s.left / BAR,
                (s.song.end / BAR) as u32
            ))
            .range_value((1. + s.left / BAR) as f64, 1., (1. + max / BAR) as f64)
            .range_step((step / BAR) as f64)
            .focus_ring(2., 1., self.accent)
            .size(width, height)
            .radius(4. * u)
            .fill(self.bg)
            .child(
                canvas(overview.view_box(width, height))
                    .size(width, height)
                    .absolute(0., 0.),
            )
            .child(
                el().size(thumb, height)
                    .absolute(start, 0.)
                    .border(1.5, self.accent)
                    .radius(3. * u)
                    .fill(self.accent.alpha(0.09)),
            )
            .on_step(move |s: &mut Studio, d, tx| {
                s.left = (s.left + d as f32 * step).clamp(0., max);
                tx.instant();
            })
            .on_step_limit(move |s: &mut Studio, end, tx| {
                s.left = if end { max } else { 0. };
                tx.instant();
            })
            .on_set_value(move |s: &mut Studio, bar, tx| {
                s.left = ((bar as f32 - 1.) * BAR).clamp(0., max);
                tx.instant();
            })
            .on_drag(move |s: &mut Studio, d, tx| {
                if d.phase == rune::Phase::Down {
                    let grab = if (start..=start + thumb).contains(&d.x) {
                        d.x - start
                    } else {
                        thumb / 2.
                    };
                    d.set_data_xy([s.left, grab]);
                }
                let [original, grab] = d.data_xy();
                s.left = if d.cancelled() {
                    original
                } else {
                    ((d.x - grab) / travel).clamp(0., 1.) * max
                };
                tx.instant();
            })
    }

    fn sidebar(&self) -> f32 {
        self.scale
            * match self.style {
                Style::Precision => 192.,
                Style::Instrument => 212.,
                Style::Minimal => 145.,
            }
    }

    // WI-EDGEGUARD-100 / WI-CURSOR-67: the Ctrl+arrow edge walk, extracted so
    // the interception guard stays a pure routing decision. The playhead seeks
    // to the strictly previous or next edge, positions shared by several clips
    // collapsing to one stop, never moving a clip. A blocked seek - no edge in
    // that direction - is a consumed no-op: nothing moves, nothing writes.
    fn seek_edge(s: &mut Studio, forward: bool, tx: &mut rune::Tx) {
        let from = s.position;
        let mut best: Option<i64> = None;
        for track in s.song.doc().tracks() {
            for clip in track.clips() {
                for edge in [clip.start().get(), clip.end().get()] {
                    let better = if forward {
                        edge > from && best.is_none_or(|b| edge < b)
                    } else {
                        edge < from && best.is_none_or(|b| edge > b)
                    };
                    if better {
                        best = Some(edge);
                    }
                }
            }
        }
        if let Some(edge) = best {
            s.seek(edge);
            // The seek target is exact and the engine confirms it through
            // telemetry within a frame: the cursor and the reveal move with
            // the keypress, not a round-trip later.
            s.position = edge;
            s.follow_tick(tx);
        }
        tx.instant();
    }

    pub fn arrangement(&self, s: &Studio, w: f32, h: f32) -> El {
        let u = self.scale;
        let x = self.sidebar();
        let width = (w - x - 12. * u).max(1.);
        let song = &s.song;
        let tracks = song.doc().tracks();
        let len = song.end / s.zoom as f32;
        let left = s.left;
        let ppt = width / len;
        let ruler = 30. * u;
        let rh = ((h - ruler) / tracks.len().max(1) as f32).clamp(38. * u, 100. * u);
        let count = ((h - ruler) / rh + 0.001).floor().max(1.) as usize;
        let first = s.first.min(tracks.len().saturating_sub(count));
        s.visible_rows.set(count);
        let drop_metrics = ArrangementDropMetrics {
            sidebar: x,
            width,
            ruler,
            row_height: rh,
            first,
            count,
            left,
            ppt,
        };
        let mut body = el()
            .key("arrangement")
            .hit()
            .role("listbox")
            .label("Arrangement: arrows select clips and tracks; Enter seeks to selection; Ctrl+Left and Ctrl+Right walk clip edges")
            .focusable(true)
            .on_mount(|_: &mut Studio, tx| tx.focus("arrangement", false))
            .focus_ring(2., -2., self.accent)
            .pointer_buttons([rune::PointerButton::Secondary])
            .on_drag(|_: &mut Studio, _: &mut rune::Drag, _: &mut rune::Tx| {
                // Declaring the secondary button lets Rune distinguish a
                // right-click from a right-drag; arrangement panning/marquee
                // gestures remain free to use the primary button.
            })
            .on_secondary_press_local(move |s: &mut Studio, point, tx| {
                if point.x < x || point.x >= x + width || point.y < ruler {
                    return;
                }
                let row = first + ((point.y - ruler).max(0.) / rh).floor() as usize;
                let lane = (row < s.song.doc().tracks().len()).then_some(row);
                let tick = (left + (point.x - x).clamp(0., width) / ppt)
                    .round()
                    .max(0.) as i64;
                ctxmenu::open(
                    s,
                    ctxmenu::Surface::Arrange,
                    ctxmenu::Target::Empty { lane, tick },
                    [point.x, point.y],
                    "arrangement",
                    tx,
                );
            })
            .on_wheel(move |s: &mut Studio, ev, tx| {
                if ev.cancelled {
                    return false;
                }
                // Moving hundreds of clips independently on springs leaves the
                // painted notes behind their ruler. Commit this viewport as a unit.
                tx.instant();
                let before = (s.first, s.zoom, s.left);
                if (ev.mods.ctrl || ev.mods.cmd) && ev.dy != 0. {
                    s.zoom_at(ev.dy > 0., Some(((ev.x - x) / width).clamp(0., 1.)));
                } else if ev.mods.shift || ev.dx.abs() > ev.dy.abs() {
                    let dx = if ev.dx != 0. { ev.dx } else { ev.dy };
                    let span = s.song.end / s.zoom as f32;
                    s.left = (s.left - dx * span / width).clamp(0., s.song.end - span);
                } else {
                    s.scroll_remainder -= ev.ticks.unwrap_or(ev.dy / rh);
                    let rows = s.scroll_remainder.trunc() as isize;
                    s.scroll_remainder -= rows as f32;
                    s.scroll(rows);
                }
                if before == (s.first, s.zoom, s.left) {
                    // Sub-row wheel deltas only update the accumulator.
                    tx.live_only();
                }
                true
            })
            .on_key(move |s: &mut Studio, ev, tx| {
                if ev.key == rune::Key::Tab
                    && !ev.mods.shift
                    && !ev.mods.cmd
                    && !ev.mods.alt
                    && s.page == super::Page::Arrange
                {
                    super::bottom::toggle(s);
                    tx.instant();
                    return true;
                }
                // WI-EDGEGUARD-100: Rune can report cmd together with
                // physical Ctrl on Windows - both mappings are the edge
                // walk, and neither may ever fall through to Arrange
                // selection or Edit movement. Intercept every
                // Ctrl/Cmd/logo horizontal arrow before anything else:
                // the seek fires only for physical Ctrl without
                // alt/shift/logo, tolerating cmd either way; any impurer
                // chord keeps propagating untouched.
                if matches!(ev.key, rune::Key::Left | rune::Key::Right)
                    && (ev.mods.ctrl || ev.mods.cmd || ev.mods.logo)
                {
                    if ev.mods.ctrl && !ev.mods.alt && !ev.mods.shift && !ev.mods.logo {
                        Self::seek_edge(s, ev.key == rune::Key::Right, tx);
                        return true;
                    }
                    return false;
                }
                let tracks = s.song.doc().tracks();
                if tracks.is_empty() {
                    return false;
                }
                let last = tracks[s.track].clips().len().saturating_sub(1);
                match ev.key {
                    rune::Key::Up | rune::Key::Down | rune::Key::Left | rune::Key::Right
                        if s.page == super::Page::Edit && !ev.mods.alt =>
                    {
                        let Some(id) = s.selected().map(|c| c.id()) else {
                            return false;
                        };
                        let (row, dx) = match ev.key {
                            rune::Key::Up => (s.track.saturating_sub(1), 0),
                            rune::Key::Down => ((s.track + 1).min(tracks.len() - 1), 0),
                            rune::Key::Left => (s.track, -s.drag_step()),
                            _ => (s.track, s.drag_step()),
                        };
                        s.move_to(id, s.track, row, dx);
                    }
                    rune::Key::PageUp if ev.mods.alt => s.select_track(0),
                    rune::Key::PageDown if ev.mods.alt => s.select_track(tracks.len() - 1),
                    rune::Key::Home if ev.mods.alt => s.select_clip(s.track, 0),
                    rune::Key::End if ev.mods.alt => s.select_clip(s.track, last),
                    rune::Key::Home => {
                        s.seek(0);
                        s.left = 0.;
                    }
                    rune::Key::End => {
                        let end = tracks
                            .iter()
                            .flat_map(|t| t.clips())
                            .map(|c| c.end().get())
                            .max()
                            .unwrap_or(0);
                        s.seek(end);
                        s.left = s.song.end - len;
                    }
                    rune::Key::Left => s.select_clip(s.track, s.clip.saturating_sub(1)),
                    rune::Key::Right => s.select_clip(s.track, (s.clip + 1).min(last)),
                    rune::Key::Up => s.select_track(s.track.saturating_sub(1)),
                    rune::Key::Down => s.select_track((s.track + 1).min(tracks.len() - 1)),
                    rune::Key::Enter => {
                        if let Some(c) = tracks[s.track].clips().get(s.clip) {
                            s.seek(c.start().get());
                        }
                        return true;
                    }
                    _ => return false,
                }
                s.first = first.min(s.track).max((s.track + 1).saturating_sub(count));
                tx.instant();
                true
            })
            .size(w, h)
            .clip_soft(0.)
            .fill(self.bg)
            .accepts_payload(|s: &Studio, payload| {
                matches!(s.page, super::Page::Arrange | super::Page::Edit)
                    && (payload.is::<super::browser::BrowserFileDrag>()
                        || payload.is::<super::browser::BrowserForgeDrag>())
            })
            .on_payload_hover(move |s: &mut Studio, hover, _tx: &mut rune::Tx| {
                if hover.left() {
                    s.edit.file_drop = None;
                    return;
                }
                let Some(point) = hover.point() else {
                    return;
                };
                let mut target = browser_file_drop_target(
                    s.song.doc().tracks().len(),
                    s.track,
                    point.x,
                    point.y,
                    drop_metrics,
                );
                if hover.payload().is::<super::browser::BrowserForgeDrag>() {
                    target.kind = super::edit::FileDropKind::ForgePreset;
                    if target.lane.is_none() {
                        s.edit.file_drop = None;
                        return;
                    }
                }
                if s.edit.file_drop != Some(target) {
                    s.edit.file_drop = Some(target);
                }
            })
            .on_payload_drop_as(
                move |s: &mut Studio,
                      drag: &super::browser::BrowserFileDrag,
                      point: rune::PointerEvent,
                      tx: &mut rune::Tx| {
                    let target = browser_file_drop_target(
                        s.song.doc().tracks().len(),
                        s.track,
                        point.x,
                        point.y,
                        drop_metrics,
                    );
                    s.edit.file_drop = None;
                    super::browser::start_file_import(
                        s,
                        &drag.path,
                        target.lane,
                        target.tick,
                        super::browser::ImportDestination::Arrange,
                    );
                    tx.instant();
                },
            )
            .on_payload_drop_as(
                move |s: &mut Studio,
                      drag: &super::browser::BrowserForgeDrag,
                      point: rune::PointerEvent,
                      tx: &mut rune::Tx| {
                    let target = browser_file_drop_target(
                        s.song.doc().tracks().len(),
                        s.track,
                        point.x,
                        point.y,
                        drop_metrics,
                    );
                    s.edit.file_drop = None;
                    super::browser_forge::apply_drop(s, drag.preset, target.lane);
                    tx.instant();
                },
            )
            .child(
                self.label(
                    format!(
                        "TRACKS   {:02}–{:02} / {:02}",
                        first + usize::from(!tracks.is_empty()),
                        (first + count).min(tracks.len()),
                        tracks.len()
                    ),
                    10.,
                    700.,
                    self.dim,
                )
                .absolute(16. * u, 9. * u),
            );
        body = body.child(
            el().key("ruler")
                .size(width, ruler)
                .absolute(x, 0.)
                .on_drag(move |s: &mut Studio, d, tx| {
                    if d.phase == rune::Phase::Up && !d.cancelled() {
                        s.seek((left + d.x.clamp(0., width) / ppt).round() as i64);
                        tx.instant();
                    }
                }),
        );
        let mut lines = Shape::new();
        let step = ((30. * u / (BAR * ppt)).ceil() as usize)
            .max(1)
            .next_power_of_two();
        for bar in (((left / BAR).ceil() as usize).next_multiple_of(step)
            ..((left + len) / BAR).ceil() as usize)
            .step_by(step)
        {
            let bx = (bar as f32 * BAR - left) * ppt;
            if bx < 0. || bx >= width {
                continue;
            }
            let strong = bar % 4 == 0;
            if strong {
                lines = lines.rect(
                    [bx, 0., (4. * BAR * ppt).min(width - bx), 2. * u],
                    self.accent.alpha(0.54),
                );
            }
            if strong {
                lines = lines.rect(
                    [bx, ruler, (BAR * ppt * 4.).min(width - bx), h - ruler],
                    self.panel.alpha(if bar % 8 == 0 { 0.42 } else { 0.1 }),
                );
            }
            lines = lines.rect(
                [bx, 0., if strong { 1.5 } else { 1. }, h],
                if strong {
                    self.dim.alpha(0.34)
                } else {
                    self.grid.alpha(0.65)
                },
            );
            if bx + 21. * u < width {
                body = body.child(
                    self.label(
                        (bar + 1).to_string(),
                        if strong { 13. } else { 11. },
                        if strong { 750. } else { 550. },
                        if strong { self.accent } else { self.dim },
                    )
                    .key(format!("bar-{bar}"))
                    .role("button")
                    .label(format!("Seek to bar {}", bar + 1))
                    .focusable(false)
                    .focus_ring(2., 0., self.accent)
                    .on_press(move |s: &mut Studio| s.seek((bar as f32 * BAR) as i64))
                    .size(24. * u, 24. * u)
                    .absolute(x + bx + 4. * u, 6. * u),
                );
            }
        }
        if let Some((a, b)) = song.doc().loop_range() {
            let from = ((a.get() as f32 - left) * ppt).clamp(0., width);
            let to = ((b.get() as f32 - left) * ppt).clamp(0., width);
            if to > from {
                lines = lines.rect(
                    [from, ruler - 3. * u, to - from, 2. * u],
                    self.accent
                        .alpha(if song.doc().loop_enabled() { 1. } else { 0.35 }),
                );
            }
        }
        body = body.child(
            canvas(lines.view_box(width, h))
                .size(width, h)
                .absolute(x, 0.),
        );
        // Same verified media, projection and ink => identical source geometry.
        // Only share the non-interactive canvas leaf in this view build. Never
        // retain audio, a handler or a shape across changes to the document.
        let mut waveforms = std::collections::HashMap::new();
        for (row, (i, t)) in tracks
            .iter()
            .enumerate()
            .skip(first)
            .take(count)
            .enumerate()
        {
            let y = ruler + row as f32 * rh;
            let color = tint(t);
            let chosen = i == s.track;
            let mut header = el()
                .key(format!("track-{}", t.id()))
                .absolute(0., y)
                .size(x - 1., rh - 1.)
                .role("button")
                .label(t.name().to_owned())
                .focusable(false)
                .focus_selected(chosen)
                .focus_ring(2., -2., self.accent)
                .fill(if chosen {
                    self.panel.mix(color, 0.06)
                } else {
                    self.panel
                })
                .hover_fill(self.grid)
                .hover_motion(hover_enter(), hover_exit())
                .pointer_buttons([rune::PointerButton::Secondary])
                .on_drag(|_: &mut Studio, _: &mut rune::Drag, _: &mut rune::Tx| {
                    // Presence of the drag handler makes a right-drag cancel
                    // the context press at the platform-standard slop.
                })
                .on_secondary_press_local(move |s: &mut Studio, point, tx| {
                    s.select_track(i);
                    ctxmenu::open(
                        s,
                        ctxmenu::Surface::Arrange,
                        ctxmenu::Target::Track,
                        [point.x, y + point.y],
                        "arrangement",
                        tx,
                    );
                })
                .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                    s.select_track(i);
                    tx.instant();
                    tx.focus("arrangement", false);
                })
                .child(el().size(3. * u, rh - 1.).fill(color).absolute(0., 0.))
                .child(
                    self.label(format!("{:02}", i + 1), 11., 600., color)
                        .absolute(12. * u, rh * 0.5 - 7. * u),
                )
                .child(
                    self.label(
                        short(t.name(), if self.style == Style::Minimal { 12 } else { 17 }),
                        13.,
                        680.,
                        self.ink,
                    )
                    .absolute(39. * u, rh * 0.5 - 17. * u),
                );
            header = header.child(
                self.label(
                    format!("{:+.1} dB", t.volume_db().get()),
                    11.,
                    550.,
                    if chosen { self.ink } else { self.dim },
                )
                .absolute(39. * u, rh * 0.5 + 3. * u),
            );
            if self.style != Style::Minimal && !t.devices().is_empty() {
                header = header.child(
                    self.label(format!("{:02} FX", t.devices().len()), 10., 600., self.dim)
                        .absolute(x - 51. * u, rh * 0.5 + 3. * u),
                );
            }
            body = body.child(header).child(
                el().size(width, 1.)
                    .absolute(x, y + rh - 1.)
                    .fill(self.grid),
            );
            let mut visible = Vec::new();
            song.index.query(
                i..i + 1,
                left.floor() as i64..(left + len).ceil() as i64,
                |span| visible.push(span.clip),
            );
            for j in visible {
                let c = &t.clips()[j];
                let start = (c.start().get() as f32 - left) * ppt;
                let end = (c.end().get() as f32 - left) * ppt;
                if end <= 0. || start >= width {
                    continue;
                }
                let span = (end.min(width) - start.max(0.)).max(1.);
                let compact = span < 16. * u;
                let onset = span < 4. * u;
                let cw = if compact {
                    span
                } else {
                    span - (span * 0.04).min(2. * u)
                };
                let ch = rh - 6. * u;
                let selected = (chosen && j == s.clip) || s.edit.group.contains(&c.id());
                let solid = self.style == Style::Instrument;
                let radius = if compact {
                    0.
                } else {
                    (match self.style {
                        Style::Precision => 3.,
                        Style::Instrument => 6.,
                        Style::Minimal => 0.,
                    }) * u
                };
                // Resolve document colours in linear light. Leave contrast headroom
                // for 8-bit output and preserve hue even on unusual project colours.
                let tint = lift(color, 0.32);
                let base = if onset {
                    if selected { self.ink } else { tint }
                } else if solid {
                    lift(
                        self.panel.mix(color, if selected { 0.95 } else { 0.68 }),
                        0.23,
                    )
                } else if self.style == Style::Minimal {
                    self.bg
                } else {
                    self.panel.mix(
                        color,
                        if selected {
                            0.22_f32.min(0.135 / color.luminance().max(0.01))
                        } else {
                            0.07
                        },
                    )
                };
                let fg = if solid {
                    self.bg
                } else if selected {
                    self.ink
                } else {
                    lift(color.mix(self.ink, 0.22), 0.34)
                };
                let clip_id = c.id();
                let editable = !s.song.ctl.track_locked(t.id()).unwrap_or(true)
                    && !rizz_engine::freeze::is_frozen(t);
                let item_x = x + start.max(0.);
                let item_y = y + 3. * u;
                let mut item = el()
                    .key(format!("clip-{}", c.id()))
                    .size(cw, ch)
                    .absolute(item_x, item_y)
                    .radius(radius)
                    .fill(base)
                    .clip_soft(radius)
                    .role("option")
                    .label(format!(
                        "{}: {}, bar {:.2}, {:.2} bars",
                        t.name(),
                        c.name(),
                        1. + c.start().get() as f32 / BAR,
                        c.length().get() as f32 / BAR
                    ))
                    .focus_selected(selected)
                    .focusable(false)
                    .focus_ring(2., -2., self.ink)
                    .hover_motion(hover_enter(), hover_exit())
                    .hover_fill(if solid || onset {
                        base.mix(self.ink, 0.12)
                    } else {
                        base.mix(self.bg, 0.25)
                    })
                    .pointer_buttons([rune::PointerButton::Secondary])
                    .on_secondary_press_local(move |s: &mut Studio, point, tx| {
                        open_clip_menu(s, tx, i, j, clip_id, [item_x + point.x, item_y + point.y]);
                    })
                    .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                        s.select_clip(i, j);
                        tx.instant();
                        tx.focus("arrangement", false);
                    })
                    .on_press_with(
                        rune::Mods::SHIFT,
                        move |s: &mut Studio, tx: &mut rune::Tx| {
                            if let Some(id) = s.selected().map(|c| c.id()) {
                                s.edit.group.insert(id);
                                if !s.edit.group.insert(clip_id) && clip_id != id {
                                    s.edit.group.remove(&clip_id);
                                }
                                s.notice.clear();
                            } else {
                                s.select_clip(i, j);
                            }
                            tx.instant();
                            tx.focus("arrangement", false);
                        },
                    )
                    .on_drag(move |s: &mut Studio, d, tx| {
                        if tx.button() == rune::PointerButton::Secondary {
                            // The secondary button exists here only so travel
                            // past the click slop suppresses the context menu;
                            // it never starts a clip move.
                            return;
                        }
                        tx.instant();
                        s.edit.ghost = None;
                        if d.phase == rune::Phase::Down {
                            if d.press_mods().alt {
                                // Alt-drag slips the source window inside the
                                // media instead of moving the clip. Like every
                                // arrangement gesture the document is never
                                // written while the pointer travels; the
                                // waveform itself slides with the pointer.
                                s.edit.drag = None;
                                s.edit.slip_drag = super::edit::ClipSlip::begin(s, clip_id, i);
                            } else {
                                s.edit.slip_drag = None;
                                s.edit.drag = super::edit::ClipDrag::begin(s, clip_id, i);
                            }
                            return;
                        }
                        if s.edit.slip_drag.is_some() {
                            let Some(mut slip) = s.edit.slip_drag.take() else {
                                return;
                            };
                            if d.cancelled() || !slip.valid(s, clip_id) {
                                return;
                            }
                            if d.dx.abs() <= 4. {
                                if d.phase != rune::Phase::Up {
                                    s.edit.slip_drag = Some(slip);
                                }
                                return;
                            }
                            // The content follows the pointer: dragging right
                            // moves the audio later inside the fixed window,
                            // which is earlier material — a negative delta.
                            let raw = -((d.dx / ppt).round() as i64);
                            slip.slide(raw);
                            if d.phase == rune::Phase::Up {
                                slip.commit(s);
                                tx.focus("arrangement", false);
                            } else {
                                s.edit.slip_drag = Some(slip);
                            }
                            return;
                        }
                        let Some(drag) = s.edit.drag.take() else {
                            return;
                        };
                        if d.cancelled() || !drag.valid(s, clip_id) {
                            return;
                        }
                        if d.dx.abs().max(d.dy.abs()) <= 4. {
                            if d.phase != rune::Phase::Up {
                                s.edit.drag = Some(drag);
                            }
                            return;
                        }
                        let grid = if d.press_mods().shift {
                            1
                        } else {
                            s.drag_step()
                        };
                        let delta =
                            ((d.dx / ppt / grid as f32).round() as i64).saturating_mul(grid);
                        let target = i.saturating_add_signed((d.dy / rh).round() as isize).clamp(
                            first,
                            (first + count)
                                .min(s.song.doc().tracks().len())
                                .saturating_sub(1)
                                .max(first),
                        );
                        let (delta, rows) = drag.bounded(delta, target as isize - i as isize);
                        if d.phase == rune::Phase::Up {
                            drag.commit(s, delta, rows);
                            tx.focus("arrangement", false);
                        } else {
                            s.edit.ghost = Some(
                                drag.spans
                                    .iter()
                                    .filter_map(|&(lane, a, b)| {
                                        let row = lane.saturating_add_signed(rows);
                                        let lo = (((a + delta) as f32 - left) * ppt).max(0.);
                                        let hi = (((b + delta) as f32 - left) * ppt).min(width);
                                        if row < first || row >= first + count || hi <= lo {
                                            return None;
                                        }
                                        Some([
                                            x + lo,
                                            ruler + (row - first) as f32 * rh + 3. * u,
                                            (hi - lo).max(1.),
                                            ch,
                                        ])
                                    })
                                    .collect(),
                            );
                            s.edit.drag = Some(drag);
                        }
                    });
                if onset {
                    body = body.child(item);
                    continue;
                }
                if compact {
                    item = item.child(el().absolute(0., 0.).size(1., ch).fill(if solid {
                        fg
                    } else {
                        tint
                    }));
                }
                let title = if cw > 42. * u { 17. * u } else { 4. * u };
                if cw > 42. * u {
                    item = item.child(
                        self.label(
                            short(c.name(), ((cw / u - 10.) / 6.3) as usize),
                            10.5,
                            680.,
                            fg,
                        )
                        .absolute(5. * u, 3. * u),
                    );
                }
                if self.style != Style::Instrument {
                    item = item.child(el().absolute(0., 0.).size(cw, 1.6 * u).fill(color));
                }
                if selected {
                    item = item.border(1.5, self.ink);
                    item = item.child(
                        el().absolute(0., ch - 2. * u)
                            .size(cw, 2. * u)
                            .fill(self.accent),
                    );
                }
                let ch_art = (ch - title - 3. * u).max(2.);
                let plot = Plot {
                    width: cw,
                    height: ch_art,
                    ppt: ppt * cw / span,
                    offset: start.min(0.) * cw / span,
                    device_scale: self.device_scale,
                    fg,
                };
                // While a slip gesture travels, the waveform renders the
                // preview window — the content visibly slides inside the
                // fixed clip — without the document ever being written.
                let slip = s
                    .edit
                    .slip_drag
                    .as_ref()
                    .filter(|drag| drag.clip() == clip_id);
                let slipped;
                let c: &Clip = if let Some(drag) = slip {
                    slipped = (**c)
                        .clone()
                        .with_source_offset(rizz_core::Samples(drag.preview_offset()))
                        .unwrap_or_else(|_| (**c).clone());
                    &slipped
                } else {
                    c
                };
                let build = || {
                    let shape = marks(song, c, Shape::new(), plot, false);
                    canvas(shape.view_box(cw, ch_art))
                        .size(cw, ch_art)
                        .absolute(0., title)
                };
                let leaf = if compact && song.events(c).is_empty() {
                    let key = (
                        c.media(),
                        c.source_offset().get(),
                        c.length().get(),
                        [cw, ch_art, plot.ppt, plot.offset, fg.r, fg.g, fg.b, fg.a]
                            .map(f32::to_bits),
                    );
                    waveforms.entry(key).or_insert_with(build).clone()
                } else {
                    build()
                };
                item = item.child(leaf);
                if let Some(drag) = slip {
                    item = item.child(
                        self.label(
                            format!(
                                "slip {:+} · at sample {}",
                                drag.shift_samples(),
                                drag.preview_offset()
                            ),
                            10.5,
                            680.,
                            self.accent,
                        )
                        .key(format!("clip-slip-feedback-{}", c.id()))
                        .absolute(5. * u, ch - 15. * u),
                    );
                }
                let grips_exposed = cw >= 24. * u && editable;
                // Fade overlay: the committed fade regions are always drawn
                // when present, and while a fade gesture travels the same
                // drawing follows the preview lengths — what the pointer
                // shows is exactly what release commits. Corner triangles
                // mark the drag handles whenever the grips are exposed.
                let preview_fades = s
                    .edit
                    .fade_drag
                    .as_ref()
                    .filter(|drag| drag.clip() == clip_id)
                    .map(|drag| drag.lengths());
                let (fade_in_len, fade_out_len) =
                    preview_fades.unwrap_or((c.fade_in().get(), c.fade_out().get()));
                if grips_exposed || fade_in_len > 0 || fade_out_len > 0 {
                    let mut overlay = Shape::new();
                    let plot_top = title;
                    let plot_bottom = title + ch_art;
                    let active = preview_fades.is_some();
                    let zone = fg.alpha(0.16);
                    let slope = if active { self.accent } else { fg.alpha(0.85) };
                    if fade_in_len > 0 {
                        let x0 = plot.offset;
                        let x1 = fade_in_len as f32 * plot.ppt + plot.offset;
                        overlay = overlay
                            .fill([[x0, plot_top], [x1, plot_top], [x0, plot_bottom]], zone)
                            .stroke([[x0, plot_bottom], [x1, plot_top]], 1.4 * u, slope);
                    }
                    if fade_out_len > 0 {
                        let x2 = (c.length().get() - fade_out_len) as f32 * plot.ppt + plot.offset;
                        let x3 = c.length().get() as f32 * plot.ppt + plot.offset;
                        overlay = overlay
                            .fill([[x2, plot_top], [x3, plot_top], [x3, plot_bottom]], zone)
                            .stroke([[x2, plot_top], [x3, plot_bottom]], 1.4 * u, slope);
                    }
                    if grips_exposed {
                        let tri = 7. * u;
                        let hint = fg.alpha(0.55);
                        overlay = overlay
                            .fill([[0., 0.], [tri, 0.], [0., tri]], hint)
                            .fill([[cw, 0.], [cw - tri, 0.], [cw, tri]], hint);
                    }
                    item = item.child(
                        canvas(overlay.view_box(cw, ch))
                            .key(format!("clip-fades-{}", c.id()))
                            .size(cw, ch)
                            .absolute(0., 0.),
                    );
                }
                // Desktop edge trimming: the outer few points of a clip are
                // resize grips. The move gesture still owns the middle of the
                // clip; the grips preview one bounded trim and commit a single
                // undoable trim command on release.
                if grips_exposed {
                    let grip = (8. * u).min(cw * 0.25);
                    let clip_name = c.name().to_owned();
                    let clip_row = i;
                    let clip_index = j;
                    for (edge, suffix, edge_x) in [
                        (rizz_core::edit::TrimEdge::Start, "start", 0.),
                        (rizz_core::edit::TrimEdge::End, "end", cw - grip),
                    ] {
                        // Names must stay unique across clips that share a
                        // title: position text disambiguates them in the
                        // accessibility tree.
                        let grip_name = format!(
                            "Trim {} of {}: {}, bar {:.2}",
                            if suffix == "start" { "start" } else { "end" },
                            t.name(),
                            clip_name,
                            1. + c.start().get() as f32 / BAR
                        );
                        item = item.child(
                            el().key(format!("trim-clip-{}-{suffix}", c.id()))
                                .absolute(edge_x, 0.)
                                .size(grip, ch)
                                .hit()
                                .cursor(rune::Cursor::ResizeEw)
                                .role("button")
                                .label(format!(
                                    "{grip_name}. Drag horizontally to resize the clip edge."
                                ))
                                .focusable(false)
                                .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                                    s.select_clip(clip_row, clip_index);
                                    tx.instant();
                                    tx.focus("arrangement", false);
                                })
                                .pointer_buttons([rune::PointerButton::Primary])
                                .on_drag(move |s: &mut Studio, d, tx| {
                                    tx.instant();
                                    s.edit.ghost = None;
                                    if d.phase == rune::Phase::Down {
                                        s.edit.drag = None;
                                        s.edit.trim_drag = if editable {
                                            super::edit::ClipTrim::begin(s, clip_id, i, edge)
                                        } else {
                                            None
                                        };
                                        return;
                                    }
                                    let Some(trim) = s.edit.trim_drag.take() else {
                                        return;
                                    };
                                    if d.cancelled() || !trim.valid(s, clip_id) {
                                        return;
                                    }
                                    if d.dx.abs() <= 4. {
                                        if d.phase != rune::Phase::Up {
                                            s.edit.trim_drag = Some(trim);
                                        }
                                        return;
                                    }
                                    let grid = if d.press_mods().shift {
                                        1
                                    } else {
                                        s.drag_step()
                                    };
                                    let raw = ((d.dx / ppt / grid as f32).round() as i64)
                                        .saturating_mul(grid);
                                    let delta = trim.bounded(raw);
                                    if d.phase == rune::Phase::Up {
                                        trim.commit(s, delta);
                                        tx.focus("arrangement", false);
                                    } else {
                                        let (a, b) = trim.span(delta);
                                        let row = trim.row();
                                        let lo = (((a as f32) - left) * ppt).max(0.);
                                        let hi = (((b as f32) - left) * ppt).min(width);
                                        s.edit.ghost =
                                            if row >= first && row < first + count && hi > lo {
                                                Some(vec![[
                                                    x + lo,
                                                    ruler + (row - first) as f32 * rh + 3. * u,
                                                    (hi - lo).max(1.),
                                                    ch,
                                                ]])
                                            } else {
                                                Some(Vec::new())
                                            };
                                        s.edit.trim_drag = Some(trim);
                                    }
                                }),
                        );
                    }
                    // Fade handles ride the top corners above the trim grips:
                    // a short horizontal strip each, layered after the trim
                    // grips so the overlap zone belongs to the fade. The
                    // gesture never writes the document while travelling —
                    // the overlay previews the bounded length linked to the
                    // pointer, cancel drops the state with both ends exactly
                    // as they were, and release commits one undoable fade
                    // edit carrying both ends atomically.
                    let fade_h = (12. * u).min(ch * 0.5);
                    for (edge, suffix, edge_x) in [
                        (super::edit::FadeEdge::In, "in", 0.),
                        (super::edit::FadeEdge::Out, "out", cw - grip),
                    ] {
                        let grip_name = format!(
                            "Fade {} of {}: {}, bar {:.2}",
                            if suffix == "in" { "in" } else { "out" },
                            t.name(),
                            clip_name,
                            1. + c.start().get() as f32 / BAR
                        );
                        item = item.child(
                            el().key(format!("fade-clip-{}-{suffix}", c.id()))
                                .absolute(edge_x, 0.)
                                .size(grip, fade_h)
                                .hit()
                                .cursor(rune::Cursor::ResizeEw)
                                .role("button")
                                .label(format!(
                                    "{grip_name}. Drag horizontally to adjust the fade length."
                                ))
                                .focusable(false)
                                .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                                    s.select_clip(clip_row, clip_index);
                                    tx.instant();
                                    tx.focus("arrangement", false);
                                })
                                .pointer_buttons([rune::PointerButton::Primary])
                                .on_drag(move |s: &mut Studio, d, tx| {
                                    tx.instant();
                                    s.edit.ghost = None;
                                    if d.phase == rune::Phase::Down {
                                        s.edit.drag = None;
                                        s.edit.trim_drag = None;
                                        s.edit.fade_drag = if editable {
                                            super::edit::ClipFade::begin(s, clip_id, i, edge)
                                        } else {
                                            None
                                        };
                                        return;
                                    }
                                    let Some(mut fade) = s.edit.fade_drag.take() else {
                                        return;
                                    };
                                    if d.cancelled() || !fade.valid(s, clip_id) {
                                        return;
                                    }
                                    if d.dx.abs() <= 4. {
                                        if d.phase != rune::Phase::Up {
                                            s.edit.fade_drag = Some(fade);
                                        }
                                        return;
                                    }
                                    let ticks = (d.dx / ppt).round() as i64;
                                    let delta = match edge {
                                        super::edit::FadeEdge::In => ticks,
                                        super::edit::FadeEdge::Out => -ticks,
                                    };
                                    fade.slide(delta);
                                    if d.phase == rune::Phase::Up {
                                        fade.commit(s);
                                        tx.focus("arrangement", false);
                                    } else {
                                        s.edit.fade_drag = Some(fade);
                                    }
                                }),
                        );
                    }
                }
                body = body.child(item);
            }
            // Adjacent-overlap transitions: every isolated partial overlap on
            // the lane marks its span once, above the clips. A plain dim zone
            // is an unpaired overlap — the crossfade candidate — and the
            // accent X is an active equal-power pair. The zone is passive:
            // hit-testing stays with the clips beneath it, and the context
            // menu carries the pair state and length textually.
            for ov in rizzdaw_rune::controller::overlaps(t.clips()) {
                let zl = ((ov.start as f32 - left) * ppt).clamp(0., width);
                let zr = ((ov.end as f32 - left) * ppt).clamp(0., width);
                if zr - zl < 1. {
                    continue;
                }
                let zw = zr - zl;
                let ch = rh - 6. * u;
                let right = t.clips()[ov.left + 1].id();
                let mut zone = Shape::new().rect(
                    [0., 0., zw, ch],
                    if ov.paired {
                        self.accent.alpha(0.10)
                    } else {
                        self.ink.alpha(0.06)
                    },
                );
                if ov.paired {
                    let slope = self.accent.alpha(0.85);
                    zone = zone.stroke([[0., 0.], [zw, ch]], 1.4 * u, slope).stroke(
                        [[zw, 0.], [0., ch]],
                        1.4 * u,
                        slope,
                    );
                }
                body = body.child(
                    canvas(zone.view_box(zw, ch))
                        .key(if ov.paired {
                            format!("clip-xfade-{right}")
                        } else {
                            format!("clip-overlap-{right}")
                        })
                        .size(zw, ch)
                        .absolute(x + zl, y + 3. * u)
                        .a11y_hidden(),
                );
            }
        }
        for (n, &[gx, gy, gw, gh]) in s.edit.ghost.iter().flatten().enumerate() {
            body = body.child(
                el().key(if n == 0 {
                    "clip-ghost".to_owned()
                } else {
                    format!("clip-ghost-{n}")
                })
                .absolute(gx, gy)
                .size(gw, gh)
                .radius(3. * u)
                .fill(self.accent.alpha(0.32))
                .border(1.5, self.accent),
            );
        }
        if let Some(target) = s.edit.file_drop {
            let track_count = tracks.len();
            // `None` is the import controller's new-track sentinel; visually that
            // is the first lane after the existing arrangement.
            let insertion_lane = target.lane.unwrap_or(track_count).min(track_count);
            let mut lane_y = None;
            if insertion_lane >= first {
                let y = ruler + (insertion_lane - first) as f32 * rh;
                let bottom = (y + rh - 1.).min(h);
                if y < h && bottom > y + 2. {
                    lane_y = Some(y);
                    body = body
                        .child(
                            el().key("file-drop-lane")
                                .absolute(0., y)
                                .size(w, bottom - y)
                                .fill(self.accent.alpha(0.065))
                                .frame_motion(Anim::INSTANT)
                                .transition(rune::Transition::none())
                                .a11y_hidden(),
                        )
                        .child(
                            el().key("file-drop-lane-edge")
                                .absolute(x, y)
                                .size(width, 1.5 * u)
                                .fill(self.accent.alpha(0.55))
                                .frame_motion(Anim::INSTANT)
                                .transition(rune::Transition::none())
                                .a11y_hidden(),
                        )
                        .child(
                            el().key("file-drop-lane-edge-bottom")
                                .absolute(x, bottom - 1.5 * u)
                                .size(width, 1.5 * u)
                                .fill(self.accent.alpha(0.35))
                                .frame_motion(Anim::INSTANT)
                                .transition(rune::Transition::none())
                                .a11y_hidden(),
                        );
                }
            }
            let forge = target.kind == super::edit::FileDropKind::ForgePreset;
            let px = x + ((target.tick as f32 - left) * ppt).clamp(0., width);
            if !forge {
                body = body.child(
                    el().key("file-drop-position")
                        .absolute(px - 1. * u, 0.)
                        .size(2. * u, h)
                        .fill(self.accent.alpha(0.88))
                        .frame_motion(Anim::INSTANT)
                        .transition(rune::Transition::none())
                        .a11y_hidden(),
                );
            }
            let bar = 1. + target.tick as f32 / BAR;
            let caption = if forge {
                "Apply Forge preset".into()
            } else if target.lane.is_some() {
                format!("Bar {bar:.2}")
            } else {
                format!("New track  ·  Bar {bar:.2}")
            };
            let caption_w = if forge {
                116.
            } else if target.lane.is_some() {
                66.
            } else {
                142.
            } * u;
            let flag_x = if forge {
                (x + width * 0.5 - caption_w * 0.5).clamp(x, (x + width - caption_w).max(x))
            } else {
                (px + 5. * u).clamp(x, (x + width - caption_w).max(x))
            };
            let flag_y = lane_y.map_or(6. * u, |y| (y + 4. * u).min((h - 22. * u).max(6. * u)));
            body = body.child(
                el().key("file-drop-flag")
                    .absolute(flag_x, flag_y)
                    .size(caption_w, 18. * u)
                    .radius(4. * u)
                    .fill(self.accent)
                    .center()
                    .frame_motion(Anim::INSTANT)
                    .transition(rune::Transition::none())
                    .a11y_hidden()
                    .child(
                        self.label(caption, 9.5, 720., self.bg)
                            .transition(rune::Transition::none()),
                    ),
            );
        }
        s.viewport.set((left, ppt, width));
        s.cursor_position();
        body.child(
            el().absolute(x, 0.).size(width, h).clip_soft(0.).child(
                el().key("cursor")
                    .absolute(0., 0.)
                    .size(1.5 * u, h)
                    .fill(self.ink)
                    .live_offset(&s.cursor),
            ),
        )
        .child(ctxmenu::overlay(
            s,
            self,
            ctxmenu::Surface::Arrange,
            "arrangement",
            (w, h),
            arrangement_entries,
            arrangement_execute,
        ))
    }

    pub fn detail(&self, s: &Studio, w: f32, h: f32) -> El {
        let u = self.scale;
        let mut panel = el()
            .key("inspector")
            .size(w, h)
            .fill(self.panel)
            .clip_soft(0.);
        let Some(t) = s.song.doc().tracks().get(s.track) else {
            return panel;
        };
        let Some(c) = t.clips().get(s.clip) else {
            return panel.child(
                self.label(format!("{}   /   No clips", t.name()), 16., 600., self.ink)
                    .absolute(20., 20.),
            );
        };
        let color = tint(t);
        let info = if s.song.events(c).is_empty() {
            "SOURCE".to_owned()
        } else {
            format!("{} EVENTS", s.song.events(c).len())
        };
        let notes = s.song.events(c);
        let mut pitches: Vec<_> = notes.iter().map(|n| n.key).collect();
        pitches.sort_unstable();
        pitches.dedup();
        let x = 267. * u;
        let compact = h < 165. * u;
        panel = panel.child(el().size(3. * u, h).fill(color).absolute(0., 0.));
        // The clip name is exactly editable in place: click it, type, Enter
        // commits through the controller as one undo entry, Escape or focus
        // loss cancels with nothing written. The draft is keyed by clip id
        // so switching the selection never carries a foreign name across.
        let name_y = if compact { 9. } else { 20. } * u;
        let editing = s
            .edit
            .rename_entry
            .as_ref()
            .filter(|entry| entry.clip == c.id());
        if let Some(entry) = editing {
            let error = entry.error;
            panel = panel.child(
                rune::text_input(&entry.edit, rune::TextStyle::new(13., 700.).lh(16.))
                    .key("inspector-name-entry")
                    .label("Clip name")
                    .single_line()
                    .size(130. * u, 24. * u)
                    .padding(3.0)
                    .color(self.ink)
                    .fill(self.bg)
                    .radius(3.0)
                    .border(
                        1.0,
                        if error {
                            Color::srgb(0xff647e)
                        } else {
                            self.accent
                        },
                    )
                    .focus_ring(2.0, 1.0, self.ink)
                    .help(if error {
                        "A single non-empty line. Correct it, or press Escape to cancel."
                    } else {
                        "Type the exact clip name and press Enter."
                    })
                    .on_edit(|s: &mut Studio| {
                        &mut s
                            .edit
                            .rename_entry
                            .as_mut()
                            .expect("name entry field exists only while editing")
                            .edit
                    })
                    .on_submit(|s: &mut Studio, _| submit_clip_name(s))
                    .on_focus_change(move |s: &mut Studio, focused, _| {
                        if !focused {
                            s.edit.rename_entry = None;
                        }
                    })
                    .on_key_preview(move |s: &mut Studio, event, _tx: &mut rune::Tx| {
                        if event.key == rune::Key::Escape {
                            s.edit.rename_entry = None;
                            true
                        } else {
                            false
                        }
                    })
                    .absolute(14. * u, name_y - 2. * u),
            );
        } else {
            let clip_id = c.id();
            let seed = c.name().to_owned();
            panel = panel.child(
                el().key("inspector-name")
                    .size(138. * u, 22. * u)
                    .radius(3.)
                    .label(format!("Clip name {} - activate to edit exactly", c.name()))
                    .child(self.label(short(c.name(), 15), 16., 700., self.ink))
                    .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                        let mut edit = rune::TextEdit::new(seed.clone());
                        edit.anchor = 0;
                        edit.focus = edit.text.len();
                        s.edit.rename_entry = Some(super::edit::RenameEntry {
                            clip: clip_id,
                            edit,
                            error: false,
                        });
                        let key = "inspector-name-entry".to_owned();
                        tx.focus(key.clone(), false);
                        tx.select_all_text(key);
                    })
                    .absolute(14. * u, name_y),
            );
        }
        panel = panel
            .child(
                self.label(&info, 10., 650., self.accent)
                    .absolute(151. * u, if compact { 14. } else { 25. } * u),
            )
            .child(
                self.label(
                    format!(
                        "Bar {:.2}    /    {:.2} bars",
                        1. + c.start().get() as f32 / BAR,
                        c.length().get() as f32 / BAR
                    ),
                    12.,
                    500.,
                    self.dim,
                )
                .absolute(14. * u, if compact { 34. } else { 48. } * u),
            );
        if s.song.events(c).is_empty() {
            // Sample-accurate metadata for audio clips, bottom-anchored in the
            // inspector's text column: a footer below the gain rows that reads
            // in explicitly labeled source units, distinct from the musical
            // bars above. It yields when the panel is too short for it to sit
            // clear of the rows.
            // When the fade row mounts it sits above the footer zone: the
            // footer yields against the fade row's bottom exactly as it
            // does against the gain rows.
            let rows_bottom = if !compact && 190. * u <= h {
                (77. + 68. + 28.) * u
            } else {
                (if compact { 56. + 34. } else { 77. + 34. } + 28.) * u
            };
            let footer_y = h - 15. * u;
            if footer_y >= rows_bottom + 4. * u {
                let rate = s.song.doc().media()[&c.media()].native_rate();
                let frames = length_frames(c.length().get(), s.song.doc().tempo().get(), rate);
                let khz = rate as f64 / 1000.;
                let rate_text = if khz.fract().abs() < 1e-9 {
                    format!("{} kHz", khz as u32)
                } else {
                    format!("{khz:.1} kHz")
                };
                panel = panel.child(
                    self.label(
                        format!(
                            "Length {} samples \u{00b7} offset {} \u{00b7} {}",
                            frames,
                            c.source_offset().get(),
                            rate_text
                        ),
                        9.5,
                        500.,
                        self.dim,
                    )
                    .max_w((x - 22. * u).max(60.))
                    .truncate()
                    .absolute(14. * u, footer_y),
                );
            }
        }
        let id = c.id();
        let track = t.id();
        for (row, (key, scope, db, floor)) in [
            ("gain", "Clip gain", c.gain_db().get(), -120.),
            (
                "volume",
                "Track volume",
                t.volume_db().get(),
                rizz_engine::VOLUME_FLOOR_DB,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = ((if compact { 56. } else { 77. }) + row as f32 * 34.) * u;
            let value = if db.is_finite() {
                format!("{db:+.1} dB")
            } else {
                "−∞ dB".into()
            };
            panel = panel
                .child(
                    self.label(scope, 11.5, 550., self.dim)
                        .absolute(14. * u, y + 6. * u),
                )
                .child(
                    self.label(&value, 12., 650., self.ink)
                        .absolute(95. * u, y + 6. * u),
                );
            let step = move |s: &mut Studio, delta: f32| {
                let next = if db < floor && delta > 0. {
                    floor
                } else if db + delta < floor {
                    f32::NEG_INFINITY
                } else {
                    db + delta
                };
                s.run(|ctl| {
                    if row == 0 {
                        ctl.set_clip_gain(id, next)
                    } else {
                        ctl.set_volume(track, next)
                    }
                });
            };
            // One keyboard stop per row, following the tempo transport
            // pattern: the row is a focusable slider-role control handling
            // arrow adjustment itself, and the −/+ faces are presentation
            // affordances that click through but never take focus.
            let mut rowctl = el()
                .key(key)
                .role("slider")
                .label(format!("{scope} {value}"))
                .focusable(true)
                .focus_ring(2., 1., self.accent)
                .size(60. * u, 28. * u)
                .a11y_value(&value)
                .range_value(f64::from(db), f64::from(floor), 24.)
                .on_key_preview(move |s: &mut Studio, ev, _| {
                    if ev.mods.cmd || ev.mods.alt || ev.mods.ctrl || ev.mods.logo {
                        return false;
                    }
                    let delta = match ev.key {
                        rune::Key::Left | rune::Key::Down => -1.,
                        rune::Key::Right | rune::Key::Up => 1.,
                        _ => return false,
                    };
                    step(s, if ev.mods.shift { delta * 0.1 } else { delta });
                    true
                });
            for (i, (label, delta)) in [("−", -1.), ("+", 1.)].into_iter().enumerate() {
                rowctl = rowctl.child(
                    self.control(&format!("{key}-{i}"), label, 28., false, move |s| {
                        step(s, delta)
                    })
                    .label(format!(
                        "{scope} {value}, {} by 1 dB",
                        if i == 0 { "decrease" } else { "increase" }
                    ))
                    .role("presentation")
                    .focusable(false)
                    .absolute(32. * i as f32 * u, 0.),
                );
            }
            panel = panel.child(rowctl.absolute(161. * u, y));
        }
        // WI-FADEUNIT-85: exact fade lengths, one row under the gain rows.
        // Each end is a click-to-edit chip opening a milliseconds entry that
        // shows the tick-rounded truth live before commit. The row yields in
        // compact heights and whenever it cannot sit clear of the footer
        // zone - the drag grips on the arrangement remain the compact
        // editing path.
        let fade_y = ((if compact { 56. } else { 77. }) + 68.) * u;
        let fade_fits = !compact && 190. * u <= h;
        if fade_fits {
            let bpm = s.song.doc().tempo().get();
            let editing = s
                .edit
                .fade_entry
                .as_ref()
                .filter(|entry| entry.clip == c.id());
            panel = panel.child(
                self.label("Fades", 11.5, 550., self.dim)
                    .absolute(14. * u, fade_y + 6. * u),
            );
            for (edge, suffix, chip_x) in [
                (super::edit::FadeEdge::In, "in", 95.),
                (super::edit::FadeEdge::Out, "out", 168.),
            ] {
                let ticks = match edge {
                    super::edit::FadeEdge::In => c.fade_in().get(),
                    super::edit::FadeEdge::Out => c.fade_out().get(),
                };
                let ms = super::edit::fade_ticks_to_ms(ticks, bpm);
                let editing_this = editing.filter(|entry| entry.edge == edge);
                if let Some(entry) = editing_this {
                    let error = entry.error;
                    let key = format!("inspector-fade-{suffix}-entry");
                    // The live rounding caption: what the draft converts to
                    // in exact ticks and what those ticks sound as, so the
                    // musician sees the quantization before committing.
                    let caption = entry
                        .edit
                        .text
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .and_then(|ms| super::edit::fade_ms_to_ticks(ms, bpm))
                        .map(|t| {
                            format!(
                                "{} ticks · {:.1} ms",
                                t,
                                super::edit::fade_ticks_to_ms(t, bpm)
                            )
                        })
                        .unwrap_or_else(|| "not a millisecond count".to_owned());
                    panel = panel.child(
                        rune::text_input(&entry.edit, rune::TextStyle::new(12., 650.).lh(15.))
                            .key(key)
                            .label(format!("Fade {suffix} in milliseconds"))
                            .single_line()
                            .size(70. * u, 22. * u)
                            .padding(2.0)
                            .color(self.ink)
                            .fill(self.bg)
                            .radius(3.0)
                            .border(
                                1.0,
                                if error {
                                    Color::srgb(0xff647e)
                                } else {
                                    self.accent
                                },
                            )
                            .focus_ring(2.0, 1.0, self.ink)
                            .help(if error {
                                "A non-negative millisecond count inside the clip, clear of the opposite fade. Correct it, or press Escape to cancel."
                            } else {
                                "Type the exact fade length in milliseconds and press Enter."
                            })
                            .on_edit(move |s: &mut Studio| {
                                &mut s
                                    .edit
                                    .fade_entry
                                    .as_mut()
                                    .expect("fade entry field exists only while editing")
                                    .edit
                            })
                            .on_submit(|s: &mut Studio, _| s.submit_fade_entry())
                            .on_focus_change(move |s: &mut Studio, focused, _| {
                                if !focused {
                                    s.edit.fade_entry = None;
                                }
                            })
                            .on_key_preview(move |s: &mut Studio, event, _tx: &mut rune::Tx| {
                                if event.key == rune::Key::Escape {
                                    s.edit.fade_entry = None;
                                    true
                                } else {
                                    false
                                }
                            })
                            .absolute(chip_x * u, fade_y),
                    );
                    // The caption takes the remaining row width so it never
                    // collides with the sibling end.
                    panel = panel.child(
                        self.label(&caption, 9., 500., self.dim)
                            .max_w((267. - chip_x - 74.).max(40.) * u)
                            .truncate()
                            .absolute((chip_x + 74.) * u, fade_y + 7. * u),
                    );
                } else if editing.is_none() {
                    let clip_id = c.id();
                    panel = panel.child(
                        el().key(format!("inspector-fade-{suffix}"))
                            .size(66. * u, 20. * u)
                            .radius(3.)
                            .label(format!(
                                "Fade {suffix} {ms:.1} milliseconds, {ticks} ticks - activate to edit exactly"
                            ))
                            .child(self.label(
                                format!("{suffix} {ms:.0} ms"),
                                10.5,
                                600.,
                                if ticks > 0 { self.ink } else { self.dim },
                            ))
                            .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                                let seed = format!("{ms:.1}");
                                let mut edit = rune::TextEdit::new(seed);
                                edit.anchor = 0;
                                edit.focus = edit.text.len();
                                s.edit.fade_entry = Some(super::edit::FadeEntry {
                                    clip: clip_id,
                                    edge,
                                    edit,
                                    error: false,
                                });
                                let key = format!("inspector-fade-{suffix}-entry");
                                tx.focus(key.clone(), false);
                                tx.select_all_text(key);
                            })
                            .absolute(chip_x * u, fade_y),
                    );
                }
            }
        }
        // WI-DUPRANGE-99: exact bar-count duplicate, one row under the fade
        // row. Audio clips only - the fill copies back-to-back, so the bar
        // span must divide exactly into whole copies, and the live caption
        // previews every placement or the refusal before anything writes.
        let dup_fits = fade_fits;
        if dup_fits && rizzdaw_rune::controller::Controller::midi_grid(c).is_err() {
            let dup_y = fade_y + 21. * u;
            let editing = s
                .edit
                .dup_entry
                .as_ref()
                .filter(|entry| entry.clip == c.id());
            if let Some(entry) = editing {
                let error = entry.error;
                let caption = match entry.edit.text.trim().parse::<i64>() {
                    Ok(bars) if bars > 0 => match s.dup_range_plan(c, bars) {
                        Ok(placements) => {
                            let list = placements
                                .iter()
                                .map(i64::to_string)
                                .collect::<Vec<_>>()
                                .join(", ");
                            format!(
                                "{} {}: {}",
                                placements.len(),
                                if placements.len() == 1 {
                                    "copy"
                                } else {
                                    "copies"
                                },
                                list
                            )
                        }
                        Err(reason) => reason,
                    },
                    _ => "not a bar count".to_owned(),
                };
                panel = panel.child(
                    rune::text_input(&entry.edit, rune::TextStyle::new(12., 650.).lh(15.))
                        .key("inspector-dup-bars-entry")
                        .label("Duplicate for bars")
                        .single_line()
                        .size(70. * u, 18. * u)
                        .padding(2.0)
                        .color(self.ink)
                        .fill(self.bg)
                        .radius(3.0)
                        .border(
                            1.0,
                            if error {
                                Color::srgb(0xff647e)
                            } else {
                                self.accent
                            },
                        )
                        .focus_ring(2.0, 1.0, self.ink)
                        .help(if error {
                            "A positive whole bar count filling exactly into copies, clear of other clips. Correct it, or press Escape to cancel."
                        } else {
                            "Type the exact bar count to fill and press Enter."
                        })
                        .on_edit(move |s: &mut Studio| {
                            &mut s
                                .edit
                                .dup_entry
                                .as_mut()
                                .expect("dup entry field exists only while editing")
                                .edit
                        })
                        .on_submit(|s: &mut Studio, _| s.submit_dup_entry())
                        .on_focus_change(move |s: &mut Studio, focused, _| {
                            if !focused {
                                s.edit.dup_entry = None;
                            }
                        })
                        .on_key_preview(move |s: &mut Studio, event, _tx: &mut rune::Tx| {
                            if event.key == rune::Key::Escape {
                                s.edit.dup_entry = None;
                                true
                            } else {
                                false
                            }
                        })
                        .absolute(95. * u, dup_y),
                );
                panel = panel.child(
                    self.label(&caption, 9., 500., self.dim)
                        .max_w(95. * u)
                        .truncate()
                        .absolute(169. * u, dup_y + 5. * u),
                );
            } else if editing.is_none() {
                let clip_id = c.id();
                panel = panel.child(
                    el().key("inspector-dup-bars")
                        .size(66. * u, 18. * u)
                        .radius(3.)
                        .label("Duplicate for an exact bar count - activate to enter")
                        .child(self.label("duplicate", 10.5, 600., self.dim))
                        .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                            let edit = rune::TextEdit::new("");
                            s.edit.dup_entry = Some(super::edit::DupEntry {
                                clip: clip_id,
                                edit,
                                error: false,
                            });
                            tx.focus("inspector-dup-bars-entry".to_owned(), false);
                        })
                        .absolute(95. * u, dup_y),
                );
            }
        }
        let area = w - x - 16. * u;
        let height = h - 30. * u;
        let mut grid = Shape::new().rect([0., 0., area, height], self.bg);
        let beats = c.length().get() as f32 / (BAR / 4.);
        for beat in 0..(beats.ceil() as usize).min(128) {
            let left = beat as f32 * area / beats;
            grid = grid.rect([left, 0., 1., height], self.grid);
            if beat % 4 == 0 {
                panel = panel.child(
                    self.label(format!("{}.1", beat / 4 + 1), 10., 650., self.dim)
                        .absolute(x + left, 5. * u),
                );
            }
        }
        if let (Some(low), Some(high)) = (pitches.first(), pitches.last()) {
            let span = (high - low).max(1) as f32;
            let mut prev = -20. * u;
            for key in pitches.iter().rev() {
                let y =
                    height * (0.07 + 0.74 * (high - key) as f32 / span) + (height * 0.035).min(6.);
                grid = grid.rect([0., y, area, 1.], self.grid.alpha(0.55));
                if y - prev >= 13. * u {
                    let name = if *high < 16 {
                        format!("P{:02}", key + 1)
                    } else {
                        let pc = [
                            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
                        ][usize::from(*key) % 12];
                        format!("{pc}{}", i16::from(*key) / 12 - 1)
                    };
                    panel = panel.child(
                        self.label(name, 10., 650., self.dim)
                            .absolute(x - 32. * u, y + 17. * u),
                    );
                    prev = y;
                }
            }
            grid = grid.rect(
                [0., height * 0.88, area, height * 0.12],
                self.grid.alpha(0.24),
            );
            panel = panel.child(
                self.label("VEL", 9., 700., self.dim)
                    .absolute(x - 32. * u, 18. * u + height * 0.94),
            );
        } else {
            grid = grid.rect([0., height * 0.5, area, 1.], self.grid);
        }
        let shape = marks(
            &s.song,
            c,
            grid,
            Plot {
                width: area,
                height,
                ppt: area / c.length().get() as f32,
                offset: 0.,
                device_scale: self.device_scale,
                fg: color,
            },
            true,
        );
        panel.child(
            canvas(shape.view_box(area, height))
                .label(format!("{}: {} over {:.2} beats", c.name(), info, beats))
                .size(area, height)
                .absolute(x, 23. * u),
        )
    }
}

/// Viewport geometry needed to turn an arrangement-local browser-file drag
/// position into the same insertion target used by the drop handler.
#[derive(Clone, Copy, Debug)]
struct ArrangementDropMetrics {
    sidebar: f32,
    width: f32,
    ruler: f32,
    row_height: f32,
    first: usize,
    count: usize,
    left: f32,
    ppt: f32,
}

/// Single source of truth for browser-file drop targeting. Dropping over the
/// ruler targets the selected lane; dropping in the unused rows below the last
/// lane returns `lane: None`, which the import controller treats as "append a
/// new track". Keeping this pure lets hover feedback and the eventual drop never
/// disagree about where the clip will land.
fn browser_file_drop_target(
    track_count: usize,
    selected: usize,
    x: f32,
    y: f32,
    metrics: ArrangementDropMetrics,
) -> super::edit::FileDropTarget {
    let lane = if track_count == 0 {
        None
    } else if y < metrics.ruler {
        Some(selected.min(track_count - 1))
    } else {
        let row =
            metrics.first + ((y - metrics.ruler).max(0.) / metrics.row_height).floor() as usize;
        (row < metrics.first + metrics.count && row < track_count).then_some(row)
    };
    let tick = (metrics.left + (x - metrics.sidebar).clamp(0., metrics.width) / metrics.ppt)
        .round()
        .max(0.) as i64;
    super::edit::FileDropTarget {
        lane,
        tick,
        kind: super::edit::FileDropKind::Audio,
    }
}

fn lift(color: Color, min: f32) -> Color {
    let l = color.luminance();
    if l < min {
        color.mix(Color::srgb(0xffffff), (min - l) / (1. - l))
    } else {
        color
    }
}

#[derive(Clone, Copy)]
struct Plot {
    device_scale: f32,
    width: f32,
    height: f32,
    ppt: f32,
    offset: f32,
    fg: Color,
}

// A single retained Rune canvas per visible clip, never a UI node per note or sample.
fn marks(song: &Score, c: &Clip, mut shape: Shape, plot: Plot, detail: bool) -> Shape {
    let Plot {
        device_scale,
        width,
        height,
        ppt,
        offset,
        fg,
    } = plot;
    let notes = song.events(c);
    if !notes.is_empty() {
        let lo = notes.iter().map(|n| n.key).min().unwrap_or(0);
        let hi = notes.iter().map(|n| n.key).max().unwrap_or(0);
        let span = (hi - lo).max(1) as f32;
        for n in notes {
            let start = n.start * ppt + offset;
            let left = start.max(0.);
            let end = (start + (n.len * ppt).max(1.8)).min(width);
            if end <= left {
                continue;
            }
            let y = height * (0.07 + 0.74 * (hi - n.key) as f32 / span);
            let h = if detail {
                (height * 0.07).min(12.)
            } else {
                (height * 0.12).clamp(1.8, 5.)
            };
            shape = shape.rounded_rect(
                [left, y, end - left, h],
                1.,
                fg.alpha(0.6 + n.velocity as f32 / 320.),
            );
            if detail {
                let vel = height * 0.11 * n.velocity as f32 / 127.;
                shape = shape.rect([left, height - vel, 2., vel], fg);
            }
        }
    } else if let Some(pyramid) = song.peaks.get(&c.media()) {
        use rizzdaw_rune::timeline::{ClipSpan, Viewport, VisibleClip, Waveform, frames_per_tick};
        let view = Viewport {
            left_tick: -f64::from(offset) / f64::from(ppt),
            px_per_tick: ppt.into(),
            width: width.into(),
            height: height.into(),
            scroll_y: 0.,
            track_height: height.into(),
        };
        let visible = VisibleClip {
            span: ClipSpan {
                start: 0,
                end: c.length().get(),
                track: 0,
                clip: 0,
            },
            x0: 0.,
            x1: view.width,
            y0: 0.,
            y1: view.height,
        };
        let wave = Waveform {
            source_offset: c.source_offset().get() as u64,
            frames: pyramid.frames(),
            frames_per_tick: frames_per_tick(
                song.doc().tempo().get(),
                song.doc().media()[&c.media()].native_rate(),
            ),
        };
        let spp = wave.frames_per_pixel(&view, device_scale.into());
        let Some(level) = pyramid.level(pyramid.level_for_samples_per_pixel(spp)) else {
            return shape;
        };
        let raw = if spp < level.samples_per_pair() as f64 {
            song.ctl.native_audio(c.media())
        } else {
            None
        };
        let stride = if raw.is_some() {
            1
        } else {
            level.samples_per_pair()
        };
        let channels = pyramid.channels() as usize;
        let lanes = if detail && channels == 2 && height >= 80. {
            2
        } else {
            1
        };
        let half = height / (2. * lanes as f32);
        let pixel = 1. / device_scale;
        for lane in 0..lanes {
            let mid = (lane * 2 + 1) as f32 * half;
            shape = shape.rect([0., mid, width, pixel], fg.alpha(0.18));
            wave.columns(
                &view,
                visible,
                device_scale.into(),
                stride,
                |i| {
                    (lane..channels)
                        .step_by(lanes)
                        .filter_map(|ch| match &raw {
                            Some(pcm) => pcm.channel(ch).get(i).map(|&v| (v, v)),
                            None => level.min_max(ch, i),
                        })
                        .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))
                },
                |i, lo, hi| {
                    if lo == 0. && hi == 0. {
                        return;
                    }
                    let top = mid - hi.clamp(-1., 1.) * half;
                    let bottom = mid - lo.clamp(-1., 1.) * half;
                    shape = std::mem::take(&mut shape).rect(
                        [i as f32 * pixel, top, pixel, (bottom - top).max(pixel)],
                        fg,
                    );
                },
            );
        }
    }
    shape
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Key, KeyEvent, Runtime};
    use std::path::{Path, PathBuf};

    fn metrics() -> ArrangementDropMetrics {
        ArrangementDropMetrics {
            sidebar: 192.,
            width: 800.,
            ruler: 30.,
            row_height: 50.,
            first: 2,
            count: 4,
            left: 960.,
            ppt: 2.,
        }
    }

    #[test]
    fn browser_file_drop_target_matches_lanes_ruler_blank_space_and_time_clamps() {
        let m = metrics();
        let ruler = browser_file_drop_target(8, 5, 192., 10., m);
        assert_eq!(
            ruler.lane,
            Some(5),
            "the ruler drops onto the selected lane"
        );
        assert_eq!(ruler.tick, 960);

        let lane = browser_file_drop_target(8, 5, 292., 80., m);
        assert_eq!(lane.lane, Some(3));
        assert_eq!(lane.tick, 1010);

        // Row six is just outside the four-row visible window (rows 2..6).
        let below = browser_file_drop_target(8, 5, 292., 230., m);
        assert_eq!(
            below.lane, None,
            "unused arrangement space appends a new track"
        );

        // Row five exists geometrically but not in a five-track document.
        let missing = browser_file_drop_target(5, 5, 292., 180., m);
        assert_eq!(missing.lane, None);

        // Horizontal drops clamp to the timeline edges, including drops over the
        // track-header sidebar (which are still valid arrangement drops).
        let before = browser_file_drop_target(8, 5, 0., 80., m);
        assert_eq!(before.tick, 960);
        let after = browser_file_drop_target(8, 5, 1200., 80., m);
        assert_eq!(after.tick, 1360);
    }

    fn key(rt: &mut Runtime<Studio>, key: rune::Key) {
        let event = rune::KeyEvent::from(key);
        rt.key(event.clone());
        rt.key_up(event);
        rt.frame(0.016);
    }

    fn inspector_runtime() -> anyhow::Result<Runtime<Studio>> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let song = Score::load(&path, true)?;
        Ok(Runtime::new(
            Studio::new(song),
            |s: &Studio, _: &mut Cx<Studio>| {
                let p = Palette::new(s.style, 900., 200., 1.);
                el().size(900., 200.).child(p.detail(s, 900., 200.))
            },
            (900., 200.),
            Env::new(true, 1.),
        ))
    }

    #[test]
    fn inspector_sample_line_distinguishes_samples_from_bars() -> anyhow::Result<()> {
        let mut rt = inspector_runtime()?;
        rt.frame(0.);
        let elements = rt.elements();
        let text = |needle: &str| {
            elements
                .iter()
                .find(|e| e.text.as_deref().is_some_and(|t| t.contains(needle)))
        };
        // The musical timing line is labeled in bars.
        let bars = text("bars").expect("musical timing line");
        assert!(
            bars.text
                .as_deref()
                .is_some_and(|t| t.contains("2.00 bars")),
            "clip length reads in bars: {:?}",
            bars.text
        );
        // The sample-accurate line names its unit explicitly: at 120 bpm and
        // 48 kHz the 7680-tick fixture clip consumes exactly 192000 frames.
        let samples = text("samples").expect("sample-accurate line");
        assert_eq!(
            samples.text.as_deref(),
            Some("Length 192000 samples \u{00b7} offset 0 \u{00b7} 48 kHz"),
            "sample length, source offset and native rate are explicit"
        );
        assert!(
            !samples.text.as_deref().unwrap().contains("bars"),
            "the two unit systems never mix on one line"
        );
        assert!(
            samples.rect[1] > bars.rect[1],
            "sample detail reads below the musical timing"
        );
        // The sample line never overlaps any other text and stays inside the
        // inspector panel even at compact heights.
        for other in &elements {
            if other.text.is_some() && !std::ptr::eq(other, samples) && other.rect[1] < 260. {
                let overlap = samples.rect[0] < other.rect[0] + other.rect[2]
                    && other.rect[0] < samples.rect[0] + samples.rect[2]
                    && samples.rect[1] < other.rect[1] + other.rect[3]
                    && other.rect[1] < samples.rect[1] + samples.rect[3];
                assert!(
                    !overlap,
                    "sample line {:?} overlaps {:?}",
                    samples.rect,
                    (other.rect, other.text.as_deref())
                );
            }
        }
        Ok(())
    }

    /// WI-FADEUNIT-85 pure math: milliseconds convert to exact ticks at the
    /// song tempo, rounding half away from zero, and the rounded-back time
    /// the entry shows is the honest inverse.
    #[test]
    fn fade_ms_conversion_is_exact_at_the_song_tempo() {
        // At 120 bpm one millisecond is exactly 1.92 ticks.
        assert_eq!(
            super::super::edit::fade_ms_to_ticks(100., 120.),
            Some(192),
            "100ms exact"
        );
        assert_eq!(
            super::super::edit::fade_ms_to_ticks(0., 120.),
            Some(0),
            "silence is exact"
        );
        // 101ms is 193.92 ticks - rounds to 194, and the inverse reveals it.
        assert_eq!(
            super::super::edit::fade_ms_to_ticks(101., 120.),
            Some(194),
            "rounds nearest"
        );
        let shown = super::super::edit::fade_ticks_to_ms(194, 120.);
        assert!(
            (shown - 101.0416).abs() < 0.001,
            "the shown time is the rounded truth: {shown}"
        );
        // Exact halves round away from zero: no integer millisecond hits a
        // half-tick at 120bpm, so feed the exact fractional input that does -
        // the millisecond value converting to precisely 0.5 ticks.
        assert_eq!(
            super::super::edit::fade_ms_to_ticks(0.5 * 60000. / (960. * 120.), 120.),
            Some(1),
            "exact halves round away from zero"
        );
        // Tempo dependence is exact: at 140bpm 100ms is 224 ticks.
        assert_eq!(
            super::super::edit::fade_ms_to_ticks(100., 140.),
            Some(224),
            "tempo-exact"
        );
        // Negative and non-finite are invalid, never zero.
        assert_eq!(
            super::super::edit::fade_ms_to_ticks(-1., 120.),
            None,
            "negative refuses"
        );
        assert_eq!(
            super::super::edit::fade_ms_to_ticks(f64::NAN, 120.),
            None,
            "NaN refuses"
        );
        // The inverse is exact where the forward is.
        assert_eq!(
            super::super::edit::fade_ticks_to_ms(192, 120.),
            100.,
            "inverse exact"
        );
    }

    /// WI-FADEUNIT-85: the inspector's fade entry writes exact tick-rounded
    /// lengths, shows the rounding before commit, and never touches the
    /// opposite end.
    #[test]
    fn fade_entry_commits_tick_rounded_lengths_with_one_undo() -> anyhow::Result<()> {
        let mut rt = inspector_runtime()?;
        rt.frame(0.);
        let clip_id = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].id();
        let (in_before, out_before) = {
            let c = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].clone();
            (c.fade_in().get(), c.fade_out().get())
        };
        assert!(
            rt.find("inspector-fade-in").is_some(),
            "the fade-in value is a clickable control"
        );
        rt.click("inspector-fade-in");
        rt.frame(0.016);
        assert!(
            rt.find("inspector-fade-in-entry").is_some(),
            "clicking opens the exact entry"
        );
        rt.paste("100");
        rt.frame(0.016);
        // The rounding caption is visible before commit: at 120bpm 100ms is
        // exactly 192 ticks, and the caption says so.
        let caption = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .find(|t| t.contains("192") && t.contains("tick"))
            .expect("the tick-rounded caption shows before commit");
        assert!(
            caption.contains("100"),
            "the caption carries the rounded-back time: {caption}"
        );
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        let clip = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].clone();
        assert_eq!(clip.fade_in().get(), 192, "the rounded ticks write exactly");
        assert_eq!(
            clip.fade_out().get(),
            out_before,
            "the opposite end is never touched"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before + (if in_before == 192 { 0 } else { 1 }),
            "one undo entry for a real change"
        );
        assert!(
            rt.find("inspector-fade-in-entry").is_none(),
            "the entry closes after committing"
        );
        // The out fade edits independently: 50ms is exactly 96 ticks.
        rt.click("inspector-fade-out");
        rt.frame(0.016);
        rt.paste("50");
        rt.frame(0.016);
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        let clip = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].clone();
        assert_eq!(clip.fade_out().get(), 96, "the out fade writes exactly");
        assert_eq!(clip.fade_in().get(), 192, "the in fade stands");
        let _ = clip_id;
        Ok(())
    }

    /// WI-DUPRANGE-99: the exact bar-count duplicate previews every
    /// placement before commit and writes them in one undoable edit.
    #[test]
    fn dup_range_previews_and_commits_exact_placements_in_one_undo() -> anyhow::Result<()> {
        let mut rt = inspector_runtime()?;
        rt.frame(0.);
        // Drive off the second clip: it ends at 15360 with empty timeline
        // beyond - the happy path needs room.
        rt.update(|s, _| {
            s.track = 0;
            s.clip = 1;
        });
        rt.frame(0.016);
        assert!(
            rt.find("inspector-dup-bars").is_some(),
            "the bar-count duplicate control shows for an audio clip"
        );
        rt.click("inspector-dup-bars");
        rt.frame(0.016);
        assert!(
            rt.find("inspector-dup-bars-entry").is_some(),
            "clicking opens the exact entry"
        );
        rt.paste("4");
        rt.frame(0.016);
        // The preview names every placement before commit: four bars of a
        // two-bar clip is exactly two copies, at 15360 and 23040.
        let caption = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .find(|t| t.contains("copies") || t.contains("copy"))
            .expect("the placement preview shows before commit");
        assert!(
            caption.contains("2") && caption.contains("15360") && caption.contains("23040"),
            "every placement previews exactly: {caption}"
        );
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        let clips = &rt.state.song.doc().tracks()[0].clips();
        assert_eq!(clips.len(), 4, "two copies join the fixture pair");
        assert!(
            clips
                .iter()
                .any(|c| c.start().get() == 15360 && c.length().get() == 7680),
            "the first copy places exactly at the original end"
        );
        assert!(
            clips
                .iter()
                .any(|c| c.start().get() == 23040 && c.length().get() == 7680),
            "the second copy lands back-to-back exactly"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before + 1,
            "the whole fill is one undoable edit"
        );
        // One undo restores the fixture pair exactly.
        rt.state.song.ctl.undo()?;
        rt.frame(0.016);
        assert_eq!(
            rt.state.song.doc().tracks()[0].clips().len(),
            2,
            "one undo reverts the whole fill"
        );
        assert!(
            rt.find("inspector-dup-bars-entry").is_none(),
            "the entry closes after committing"
        );
        Ok(())
    }

    /// WI-DUPRANGE-99: occupied ranges, inexact spans and malformed input
    /// refuse atomically - nothing written, no undo entry, the draft kept.
    #[test]
    fn dup_range_refuses_occupied_inexact_and_malformed_atomically() -> anyhow::Result<()> {
        let mut rt = inspector_runtime()?;
        rt.frame(0.);
        // The first clip ends at 7680 - exactly where the second fixture
        // clip sits. Any fill is occupied from the first copy on.
        rt.update(|s, _| {
            s.track = 0;
            s.clip = 0;
        });
        rt.frame(0.016);
        rt.click("inspector-dup-bars");
        rt.frame(0.016);
        rt.paste("2");
        rt.frame(0.016);
        let caption = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .find(|t| t.contains("occupied"))
            .expect("the occupied refusal explains itself live");
        assert!(
            caption.contains("7680"),
            "the refusal names the blocking position exactly: {caption}"
        );
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        assert_eq!(
            rt.state.song.doc().tracks()[0].clips().len(),
            2,
            "an occupied fill writes nothing"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "no undo entry for a refusal"
        );
        assert!(
            rt.find("inspector-dup-bars-entry").is_some(),
            "the draft survives the refusal for correction"
        );
        // Inexact: three bars of a two-bar clip can never fill exactly.
        // Switch to the unoccupied second clip and reopen there.
        rt.update(|s, _| {
            s.track = 0;
            s.clip = 1;
        });
        rt.frame(0.016);
        rt.click("inspector-dup-bars");
        rt.frame(0.016);
        rt.paste("3");
        rt.frame(0.016);
        let caption = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .find(|t| t.contains("exactly") || t.contains("whole"))
            .expect("the inexact refusal explains itself live");
        assert!(
            caption.contains("3"),
            "the refusal carries the requested count: {caption}"
        );
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        assert_eq!(
            rt.state.song.doc().tracks()[0].clips().len(),
            2,
            "an inexact fill writes nothing either"
        );
        // Malformed input refuses with the count untouched: delete the
        // digit and type words.
        key(&mut rt, rune::Key::Backspace);
        rt.frame(0.016);
        rt.paste("two");
        rt.frame(0.016);
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        assert_eq!(
            rt.state.song.doc().tracks()[0].clips().len(),
            2,
            "malformed input writes nothing"
        );
        // Escape cancels: no writes, the entry closes.
        key(&mut rt, rune::Key::Escape);
        rt.frame(0.016);
        assert!(
            rt.find("inspector-dup-bars-entry").is_none(),
            "escape cancels"
        );
        assert_eq!(
            rt.state.song.doc().tracks()[0].clips().len(),
            2,
            "cancellation never writes"
        );
        Ok(())
    }

    /// WI-DUPRANGE-99: a protected lane refuses before anything writes -
    /// the refusal names the protection and the count never lands.
    #[test]
    fn dup_range_refuses_a_protected_track_atomically() -> anyhow::Result<()> {
        let mut rt = inspector_runtime()?;
        rt.frame(0.);
        rt.update(|s, _| {
            s.track = 0;
            s.clip = 1;
        });
        rt.frame(0.016);
        let track_id = rt.state.song.doc().tracks()[0].id();
        rt.state.song.ctl.set_track_locked(track_id, true)?;
        rt.frame(0.016);
        rt.click("inspector-dup-bars");
        rt.frame(0.016);
        rt.paste("4");
        rt.frame(0.016);
        let caption = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .find(|t| t.contains("protected"))
            .expect("the protection refusal explains itself live");
        assert!(
            caption.contains("track"),
            "the refusal names what is protected: {caption}"
        );
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        assert_eq!(
            rt.state.song.doc().tracks()[0].clips().len(),
            2,
            "a protected fill writes nothing"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "no undo entry for a protected refusal"
        );
        key(&mut rt, rune::Key::Escape);
        rt.frame(0.016);
        Ok(())
    }

    /// WI-FADEUNIT-85: invalid, oversize and overlapping drafts reject with
    /// nothing written - and the opposite end is never shortened to fit.
    #[test]
    fn fade_entry_rejects_invalid_oversize_and_overlap_atomically() -> anyhow::Result<()> {
        let mut rt = inspector_runtime()?;
        rt.frame(0.);
        let length = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip]
            .length()
            .get();
        // Seed a real opposite fade: 25% of the clip length.
        let clip_id = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].id();
        let shape =
            rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].fade_shape();
        rt.state.song.ctl.set_fade(clip_id, 0, length / 4, shape)?;
        rt.frame(0.016);

        // Invalid text: nothing writes, the entry stays open in error.
        rt.click("inspector-fade-in");
        rt.frame(0.016);
        rt.paste("abc");
        rt.frame(0.016);
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "an invalid draft writes nothing"
        );
        assert!(
            rt.find("inspector-fade-in-entry").is_some(),
            "the entry stays open for correction"
        );

        // Oversize: 4100ms at 120bpm is exactly 7872 ticks - beyond the
        // 7680-tick clip even with the opposite end at zero.
        // The musician corrects the rejection by retyping the draft:
        // backspace the wrong text away, paste the replacement.
        for _ in 0..3 {
            key(&mut rt, rune::Key::Backspace);
        }
        rt.paste("4100");
        rt.frame(0.016);
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        let clip = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].clone();
        assert_eq!(clip.fade_in().get(), 0, "oversize writes nothing");
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "oversize writes nothing"
        );
        assert!(
            rt.state.notice.contains("longer than the whole clip"),
            "the oversize refusal names its own cause: {}",
            rt.state.notice
        );

        // Overlap: 3600ms is exactly 6912 ticks - inside the clip length
        // alone, but with the opposite quarter it crosses the end. The
        // refusal never shortens the opposite end to fit.
        for _ in 0..4 {
            key(&mut rt, rune::Key::Backspace);
        }
        rt.paste("3600");
        rt.frame(0.016);
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        let clip = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].clone();
        assert_eq!(clip.fade_in().get(), 0, "overlap writes nothing");
        assert_eq!(
            clip.fade_out().get(),
            length / 4,
            "the opposite end is never shortened to fit"
        );
        assert!(
            rt.state.notice.contains("overlap") || rt.state.notice.contains("opposite"),
            "the refusal names the overlap: {}",
            rt.state.notice
        );
        Ok(())
    }

    /// The center of the clip at index 0 on track 0 - the clip the split
    /// tests drive explicitly.
    fn first_clip0_center(rt: &Runtime<Studio>) -> (f32, f32) {
        let id = rt.state.song.doc().tracks()[0].clips()[0].id();
        let key = format!("clip-{id}");
        let element = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key.as_str()))
            .expect("clip 0 element exists");
        (
            element.rect[0] + element.rect[2] / 2.,
            element.rect[1] + element.rect[3] / 2.,
        )
    }

    /// WI-SPLITFADE-92 pure math: the resulting fades follow the document
    /// contract exactly - the left part keeps the fade-in clamped to its
    /// own length with no fade-out, the right part keeps the fade-out
    /// clamped likewise with no fade-in.
    #[test]
    fn dup_range_placements_math_is_exact_or_nothing() {
        // A two-bar clip ending at 7680 filling four bars: exactly two
        // copies, back-to-back at 7680 and 15360.
        assert_eq!(
            super::super::edit::dup_range_placements(7680, 7680, 4, 3840),
            Some(vec![7680, 15360]),
            "whole copies fill the span exactly"
        );
        // One bar requested of a two-bar clip: zero copies is a refusal.
        assert_eq!(
            super::super::edit::dup_range_placements(7680, 7680, 1, 3840),
            None,
            "a span shorter than one copy refuses"
        );
        // Three bars of a two-bar clip: the overhanging half-copy is
        // inexact - refusal, never a silent truncation.
        assert_eq!(
            super::super::edit::dup_range_placements(7680, 7680, 3, 3840),
            None,
            "a fractional copy refuses"
        );
        // Zero and negative counts refuse.
        assert_eq!(
            super::super::edit::dup_range_placements(7680, 7680, 0, 3840),
            None,
            "zero bars is nothing"
        );
        // A single exact copy is the floor.
        assert_eq!(
            super::super::edit::dup_range_placements(3840, 960, 1, 3840),
            Some(vec![960]),
            "one exact copy places immediately after the end"
        );
    }

    #[test]
    fn split_fades_math_matches_the_document_contract_exactly() {
        // A cut beyond the fade-in keeps it whole on the left.
        assert_eq!(
            super::super::edit::split_fades(960, 480, 7680, 1920),
            (960, 480),
            "both fades survive whole when the cut clears them"
        );
        // A cut inside the fade-in clamps it to the left length exactly:
        // the whole left part becomes the fade, the right starts dry.
        assert_eq!(
            super::super::edit::split_fades(960, 480, 7680, 480),
            (480, 480),
            "the fade-in truncates at the cut exactly"
        );
        // A cut inside the fade-out clamps it to the right length exactly.
        assert_eq!(
            super::super::edit::split_fades(960, 480, 7680, 7440),
            (960, 240),
            "the fade-out truncates at the cut exactly"
        );
        // A cut at the fade-in boundary keeps it whole exactly.
        assert_eq!(
            super::super::edit::split_fades(960, 480, 7680, 960),
            (960, 480),
            "the boundary is whole, not truncated"
        );
        // No fades, nothing to show.
        assert_eq!(
            super::super::edit::split_fades(0, 0, 7680, 1000),
            (0, 0),
            "dry stays dry"
        );
    }

    /// WI-SPLITFADE-92: the split menu item displays both resulting fades
    /// exactly before the cut commits, and explains blocked cuts.
    #[test]
    fn split_menu_displays_resulting_fades_and_blocked_cuts() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        rt.update(|s, _| {
            s.track = 0;
            s.clip = 0;
        });
        rt.frame(0.016);
        let clip_id = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].id();
        let (start, length, shape) = {
            let c = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].clone();
            (c.start().get(), c.length().get(), c.fade_shape())
        };
        rt.state.song.ctl.set_fade(clip_id, 960, 240, shape)?;
        rt.frame(0.016);
        // Playhead inside the fade-in: the menu shows both resulting fades -
        // the truncated left fade-in and the whole right fade-out.
        let cut = start + 480;
        rt.update(move |s, _| s.position = cut);
        rt.frame(0.016);
        let (x, y) = first_clip0_center(&rt);
        right_click(&mut rt, x, y);
        assert!(rt.find("ctx-menu-popup").is_some(), "clip menu opens");
        let text = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .find(|t| t.contains("Split at playhead"))
            .expect("the split item reads");
        assert!(
            text.contains("480") && text.contains("240") && !text.contains("960"),
            "the truncated fade-in and the whole fade-out display exactly: {text}"
        );
        assert!(
            text.contains("in") && text.contains("out"),
            "both ends are named: {text}"
        );
        key(&mut rt, rune::Key::Escape);
        rt.frame(0.016);
        // Playhead clear of the fades: the full lengths display.
        rt.update(move |s, _| s.position = start + 1920);
        rt.frame(0.016);
        right_click(&mut rt, x, y);
        let text = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .find(|t| t.contains("Split at playhead"))
            .expect("the split item reads");
        assert!(
            text.contains("960") && text.contains("240"),
            "whole fades display exactly: {text}"
        );
        key(&mut rt, rune::Key::Escape);
        rt.frame(0.016);
        // Playhead outside the clip: the blocked cut explains itself.
        rt.update(move |s, _| s.position = start + length + 480);
        rt.frame(0.016);
        right_click(&mut rt, x, y);
        let element = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("ctx-clip-split"))
            .expect("the split item exists");
        assert!(element.disabled, "the blocked cut is disabled");
        let text = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .find(|t| t.contains("Split at playhead"))
            .expect("the split item reads");
        assert!(
            text.contains("outside"),
            "the blocked cut explains itself: {text}"
        );
        Ok(())
    }

    /// WI-SPLITFADE-92: splitting inside the fade writes the contract fades
    /// exactly, preserving source offsets, gain and undo - and neighbors
    /// are byte-identical.
    #[test]
    fn split_inside_fade_preserves_offsets_gain_undo_and_neighbors() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        rt.update(|s, _| {
            s.track = 0;
            s.clip = 0;
        });
        rt.frame(0.016);
        let track = rt.state.track;
        let clip_id = rt.state.song.doc().tracks()[track].clips()[rt.state.clip].id();
        let original = rt.state.song.doc().tracks()[track].clips()[rt.state.clip].clone();
        let (start, shape) = (original.start().get(), original.fade_shape());
        let neighbor_before: Vec<(rizz_core::ClipId, i64, i64, i64)> = rt.state.song.doc().tracks()
            [track]
            .clips()
            .iter()
            .filter(|c| c.id() != clip_id)
            .map(|c| {
                (
                    c.id(),
                    c.start().get(),
                    c.length().get(),
                    c.source_offset().get(),
                )
            })
            .collect();
        rt.state.song.ctl.set_fade(clip_id, 960, 480, shape)?;
        rt.state.song.ctl.set_clip_gain(clip_id, -3.0)?;
        rt.frame(0.016);
        // Cut inside the fade-in at 480 ticks in.
        let cut = start + 480;
        rt.update(move |s, _| s.position = cut);
        rt.frame(0.016);
        let (x, y) = first_clip0_center(&rt);
        right_click(&mut rt, x, y);
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        rt.click("ctx-clip-split");
        rt.frame(0.016);
        let clips = rt.state.song.doc().tracks()[track].clips().to_vec();
        let left = clips
            .iter()
            .find(|c| c.id() == clip_id)
            .expect("left keeps the id");
        assert_eq!(left.length().get(), 480, "the left part length is exact");
        assert_eq!(left.fade_in().get(), 480, "the truncated fade-in is exact");
        assert_eq!(left.fade_out().get(), 0, "the left part has no fade-out");
        assert_eq!(left.gain_db().get(), -3.0, "the gain carries to the left");
        let right = clips
            .iter()
            .find(|c| c.id() != clip_id && c.start().get() == cut)
            .expect("the right part starts at the cut");
        assert_eq!(right.fade_in().get(), 0, "the right part starts dry");
        assert_eq!(right.fade_out().get(), 480, "the whole fade-out carries");
        assert_eq!(right.gain_db().get(), -3.0, "the gain carries to the right");
        // The source offset shifts by the cut length in native frames
        // exactly: at the fixture's 120bpm and 48kHz one tick is 25 frames.
        assert_eq!(
            right.source_offset().get() - original.source_offset().get(),
            480 * 25,
            "the source offset shifts exactly in native frames"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before + 1,
            "the split is exactly one undo entry"
        );
        // Neighbors are byte-identical in identity, placement and offset.
        let neighbor_after: Vec<(rizz_core::ClipId, i64, i64, i64)> = rt.state.song.doc().tracks()
            [track]
            .clips()
            .iter()
            .filter(|c| c.id() != clip_id && neighbor_before.iter().any(|(id, ..)| *id == c.id()))
            .map(|c| {
                (
                    c.id(),
                    c.start().get(),
                    c.length().get(),
                    c.source_offset().get(),
                )
            })
            .collect();
        assert_eq!(neighbor_before, neighbor_after, "neighbors are untouched");
        // One undo restores the original clip whole.
        assert!(rt.state.song.ctl.undo()?, "the split undoes");
        rt.frame(0.016);
        // The split reselects the right part, so read the restoration by
        // identity: the original clip id returns whole, fades and all.
        let restored = rt.state.song.doc().tracks()[track]
            .clips()
            .iter()
            .find(|c| c.id() == clip_id)
            .expect("the original clip id returns")
            .clone();
        assert_eq!(
            restored.length().get(),
            original.length().get(),
            "undo restores the length"
        );
        assert_eq!(restored.fade_in().get(), 960, "undo restores the fade-in");
        assert_eq!(restored.gain_db().get(), -3.0, "undo restores the gain");
        Ok(())
    }

    /// WI-RELABEL-77: the inspector's clip name edits exactly - typed text
    /// commits as one undo entry with the clip's identity, MIDI and source
    /// names completely untouched.
    #[test]
    fn inspector_name_edits_exactly_preserving_identity_and_media() -> anyhow::Result<()> {
        let mut rt = inspector_runtime()?;
        rt.frame(0.);
        let (clip_id, original_name, passthrough_before, media_before) = {
            let c = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].clone();
            (
                c.id(),
                c.name().to_owned(),
                c.passthrough().as_json().map(str::to_owned),
                c.media(),
            )
        };
        assert!(
            rt.find("inspector-name").is_some(),
            "the name is a clickable control"
        );
        rt.click("inspector-name");
        rt.frame(0.016);
        assert!(
            rt.find("inspector-name-entry").is_some(),
            "clicking the name opens the exact entry"
        );
        // The draft is seeded with the exact current name, fully selected -
        // typing replaces it wholesale.
        rt.paste("Lead take 03");
        rt.frame(0.016);
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        let clip = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].clone();
        assert_eq!(clip.name(), "Lead take 03", "the exact typed name commits");
        assert_eq!(clip.id(), clip_id, "the clip ID never changes");
        assert_eq!(
            clip.passthrough().as_json().map(str::to_owned),
            passthrough_before,
            "embedded MIDI and recipe metadata are byte-identical"
        );
        assert_eq!(
            clip.media(),
            media_before,
            "the media reference never changes"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before + 1,
            "the rename is exactly one undo entry"
        );
        assert!(
            rt.find("inspector-name-entry").is_none(),
            "the entry closes after committing"
        );
        // One undo restores the original name exactly.
        assert!(rt.state.song.ctl.undo()?, "the rename undoes");
        rt.frame(0.016);
        let clip = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].clone();
        assert_eq!(
            clip.name(),
            original_name,
            "undo restores the original name"
        );
        Ok(())
    }

    /// WI-RELABEL-77: whitespace-only drafts reject with nothing written,
    /// and Escape cancels the entry with nothing written.
    #[test]
    fn inspector_name_rejects_whitespace_and_cancels_cleanly() -> anyhow::Result<()> {
        let mut rt = inspector_runtime()?;
        rt.frame(0.);
        let original_name = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip]
            .name()
            .to_owned();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        rt.click("inspector-name");
        rt.frame(0.016);
        rt.paste("   ");
        rt.frame(0.016);
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        let clip = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].clone();
        assert_eq!(clip.name(), original_name, "whitespace never writes");
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "a rejected draft is not an edit"
        );
        assert!(
            rt.find("inspector-name-entry").is_some(),
            "the rejected draft stays open for correction"
        );
        // Escape cancels: the draft closes with nothing written.
        key(&mut rt, rune::Key::Escape);
        rt.frame(0.016);
        assert!(
            rt.find("inspector-name-entry").is_none(),
            "Escape cancels the entry"
        );
        let clip = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].clone();
        assert_eq!(clip.name(), original_name, "cancellation writes nothing");
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "cancellation is not an edit"
        );
        Ok(())
    }

    /// WI-RELABEL-77: the renamed clip name survives save and reopen
    /// exactly, with the clip id intact across the round trip.
    #[test]
    fn inspector_name_survives_save_and_reopen() -> anyhow::Result<()> {
        use std::fs;
        let original =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/afterglow");
        let temp =
            std::env::temp_dir().join(format!("rune-relabel-{}", rizz_core::ProjectId::new()));
        fs::create_dir(&temp)?;
        for entry in fs::read_dir(&original)? {
            let entry = entry?;
            if entry.path().is_file() {
                fs::copy(entry.path(), temp.join(entry.file_name()))?;
            }
        }
        let source = temp.join("Afterglow.rizz.json");
        let song = Score::load(&source, true)?;
        let mut rt = Runtime::new(
            Studio::new(song),
            |s: &Studio, _: &mut Cx<Studio>| {
                let p = Palette::new(s.style, 900., 200., 1.);
                el().size(900., 200.).child(p.detail(s, 900., 200.))
            },
            (900., 200.),
            Env::new(true, 1.),
        );
        rt.frame(0.);
        rt.click("inspector-name");
        rt.frame(0.016);
        rt.paste("Reopened take");
        rt.frame(0.016);
        key(&mut rt, rune::Key::Enter);
        rt.frame(0.016);
        let clip_id = rt.state.song.doc().tracks()[rt.state.track].clips()[rt.state.clip].id();
        let saved = temp.join("Renamed.rizz");
        rt.state.song.ctl.save_as_verified(&saved)?;
        drop(rt);
        // Reopen: the name is exactly as typed, on the same clip id.
        let reopened = Score::load(&saved, true)?;
        let track = &reopened.doc().tracks()[0];
        let clip = track
            .clips()
            .iter()
            .find(|c| c.id() == clip_id)
            .expect("the clip id survives the round trip");
        assert_eq!(
            clip.name(),
            "Reopened take",
            "the exact typed name survives save and reopen"
        );
        Ok(())
    }

    #[test]
    fn inspector_sample_line_survives_compact_and_yields_when_short() -> anyhow::Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        // Compact inspector (h = 160): the sample line sits clear of the gain
        // rows, inside the panel, still fully labeled.
        let mut compact = Runtime::new(
            Studio::new(Score::load(&path, true)?),
            |s: &Studio, _: &mut Cx<Studio>| {
                let p = Palette::new(s.style, 900., 160., 1.);
                el().size(900., 160.).child(p.detail(s, 900., 160.))
            },
            (900., 160.),
            Env::new(true, 1.),
        );
        compact.frame(0.);
        let elements = compact.elements();
        let samples = elements
            .iter()
            .find(|e| e.text.as_deref().is_some_and(|t| t.contains("samples")))
            .expect("compact inspector keeps the sample line");
        assert_eq!(
            samples.text.as_deref(),
            Some("Length 192000 samples \u{00b7} offset 0 \u{00b7} 48 kHz")
        );
        let rows: Vec<_> = elements
            .iter()
            .filter(|e| {
                e.text
                    .as_deref()
                    .is_some_and(|t| t.contains("dB") || t == "Clip gain" || t == "Track volume")
            })
            .collect();
        assert!(!rows.is_empty(), "gain rows are mounted");
        for row in &rows {
            let overlap = samples.rect[0] < row.rect[0] + row.rect[2]
                && row.rect[0] < samples.rect[0] + samples.rect[2]
                && samples.rect[1] < row.rect[1] + row.rect[3]
                && row.rect[1] < samples.rect[1] + samples.rect[3];
            assert!(
                !overlap,
                "sample line {:?} overlaps row {:?}",
                samples.rect,
                (row.rect, row.text.as_deref())
            );
        }
        assert!(
            samples.rect[1] + samples.rect[3] <= 160.,
            "sample line stays inside the compact panel: {:?}",
            samples.rect
        );
        // Short inspector (h = 130): the rows crowd the bottom, so the
        // supplementary sample line yields entirely instead of overlapping.
        let mut short = Runtime::new(
            Studio::new(Score::load(&path, true)?),
            |s: &Studio, _: &mut Cx<Studio>| {
                let p = Palette::new(s.style, 900., 130., 1.);
                el().size(900., 130.).child(p.detail(s, 900., 130.))
            },
            (900., 130.),
            Env::new(true, 1.),
        );
        short.frame(0.);
        assert!(
            short
                .elements()
                .iter()
                .all(|e| !e.text.as_deref().is_some_and(|t| t.contains("samples"))),
            "the supplementary sample line yields when space runs out"
        );
        Ok(())
    }

    #[test]
    fn inspector_sample_math_is_exact_at_44k1_and_48k() {
        // The 7680-tick fixture clip at 120 bpm: exactly four seconds.
        assert_eq!(length_frames(7680, 120., 48_000), 192000);
        assert_eq!(length_frames(7680, 120., 44_100), 176400);
        // One tick is an exact integer at 48 kHz but not at 44.1 kHz, where
        // the display rounds to the nearest frame instead of truncating.
        assert_eq!(length_frames(1, 120., 48_000), 25);
        assert_eq!(length_frames(1, 120., 44_100), 23);
        // Rounding applies to the whole length, never accumulated per tick:
        // two ticks at 44.1 kHz are 45.9375 frames and round to 46, not 2*23.
        assert_eq!(length_frames(2, 120., 44_100), 46);
    }

    fn arrangement_drag_runtime() -> anyhow::Result<Runtime<Studio>> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let song = Score::load(&path, true)?;
        Ok(Runtime::new(
            Studio::new(song),
            |s: &Studio, _: &mut Cx<Studio>| {
                let p = Palette::new(s.style, 1100., 620., 1.);
                el().size(1100., 620.)
                    .child(p.arrangement(s, 1000., 620.).absolute(0., 0.))
                    .child(
                        el().key("test-drag-source")
                            .absolute(1050., 10.)
                            .size(30., 30.)
                            .drag_payload(super::super::browser::BrowserFileDrag {
                                path: PathBuf::from("drag-feedback.wav"),
                            }),
                    )
            },
            (1100., 620.),
            Env::new(true, 1.),
        ))
    }

    #[test]
    fn forge_preset_drag_is_accepted_by_arrangement_lanes() -> anyhow::Result<()> {
        let song_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let song = crate::Score::load(&song_path, true)?;
        let mut rt = Runtime::new(
            Studio::new(song),
            |s: &Studio, _: &mut Cx<Studio>| {
                let p = Palette::new(s.style, 1100., 620., 1.);
                el().size(1100., 620.)
                    .child(p.arrangement(s, 1000., 620.).absolute(0., 0.))
                    .child(
                        el().key("test-forge-drag-source")
                            .absolute(1050., 10.)
                            .size(30., 30.)
                            .drag_payload(super::super::browser::BrowserForgeDrag {
                                preset: rizz_dsp::forge::presets::ALL[0].name,
                            }),
                    )
            },
            (1100., 620.),
            Env::new(true, 1.),
        );
        rt.frame(0.0);
        rt.pointer_down(1065., 25.);
        rt.pointer_move(1025., 25.);
        assert!(rt.is_app_dragging());
        rt.pointer_move(500., 100.);
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.edit.file_drop.is_some(),
            "Forge presets use the same honest arrangement insertion target as audio files"
        );
        assert!(rt.find("file-drop-lane").is_some());
        assert!(
            rt.find("file-drop-position").is_none(),
            "an instrument preset has no timeline insertion position"
        );
        rt.cancel_pointer();
        rt.frame(0.016);
        assert_eq!(rt.state.edit.file_drop, None);

        super::super::browser_forge::apply_drop(
            &mut rt.state,
            rizz_dsp::forge::presets::ALL[0].name,
            None,
        );
        assert_eq!(rt.state.notice, "Drop the preset on an existing track");
        assert!(
            !rt.state.song.ctl.forge_edit_active(),
            "the empty arrangement area must not mean the selected track"
        );
        Ok(())
    }

    #[test]
    fn browser_drag_hover_shows_and_clears_arrangement_insertion_feedback() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.0);
        rt.pointer_down(1065., 25.);
        rt.pointer_move(1025., 25.);
        assert!(
            rt.is_app_dragging(),
            "test source crosses the payload drag threshold"
        );

        rt.pointer_move(500., 100.);
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.edit.file_drop.is_some(),
            "hovering the arrangement records an insertion target"
        );
        assert!(rt.find("file-drop-lane").is_some());
        assert!(rt.find("file-drop-position").is_some());
        assert!(rt.find("file-drop-flag").is_some());

        // Insertion feedback is direct manipulation: its frame must not chase
        // the pointer on the default layout spring.
        rt.pointer_move(900., 100.);
        rt.frame(2.0 / 60.0);
        let (rect, _) = rt
            .presented("file-drop-position")
            .expect("drop position remains visible while hovering");
        let target = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("file-drop-position"))
            .map(|e| e.target)
            .unwrap_or(rect);
        assert!(
            (rect[0] - target[0]).abs() < 0.01,
            "insertion line should reach its retargeted x immediately: rect={rect:?} target={target:?}"
        );

        rt.pointer_move(1050., 100.);
        rt.frame(2.0 / 60.0);
        assert_eq!(
            rt.state.edit.file_drop, None,
            "leaving the arrangement clears the insertion target"
        );
        assert!(rt.find("file-drop-position").is_none());
        rt.pointer_up(1050., 100.);
        rt.frame(3.0 / 60.0);
        assert!(!rt.is_app_dragging());
        Ok(())
    }

    fn context_key(rt: &mut Runtime<Studio>, k: Key) {
        let event = KeyEvent::from(k);
        rt.key(event.clone());
        rt.key_up(event);
        rt.frame(0.016);
    }

    fn first_clip_center(rt: &Runtime<Studio>) -> (String, f32, f32) {
        let element = rt
            .elements()
            .into_iter()
            .find(|element| {
                element
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("clip-"))
                    && !element.exiting
                    && element.rect[2] > 4.
                    && element.rect[3] > 4.
            })
            .expect("fixture arrangement has a visible clip");
        (
            element.key.clone().unwrap_or_default(),
            element.rect[0] + element.rect[2] * 0.5,
            element.rect[1] + element.rect[3] * 0.5,
        )
    }

    fn right_click(rt: &mut Runtime<Studio>, x: f32, y: f32) {
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(0.016);
    }

    #[test]
    fn trim_grips_are_named_accessible_nonfocusable_buttons() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        let clips: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("clip-") && !k.contains("trim"))
                    && !e.exiting
                    && e.rect[2] > 30.
            })
            .collect();
        assert!(!clips.is_empty(), "wide fixture clips exist");
        let elements = rt.elements();
        let mut names = std::collections::HashSet::new();
        for clip in &clips {
            let id = clip.key.as_deref().unwrap().trim_start_matches("clip-");
            for suffix in ["start", "end"] {
                let key = format!("trim-clip-{id}-{suffix}");
                let Some(grip) = elements
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key.as_str()))
                else {
                    continue;
                };
                assert!(!grip.focusable, "{key} must stay out of the tab order");
                let name = grip.label.clone().unwrap_or_default();
                assert!(
                    name.contains("Trim") && name.contains("bar"),
                    "{key} carries a descriptive unique name, got {name:?}"
                );
                assert!(names.insert(name), "grip names must be unique");
            }
        }
        assert!(!names.is_empty(), "at least one grip is exposed");
        Ok(())
    }

    #[test]
    fn clip_edge_drag_previews_then_commits_one_grid_trim() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        let element = rt
            .elements()
            .into_iter()
            .find(|element| {
                element
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("clip-"))
                    && !element.exiting
                    && element.rect[2] > 30.
            })
            .expect("wide fixture clip exists");
        let key = element.key.clone().expect("clip key");
        let id = rt.state.song.doc().tracks()[0].clips()[0].id();
        let before = rt.state.song.doc().tracks()[0].clips()[0].clone();
        let x = element.rect[0] + 2.;
        let y = element.rect[1] + element.rect[3] * 0.5;
        assert_eq!(key, format!("clip-{id}"));

        rt.pointer_down(x, y);
        rt.frame(0.016);
        assert!(
            rt.state.edit.trim_drag.is_some(),
            "the left grip starts a trim gesture"
        );
        rt.pointer_move(x + 32., y);
        rt.frame(0.016);
        assert!(
            rt.state.edit.ghost.as_ref().is_some_and(|g| g.len() == 1),
            "moving the edge previews exactly one trimmed clip"
        );
        assert_eq!(
            rt.state.song.doc().tracks()[0].clips()[0].start(),
            before.start(),
            "the document is untouched until pointer-up"
        );
        rt.pointer_up(x + 32., y);
        rt.frame(0.016);
        let after = rt.state.song.doc().tracks()[0].clips()[0].clone();
        assert!(rt.state.edit.trim_drag.is_none());
        assert!(rt.state.edit.ghost.is_none());
        assert_eq!(after.end(), before.end(), "left trim keeps the end fixed");
        assert!(
            after.start() > before.start(),
            "dragging the left edge right trims the clip: {}",
            rt.state.notice
        );
        let grid = rt.state.drag_step();
        assert_eq!(
            (after.start().get() - before.start().get()) % grid,
            0,
            "unmodified edge drags snap to the arrangement grid"
        );
        assert!(
            rt.state.song.ctl.undo()?,
            "one undo step is enough for the whole edge drag"
        );
        assert_eq!(
            rt.state.song.doc().tracks()[0].clips()[0].start(),
            before.start()
        );
        Ok(())
    }

    /// Fade grips ride the top corners of a wide clip: discoverable,
    /// named and out of the tab order exactly like the trim grips.
    #[test]
    fn fade_grips_are_named_accessible_nonfocusable_buttons() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        let clips: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("clip-") && !k.contains("trim"))
                    && !e.exiting
                    && e.rect[2] > 30.
            })
            .collect();
        assert!(!clips.is_empty(), "wide fixture clips exist");
        let elements = rt.elements();
        let mut names = std::collections::HashSet::new();
        for clip in &clips {
            let id = clip.key.as_deref().unwrap().trim_start_matches("clip-");
            for suffix in ["in", "out"] {
                let key = format!("fade-clip-{id}-{suffix}");
                let Some(grip) = elements
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key.as_str()))
                else {
                    continue;
                };
                assert!(!grip.focusable, "{key} must stay out of the tab order");
                let name = grip.label.clone().unwrap_or_default();
                assert!(
                    name.contains("Fade") && name.contains("bar"),
                    "{key} carries a descriptive unique name, got {name:?}"
                );
                assert!(names.insert(name), "grip names must be unique");
            }
        }
        assert!(!names.is_empty(), "at least one fade grip is exposed");
        Ok(())
    }

    /// Dragging the fade-in handle right shows a linked preview on the clip
    /// while the document stays untouched, then commits exactly one undoable
    /// fade edit on release; the untouched end survives intact.
    #[test]
    fn fade_in_handle_drag_previews_then_commits_one_undo() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        let clip = rt.state.song.doc().tracks()[0].clips()[0].clone();
        let id = clip.id();
        let key = format!("fade-clip-{id}-in");
        let grip = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key.as_str()) && !e.exiting)
            .expect("the fade-in grip is mounted on a wide clip");
        let x = grip.rect[0] + grip.rect[2] * 0.5;
        let y = grip.rect[1] + grip.rect[3] * 0.5;
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();

        rt.pointer_down(x, y);
        rt.frame(0.016);
        assert!(
            rt.state.edit.fade_drag.is_some(),
            "the top-corner grip starts a fade gesture"
        );
        rt.pointer_move(x + 48., y);
        rt.frame(0.016);
        assert_eq!(
            rt.state.song.doc().tracks()[0].clips()[0].fade_in(),
            clip.fade_in(),
            "the document is untouched until pointer-up"
        );
        assert!(
            rt.state
                .edit
                .fade_drag
                .as_ref()
                .is_some_and(|drag| drag.lengths().0 != clip.fade_in().get()),
            "the drag previews a bounded fade length linked to the pointer"
        );
        rt.pointer_move(x + 48., y);
        rt.pointer_up(x + 48., y);
        rt.frame(0.016);
        let after = rt.state.song.doc().tracks()[0].clips()[0].clone();
        assert!(rt.state.edit.fade_drag.is_none());
        assert!(
            after.fade_in() > clip.fade_in(),
            "dragging the fade-in handle right lengthens the fade-in: {}",
            rt.state.notice
        );
        assert_eq!(
            after.fade_out(),
            clip.fade_out(),
            "the untouched end survives the commit intact"
        );
        assert_eq!(
            after.fade_shape(),
            clip.fade_shape(),
            "the committed edit preserves the fade shape"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before + 1,
            "the whole drag is exactly one undo entry"
        );
        assert!(rt.state.song.ctl.undo()?, "one undo reverts the drag");
        let reverted = rt.state.song.doc().tracks()[0].clips()[0].clone();
        assert_eq!(reverted.fade_in(), clip.fade_in());
        assert_eq!(reverted.fade_out(), clip.fade_out());
        Ok(())
    }

    /// Dragging the fade-out handle left lengthens the fade-out, clamped
    /// against the other end, and cancelling mid-travel restores BOTH ends
    /// exactly — no partial write, no undo entry.
    #[test]
    fn fade_out_drag_clamps_and_cancel_restores_both_ends() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        let clip = rt.state.song.doc().tracks()[0].clips()[0].clone();
        let id = clip.id();
        // Give the clip a real fade-out first so cancellation has something
        // meaningful to preserve on the untouched end.
        let existing_out = clip.length().get() / 4;
        rt.state
            .song
            .ctl
            .set_fade(id, 0, existing_out, clip.fade_shape())?;
        rt.frame(0.016);
        let key = format!("fade-clip-{id}-out");
        let grip = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key.as_str()) && !e.exiting)
            .expect("the fade-out grip is mounted on a wide clip");
        let x = grip.rect[0] + grip.rect[2] * 0.5;
        let y = grip.rect[1] + grip.rect[3] * 0.5;

        // A long leftward travel clamps against the clip length instead of
        // crossing into the other end or going negative.
        rt.pointer_down(x, y);
        rt.frame(0.016);
        rt.pointer_move(x - 2000., y);
        rt.frame(0.016);
        rt.pointer_up(x - 2000., y);
        rt.frame(0.016);
        let faded = rt.state.song.doc().tracks()[0].clips()[0].clone();
        assert!(
            faded.fade_out().get() <= faded.length().get() - faded.fade_in().get(),
            "fade-out is clamped so both ends fit inside the clip"
        );
        assert!(
            faded.fade_out().get() > existing_out,
            "the leftward drag lengthened the fade-out"
        );
        assert_eq!(faded.fade_in().get(), 0, "the fade-in end is untouched");

        // Cancel mid-travel: both ends stay exactly as committed above and
        // the undo history gains nothing.
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        rt.pointer_down(x, y);
        rt.frame(0.016);
        rt.pointer_move(x - 32., y);
        rt.frame(0.016);
        assert!(rt.state.edit.fade_drag.is_some());
        rt.cancel_pointer();
        rt.frame(0.016);
        assert!(
            rt.state.edit.fade_drag.is_none(),
            "cancel drops the gesture"
        );
        let cancelled = rt.state.song.doc().tracks()[0].clips()[0].clone();
        assert_eq!(
            cancelled.fade_in(),
            faded.fade_in(),
            "cancel restores the fade-in end exactly"
        );
        assert_eq!(
            cancelled.fade_out(),
            faded.fade_out(),
            "cancel restores the fade-out end exactly"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "a cancelled drag never reaches the undo history"
        );
        Ok(())
    }

    /// Alt-drag slips the source window inside the media: the clip never
    /// moves on the timeline, the waveform preview and sample feedback
    /// follow the pointer while the document stays untouched, and release
    /// commits exactly one undoable slip.
    #[test]
    fn alt_drag_slips_source_with_feedback_and_commits_one_undo() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        // The fixture clip exactly consumes its media — trim the end halfway
        // so later material exists for the window to slip into.
        let id = rt.state.song.doc().tracks()[0].clips()[0].id();
        let full = rt.state.song.doc().tracks()[0].clips()[0].length().get();
        rt.state
            .song
            .ctl
            .trim_clip(id, rizz_core::edit::TrimEdge::End, -full / 2)?;
        // Programmatic edits bypass the runtime's invalidation: without this
        // the layout lags a frame behind the document.
        rt.invalidate();
        rt.frame(0.016);
        let clip = rt.state.song.doc().tracks()[0].clips()[0].clone();
        let element = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(format!("clip-{id}").as_str()) && !e.exiting)
            .expect("fixture clip is mounted");
        let x = element.rect[0] + element.rect[2] * 0.5;
        let y = element.rect[1] + element.rect[3] * 0.5;
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();

        rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods::ALT));
        rt.pointer_down(x, y);
        rt.frame(0.016);
        assert!(
            rt.state.edit.slip_drag.is_some(),
            "alt-drag starts a slip gesture"
        );
        assert!(
            rt.state.edit.drag.is_none(),
            "alt-drag never starts a clip move"
        );
        // Dragging left pulls the content left: the fixed window hears later
        // material, so the source offset increases.
        rt.pointer_move(x - 64., y);
        rt.frame(0.016);
        assert_eq!(
            rt.state.song.doc().tracks()[0].clips()[0].source_offset(),
            clip.source_offset(),
            "the document is untouched until pointer-up"
        );
        assert!(
            rt.state
                .edit
                .slip_drag
                .as_ref()
                .is_some_and(|drag| drag.delta() > 0),
            "the preview window slides with the pointer"
        );
        assert!(
            rt.elements().iter().any(|e| !e.exiting
                && e.key.as_deref() == Some(format!("clip-slip-feedback-{id}").as_str())),
            "the drag exposes live sample-offset feedback on the clip"
        );
        rt.pointer_up(x - 64., y);
        rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods::NONE));
        rt.frame(0.016);
        let after = rt.state.song.doc().tracks()[0].clips()[0].clone();
        assert!(rt.state.edit.slip_drag.is_none());
        assert!(
            after.source_offset() > clip.source_offset(),
            "the slip commits a later source window: {}",
            rt.state.notice
        );
        assert_eq!(after.start(), clip.start(), "the clip never moves");
        assert_eq!(after.length(), clip.length(), "the window never resizes");
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before + 1,
            "the whole slip is exactly one undo entry"
        );
        assert!(rt.state.song.ctl.undo()?, "one undo reverts the slip");
        assert_eq!(
            rt.state.song.doc().tracks()[0].clips()[0].source_offset(),
            clip.source_offset()
        );
        Ok(())
    }

    /// The window stops at the material bounds in both directions and a
    /// cancelled slip writes nothing at all.
    #[test]
    fn slip_stops_at_material_bounds_and_cancel_writes_nothing() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        let id = rt.state.song.doc().tracks()[0].clips()[0].id();
        let full = rt.state.song.doc().tracks()[0].clips()[0].length().get();
        rt.state
            .song
            .ctl
            .trim_clip(id, rizz_core::edit::TrimEdge::End, -full / 2)?;
        // Programmatic edits bypass the runtime's invalidation: without this
        // the layout lags a frame behind the document.
        rt.invalidate();
        rt.frame(0.016);
        let clip = rt.state.song.doc().tracks()[0].clips()[0].clone();
        let media = rt.state.song.doc().media()[&clip.media()].clone();
        let frames = media.length_frames() as i64;
        let element = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(format!("clip-{id}").as_str()) && !e.exiting)
            .expect("fixture clip is mounted");
        let x = element.rect[0] + element.rect[2] * 0.5;
        let y = element.rect[1] + element.rect[3] * 0.5;

        rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods::ALT));
        // A huge leftward travel clamps at the end of the material: the
        // window never extends past the last frame.
        rt.pointer_down(x, y);
        rt.frame(0.016);
        rt.pointer_move(x - 4000., y);
        rt.frame(0.016);
        rt.pointer_up(x - 4000., y);
        rt.frame(0.016);
        let doc = rt.state.song.doc().clone();
        let slipped = doc.tracks()[0].clips()[0].clone();
        let map = rizz_core::ConstantTempoMap::new(doc.tempo(), media.native_rate())?;
        let length_frames = rizz_core::TimeMap::ticks_to_samples(&map, slipped.length()).get();
        assert!(
            slipped.source_offset().get() >= 0
                && slipped.source_offset().get() + length_frames <= frames,
            "the window stays inside the material: offset {} len {} of {}",
            slipped.source_offset().get(),
            length_frames,
            frames
        );
        assert!(
            slipped.source_offset().get() > 0,
            "the clamped slip still moved into the material"
        );

        // A huge rightward travel back clamps at the first frame — the
        // offset never goes negative.
        rt.pointer_down(x, y);
        rt.frame(0.016);
        rt.pointer_move(x + 4000., y);
        rt.frame(0.016);
        rt.pointer_up(x + 4000., y);
        rt.frame(0.016);
        assert_eq!(
            rt.state.song.doc().tracks()[0].clips()[0]
                .source_offset()
                .get(),
            0,
            "slipping back stops exactly at the first frame"
        );

        // Cancel mid-travel: the document and the history gain nothing.
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        rt.pointer_down(x, y);
        rt.frame(0.016);
        rt.pointer_move(x - 64., y);
        rt.frame(0.016);
        assert!(rt.state.edit.slip_drag.is_some());
        rt.cancel_pointer();
        rt.frame(0.016);
        rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods::NONE));
        assert!(
            rt.state.edit.slip_drag.is_none(),
            "cancel drops the gesture"
        );
        assert_eq!(
            rt.state.song.doc().tracks()[0].clips()[0]
                .source_offset()
                .get(),
            0,
            "cancel never writes the document"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "a cancelled slip never reaches the undo history"
        );
        Ok(())
    }

    /// The zoomed waveform oracle: the rendering follows the slipped window,
    /// and after one undo the zoomed waveform is exactly the original again.
    #[test]
    fn zoomed_waveform_matches_original_after_slip_undo() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        let id = rt.state.song.doc().tracks()[0].clips()[0].id();
        let full = rt.state.song.doc().tracks()[0].clips()[0].length().get();
        rt.state
            .song
            .ctl
            .trim_clip(id, rizz_core::edit::TrimEdge::End, -full / 2)?;
        // Programmatic edits bypass the runtime's invalidation: without this
        // the layout lags a frame behind the document.
        rt.invalidate();
        rt.frame(0.016);
        let clip = rt.state.song.doc().tracks()[0].clips()[0].clone();
        let zoomed = Plot {
            width: 400.,
            height: 60.,
            ppt: 0.5,
            offset: 0.,
            device_scale: 1.,
            fg: rune::Color::srgb(0x8099b3),
        };
        let before = marks(&rt.state.song, &clip, Shape::new(), zoomed, false);
        assert!(
            !before.is_empty(),
            "the fixture clip renders waveform content when zoomed"
        );

        let element = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(format!("clip-{id}").as_str()) && !e.exiting)
            .expect("fixture clip is mounted");
        let x = element.rect[0] + element.rect[2] * 0.5;
        let y = element.rect[1] + element.rect[3] * 0.5;
        rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods::ALT));
        rt.pointer_down(x, y);
        rt.frame(0.016);
        rt.pointer_move(x - 64., y);
        rt.frame(0.016);
        rt.pointer_up(x - 64., y);
        rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods::NONE));
        rt.frame(0.016);

        let slipped = rt.state.song.doc().tracks()[0].clips()[0].clone();
        assert!(
            slipped.source_offset() > clip.source_offset(),
            "the slip committed"
        );
        let during = marks(&rt.state.song, &slipped, Shape::new(), zoomed, false);
        assert_ne!(
            during, before,
            "the zoomed waveform follows the slipped window"
        );
        assert!(rt.state.song.ctl.undo()?);
        rt.frame(0.016);
        let reverted = rt.state.song.doc().tracks()[0].clips()[0].clone();
        let restored = marks(&rt.state.song, &reverted, Shape::new(), zoomed, false);
        assert_eq!(
            restored, before,
            "after one undo the zoomed waveform is exactly the original"
        );
        Ok(())
    }

    // Carbon break's second clip shifted left so it overlaps the first clip's
    // tail by 1920 ticks — an isolated partial overlap, the only geometry a
    // crossfade can ever attach to.
    fn arrangement_overlap_runtime(
        configure: impl FnOnce(&mut serde_json::Value),
    ) -> anyhow::Result<Runtime<Studio>> {
        let dir = std::env::temp_dir().join(format!("xfade-art-{}", rizz_core::ClipId::new()));
        std::fs::create_dir(&dir)?;
        let mut file: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../examples/afterglow/Afterglow.rizz.json"
        ))?;
        file["project"]["tracks"][0]["clips"][1]["start_ticks"] = serde_json::json!(5760);
        configure(&mut file);
        let path = dir.join("test.rizz.json");
        std::fs::write(&path, serde_json::to_vec(&file)?)?;
        for (wav, bytes) in [
            (
                "break.wav",
                &include_bytes!("../../../../examples/afterglow/break.wav")[..],
            ),
            (
                "sub.wav",
                &include_bytes!("../../../../examples/afterglow/sub.wav")[..],
            ),
            (
                "chords.wav",
                &include_bytes!("../../../../examples/afterglow/chords.wav")[..],
            ),
            (
                "glass.wav",
                &include_bytes!("../../../../examples/afterglow/glass.wav")[..],
            ),
        ] {
            std::fs::write(dir.join(wav), bytes)?;
        }
        let song = Score::load(&path, true)?;
        Ok(Runtime::new(
            Studio::new(song),
            |s: &Studio, _: &mut Cx<Studio>| {
                let p = Palette::new(s.style, 1100., 620., 1.);
                el().size(1100., 620.)
                    .child(p.arrangement(s, 1000., 620.).absolute(0., 0.))
            },
            (1100., 620.),
            Env::new(true, 1.),
        ))
    }

    fn overlap_clip_center(rt: &Runtime<Studio>, index: usize) -> (f32, f32) {
        let id = rt.state.song.doc().tracks()[0].clips()[index].id();
        let key = format!("clip-{id}");
        let element = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key.as_str()))
            .expect("overlap fixture clip is visible");
        (
            element.rect[0] + element.rect[2] * 0.5,
            element.rect[1] + element.rect[3] * 0.5,
        )
    }

    #[test]
    fn overlap_zone_and_menu_expose_length_and_pair_state() -> anyhow::Result<()> {
        let mut rt = arrangement_overlap_runtime(|_| {})?;
        rt.frame(0.);
        let clips = rt.state.song.doc().tracks()[0].clips();
        let (a, b) = (clips[0].id(), clips[1].id());
        let (overlap_key, xfade_key) = (format!("clip-overlap-{b}"), format!("clip-xfade-{b}"));
        assert!(
            rt.find(&overlap_key).is_some(),
            "an unpaired isolated overlap marks its zone"
        );
        assert!(
            rt.find(&xfade_key).is_none(),
            "no crossfade marker before pairing"
        );
        let (x, y) = overlap_clip_center(&rt, 1);
        right_click(&mut rt, x, y);
        let item = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("ctx-clip-crossfade"))
            .expect("clip menu carries the overlap crossfade entry");
        let label = item.label.clone().unwrap_or_default();
        assert!(
            label.contains("Crossfade overlap"),
            "unpaired state is named honestly: {label}"
        );
        assert!(
            label.contains("1920"),
            "the entry exposes the overlap length in ticks: {label}"
        );
        assert!(!item.disabled, "the pair can be created here");
        rt.click("ctx-clip-crossfade");
        rt.frame(0.016);
        rt.frame(0.016);
        let json = rt.state.song.doc().tracks()[0]
            .clip(b)
            .expect("clip b")
            .passthrough()
            .as_json()
            .unwrap_or("")
            .to_owned();
        assert!(
            json.contains(&a.to_string()),
            "the incoming clip now points at the outgoing clip: {json}"
        );
        assert!(
            rt.find(&xfade_key).is_some(),
            "the paired overlap is marked as a crossfade"
        );
        assert!(
            rt.find(&overlap_key).is_none(),
            "the unpaired marking is gone once paired"
        );
        let (x, y) = overlap_clip_center(&rt, 1);
        right_click(&mut rt, x, y);
        let item = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("ctx-clip-crossfade"))
            .expect("crossfade entry still present");
        let label = item.label.clone().unwrap_or_default();
        assert!(
            label.contains("Remove crossfade") && label.contains("1920"),
            "the paired state and length are exposed: {label}"
        );
        assert!(
            rt.state.song.ctl.undo()?,
            "exactly one undo reverses the pair"
        );
        rt.invalidate();
        rt.frame(0.016);
        assert!(
            rt.find(&overlap_key).is_some(),
            "undo returns the zone to its unpaired marking"
        );
        assert!(
            !rt.state.song.ctl.undo_stack().can_undo(),
            "the pair toggle is a single undo step"
        );
        Ok(())
    }

    #[test]
    fn locked_overlap_clip_is_never_rewritten_by_the_menu_action() -> anyhow::Result<()> {
        let mut rt = arrangement_overlap_runtime(|file| {
            file["project"]["tracks"][0]["clips"][1]["locked"] = serde_json::json!(true);
        })?;
        rt.frame(0.);
        let b = rt.state.song.doc().tracks()[0].clips()[1].id();
        let original = rt.state.song.doc().tracks()[0]
            .clip(b)
            .expect("clip b")
            .passthrough()
            .clone();
        let (x, y) = overlap_clip_center(&rt, 1);
        right_click(&mut rt, x, y);
        assert!(
            rt.find("ctx-clip-crossfade").is_some(),
            "the overlap entry is visible even when the pair is protected"
        );
        rt.click("ctx-clip-crossfade");
        rt.frame(0.016);
        assert_eq!(
            rt.state.song.doc().tracks()[0]
                .clip(b)
                .expect("clip b")
                .passthrough(),
            &original,
            "a locked clip's metadata is byte-identical after the refused action"
        );
        assert!(
            !rt.state.song.ctl.undo_stack().can_undo(),
            "the refusal commits nothing"
        );
        assert!(
            !rt.state.notice.is_empty(),
            "the refusal is explained to the user"
        );
        assert!(
            rt.find(&format!("clip-xfade-{b}")).is_none(),
            "no crossfade is ever drawn on a protected pair"
        );
        Ok(())
    }

    /// WI-BLUR-81: losing the OS window foreground dismisses the open clip
    /// context menu as a pure cancellation - no activation, no history, no
    /// focus movement - and no stale Enter/Space activation can reach the
    /// menu afterwards.
    #[test]
    fn clip_context_menu_dismisses_on_window_blur_without_side_effects() -> anyhow::Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let song = Score::load(&path, true)?;
        let mut rt = Runtime::new(
            Studio::new(song),
            crate::view,
            (1280., 720.),
            Env::new(true, 1.),
        );
        rt.frame(0.);
        let (x, y) = first_clip0_center(&rt);
        right_click(&mut rt, x, y);
        assert!(rt.find("ctx-menu-popup").is_some(), "clip menu opens");
        let clips = rt.state.song.doc().tracks()[rt.state.track].clips().len();
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        let focus_before: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| e.focused)
            .filter_map(|e| e.key)
            .collect();

        // The OS window loses the foreground: the menu closes silently.
        rt.window_focus(false);
        rt.frame(0.016);
        assert!(
            rt.find("ctx-menu-popup").is_none(),
            "OS blur dismisses the clip menu"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "blur dismissal writes no history"
        );
        assert_eq!(
            rt.state.song.doc().tracks()[rt.state.track].clips().len(),
            clips,
            "blur dismissal activates nothing"
        );
        let focus_after: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| e.focused)
            .filter_map(|e| e.key)
            .collect();
        // The menu owned keyboard focus while open, so its removal inherently
        // relocates focus. The no-theft contract: focus lands on the invoking
        // arrangement surface - a real element that exists - never dangling on
        // a destroyed menu item, never yanked to an unrelated control.
        assert_eq!(
            focus_after,
            vec!["arrangement".to_owned()],
            "blur dismissal leaves focus on the invoking surface, not dangling or stolen"
        );
        assert!(
            focus_before.iter().all(|k| k.starts_with("ctx-clip-")),
            "the menu owned focus while open ({focus_before:?}), so the successor move is inherent"
        );

        // The window returns: no stale keyboard activation reaches the menu.
        rt.window_focus(true);
        rt.frame(0.016);
        context_key(&mut rt, Key::Enter);
        context_key(&mut rt, Key::Text(" ".into()));
        rt.frame(0.016);
        assert!(
            rt.find("ctx-menu-popup").is_none(),
            "the menu stays closed after the window returns"
        );
        assert_eq!(
            rt.state.song.doc().tracks()[rt.state.track].clips().len(),
            clips,
            "no stale Enter or Space activation executes a menu action"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "no stale activation writes history"
        );
        Ok(())
    }

    #[test]
    fn clip_context_menu_opens_executes_duplicate_and_closes() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        let (x, y) = first_clip0_center(&rt);
        let clips = rt.state.song.doc().tracks()[rt.state.track].clips().len();
        right_click(&mut rt, x, y);
        assert!(rt.find("ctx-menu-popup").is_some(), "clip menu opens");
        for key in [
            "ctx-clip-cut",
            "ctx-clip-copy",
            "ctx-clip-duplicate",
            "ctx-clip-delete",
            "ctx-clip-split",
            "ctx-clip-consolidate",
            "ctx-clip-loop",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        let consolidate = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("ctx-clip-consolidate"))
            .expect("consolidate item exists");
        assert!(
            consolidate.disabled,
            "consolidate requires a multi-clip selection"
        );
        rt.click("ctx-clip-duplicate");
        rt.frame(0.016);
        assert!(
            rt.find("ctx-menu-popup").is_none(),
            "activation closes the menu"
        );
        assert_eq!(
            rt.state.song.doc().tracks()[rt.state.track].clips().len(),
            clips + 1,
            "duplicate uses the existing arrangement command"
        );
        Ok(())
    }

    #[test]
    fn clip_context_menu_preserves_a_multi_selection_on_member_clips() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        let ids = rt.state.song.doc().tracks()[0]
            .clips()
            .iter()
            .take(2)
            .map(|clip| clip.id())
            .collect::<std::collections::BTreeSet<_>>();
        assert!(ids.len() >= 2, "fixture needs two clips on the first track");
        rt.state.edit.group = ids.clone();
        let key = format!("clip-{}", ids.iter().next_back().expect("second clip"));
        let element = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key.as_str()))
            .expect("group member clip is visible");
        right_click(
            &mut rt,
            element.rect[0] + element.rect[2] * 0.5,
            element.rect[1] + element.rect[3] * 0.5,
        );
        assert!(rt.find("ctx-menu-popup").is_some());
        assert_eq!(
            rt.state.edit.group, ids,
            "right-clicking a member keeps the multi-selection intact"
        );
        let consolidate = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("ctx-clip-consolidate"))
            .expect("consolidate item exists");
        assert!(
            !consolidate.disabled,
            "multi-selection enables the existing consolidate command"
        );
        Ok(())
    }

    #[test]
    fn clip_context_menu_keyboard_wraps_and_enter_executes() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        let (x, y) = first_clip0_center(&rt);
        let clips = rt.state.song.doc().tracks()[rt.state.track].clips().len();
        right_click(&mut rt, x, y);
        assert!(rt.find("ctx-menu-popup").is_some());
        // The first enabled row is focused on open. Up wraps to the final trim
        // row; Down then steps forward through the wrap rather than stopping.
        context_key(&mut rt, Key::Up);
        context_key(&mut rt, Key::Down);
        assert!(
            rt.elements()
                .into_iter()
                .any(|element| element.key.as_deref() == Some("ctx-clip-cut") && element.focused),
            "wrapping keeps focus on a real menu item"
        );
        // Cut -> Copy -> Duplicate.
        context_key(&mut rt, Key::Down);
        context_key(&mut rt, Key::Down);
        context_key(&mut rt, Key::Enter);
        rt.frame(0.016);
        assert!(rt.find("ctx-menu-popup").is_none());
        assert_eq!(
            rt.state.song.doc().tracks()[rt.state.track].clips().len(),
            clips + 1,
            "Enter activates Duplicate"
        );
        Ok(())
    }

    #[test]
    fn clip_context_menu_escape_light_dismiss_and_right_drag_contract() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        let (x, y) = first_clip0_center(&rt);
        right_click(&mut rt, x, y);
        assert!(rt.find("ctx-menu-popup").is_some());
        context_key(&mut rt, Key::Escape);
        assert!(
            rt.find("ctx-menu-popup").is_none(),
            "Escape closes the menu"
        );

        right_click(&mut rt, x, y);
        assert!(rt.find("ctx-menu-popup").is_some());
        rt.pointer_down(960., 590.);
        rt.pointer_up(960., 590.);
        rt.frame(0.016);
        assert!(
            rt.find("ctx-menu-popup").is_none(),
            "an outside primary press light-dismisses the menu"
        );

        rt.secondary_down(x, y);
        rt.pointer_move(x + 18., y + 2.);
        rt.secondary_up(x + 18., y + 2.);
        rt.frame(0.016);
        assert!(
            rt.find("ctx-menu-popup").is_none(),
            "right-drag past the click slop suppresses the context menu"
        );

        // Edge grips are primary-button trim controls only. A secondary press
        // at the same few points still belongs to the clip's context menu,
        // while secondary travel suppresses it without starting a trim edit.
        let (key, _, _) = first_clip_center(&rt);
        let clip_rect = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key.as_str()))
            .expect("clip element")
            .rect;
        let edge_x = clip_rect[0] + 2.;
        let edge_y = clip_rect[1] + clip_rect[3] * 0.5;
        right_click(&mut rt, edge_x, edge_y);
        assert!(
            rt.find("ctx-menu-popup").is_some(),
            "secondary-clicking a trim grip opens the owning clip menu"
        );
        context_key(&mut rt, Key::Escape);
        let start = rt.state.song.doc().tracks()[0].clips()[0].start();
        rt.secondary_down(edge_x, edge_y);
        rt.pointer_move(edge_x + 24., edge_y);
        rt.secondary_up(edge_x + 24., edge_y);
        rt.frame(0.016);
        assert!(rt.find("ctx-menu-popup").is_none());
        assert!(rt.state.edit.trim_drag.is_none());
        assert_eq!(
            rt.state.song.doc().tracks()[0].clips()[0].start(),
            start,
            "secondary edge drags never trim"
        );
        Ok(())
    }

    #[test]
    fn track_context_menu_toggles_existing_track_state() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        // The first lane header occupies the arrangement sidebar beneath the ruler.
        right_click(&mut rt, 70., 58.);
        assert!(rt.find("ctx-menu-popup").is_some(), "track menu opens");
        for key in [
            "ctx-track-mute",
            "ctx-track-solo",
            "ctx-track-freeze",
            "ctx-track-bounce",
            "ctx-track-print",
            "ctx-track-lock",
            "ctx-track-properties",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        for key in ["ctx-track-mute", "ctx-track-solo", "ctx-track-lock"] {
            let element = rt
                .elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some(key))
                .expect("track check item exists");
            assert_eq!(element.role, "menuitemcheckbox");
        }
        let muted = rt.state.song.doc().tracks()[rt.state.track].mute();
        rt.click("ctx-track-mute");
        rt.frame(0.016);
        assert!(rt.find("ctx-menu-popup").is_none());
        assert_eq!(
            rt.state.song.doc().tracks()[rt.state.track].mute(),
            !muted,
            "Mute executes the existing track command"
        );
        right_click(&mut rt, 70., 58.);
        rt.click("ctx-track-properties");
        rt.frame(0.016);
        assert!(
            matches!(rt.state.page, crate::Page::Tracks),
            "the rename item opens the existing track-management surface"
        );
        Ok(())
    }

    #[test]
    fn empty_arrangement_paste_uses_the_clicked_tick() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        let (_, clip_x, clip_y) = first_clip_center(&rt);
        right_click(&mut rt, clip_x, clip_y);
        rt.click("ctx-clip-copy");
        rt.frame(0.016);
        assert!(rt.find("ctx-menu-popup").is_none());

        // Move the arrangement window beyond the fixture content so the click
        // is empty timeline on an existing lane rather than unused space.
        rt.state.left = 100_000.;
        rt.invalidate();
        rt.frame(0.016);
        let x = 500.;
        let y = 58.;
        right_click(&mut rt, x, y);
        assert!(rt.find("ctx-menu-popup").is_some());
        let paste = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("ctx-empty-paste"))
            .expect("paste item exists");
        assert!(!paste.disabled, "copying a clip enables paste-at-position");
        let (left, ppt, _) = rt.state.viewport.get();
        let sidebar = Palette::new(rt.state.style, 1100., 620., 1.).sidebar();
        let expected = (left + (x - sidebar) / ppt).round().max(0.) as i64;
        rt.click("ctx-empty-paste");
        rt.frame(0.016);
        assert!(rt.find("ctx-menu-popup").is_none());
        let pasted = rt.state.selected().expect("paste selects the new clip");
        assert_eq!(pasted.start().get(), expected);
        Ok(())
    }

    #[test]
    fn arrangement_context_menu_flips_and_clamps_inside_the_surface() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        // Bottom-right unused timeline space is the worst-case anchor: the menu
        // must flip up/left rather than escape the clipped arrangement surface.
        right_click(&mut rt, 970., 590.);
        assert!(rt.find("ctx-menu-popup").is_some());
        let arrangement = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("arrangement"))
            .expect("arrangement element exists");
        let popup = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("ctx-menu-popup"))
            .expect("context popup exists");
        assert!(
            popup.target[0] >= arrangement.rect[0] - 0.5
                && popup.target[1] >= arrangement.rect[1] - 0.5
                && popup.target[0] + popup.target[2]
                    <= arrangement.rect[0] + arrangement.rect[2] + 0.5
                && popup.target[1] + popup.target[3]
                    <= arrangement.rect[1] + arrangement.rect[3] + 0.5,
            "popup target {:?} must stay inside arrangement {:?}",
            popup.target,
            arrangement.rect
        );
        Ok(())
    }

    #[test]
    fn empty_arrangement_menu_marks_unavailable_paste_disabled() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        let arrangement = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("arrangement"))
            .expect("arrangement element exists");
        assert!(
            arrangement.rect[2] > 0. && arrangement.rect[3] > 0.,
            "the arrangement surface itself participates in hit-testing: {:?}",
            arrangement.rect
        );
        // Far below the four-track fixture is unused arrangement space.
        right_click(&mut rt, 520., 500.);
        assert!(rt.find("ctx-menu-popup").is_some(), "empty-area menu opens");
        let paste = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("ctx-empty-paste"))
            .expect("empty-area menu has paste");
        assert!(paste.disabled, "empty clipboard disables paste-at-position");
        assert!(rt.find("ctx-empty-insert-track").is_some());
        rt.click("ctx-empty-paste");
        rt.frame(0.016);
        assert!(
            rt.find("ctx-menu-popup").is_some(),
            "disabled items are visible but do not activate or close the menu"
        );
        context_key(&mut rt, Key::Escape);
        assert!(rt.find("ctx-menu-popup").is_none());

        let tracks = rt.state.song.doc().tracks().len();
        right_click(&mut rt, 520., 500.);
        rt.click("ctx-empty-insert-track");
        rt.frame(0.016);
        assert!(rt.find("ctx-menu-popup").is_none());
        assert_eq!(
            rt.state.song.doc().tracks().len(),
            tracks + 1,
            "Insert track executes the existing track command"
        );
        Ok(())
    }
    fn ctrl_key(rt: &mut Runtime<Studio>, k: Key) {
        let event = KeyEvent {
            key: k,
            mods: rune::Mods {
                ctrl: true,
                ..Default::default()
            },
        };
        rt.key(event.clone());
        rt.key_up(event);
        rt.frame(0.016);
    }

    /// The second Windows mapping: physical Ctrl reported together with cmd.
    fn ctrl_cmd_key(rt: &mut Runtime<Studio>, k: Key) {
        let event = KeyEvent {
            key: k,
            mods: rune::Mods {
                ctrl: true,
                cmd: true,
                ..Default::default()
            },
        };
        rt.key(event.clone());
        rt.key_up(event);
        rt.frame(0.016);
    }

    /// Every distinct edge position of the arrangement: clip starts and
    /// ends across every track, sorted and deduplicated - the deterministic
    /// tie-collapse the navigation promises.
    fn arrangement_edges(rt: &Runtime<Studio>) -> Vec<i64> {
        let mut edges: Vec<i64> = rt
            .state
            .song
            .doc()
            .tracks()
            .iter()
            .flat_map(|t| t.clips())
            .flat_map(|c| [c.start().get(), c.end().get()])
            .collect();
        edges.sort_unstable();
        edges.dedup();
        edges
    }

    /// WI-CURSOR-67: Ctrl+Right and Ctrl+Left walk the arrangement's clip
    /// edges exactly - strictly forward and backward, ties collapsed to one
    /// stop, clamped at the outermost edges.
    #[test]
    fn ctrl_arrows_walk_clip_edges_exactly() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.poll = Some(crate::poll);
        rt.frame(0.);
        // Stagger two clip ends through the controller so the walk has a
        // real edge list: the trims are setup, not part of the walk.
        let setup = rt.state.song.doc().tracks()[0].clips().len();
        if setup > 0 {
            let id0 = rt.state.song.doc().tracks()[0].clips()[0].id();
            let _ = rt
                .state
                .song
                .ctl
                .trim_clip(id0, rizz_core::edit::TrimEdge::End, -1920);
        }
        if rt.state.song.doc().tracks()[0].clips().len() > 1 {
            let id1 = rt.state.song.doc().tracks()[0].clips()[1].id();
            let _ = rt
                .state
                .song
                .ctl
                .trim_clip(id1, rizz_core::edit::TrimEdge::End, -960);
        }
        rt.frame(0.016);
        let edges = arrangement_edges(&rt);
        assert!(edges.len() > 3, "the fixture arrangement has real edges");
        rt.update(|_, tx| tx.focus("arrangement", true));
        rt.frame(0.016);
        // Start the playhead at zero and walk the whole edge list forward:
        // every stop is exactly the strictly-next edge, positions shared by
        // several clips collapsing to one stop, confirmed by the engine.
        rt.update(|s, _| s.seek(0));
        crate::journey::await_audio(&mut rt, |s| s.position == 0);
        for target in edges.iter().copied().filter(|e| *e > 0) {
            ctrl_key(&mut rt, rune::Key::Right);
            crate::journey::await_audio(&mut rt, |s| s.position == target);
            let (left, ppt, width) = rt.state.viewport.get();
            let span = width / ppt;
            let pos = rt.state.position as f32;
            assert!(
                pos >= left && pos < left + span,
                "the walked-to edge {target} is revealed inside the viewport"
            );
        }
        // The walk clamps at the last edge: extra presses change nothing.
        let last = *edges.last().expect("nonempty");
        for _ in 0..2 {
            ctrl_key(&mut rt, rune::Key::Right);
            rt.frame(0.05);
            assert_eq!(
                rt.state.position, last,
                "the forward walk clamps exactly at the last edge"
            );
        }
        // And backward: strictly-previous edges, clamped at the first.
        for target in edges.iter().rev().copied().filter(|e| *e < last) {
            ctrl_key(&mut rt, rune::Key::Left);
            crate::journey::await_audio(&mut rt, |s| s.position == target);
        }
        for _ in 0..2 {
            ctrl_key(&mut rt, rune::Key::Left);
            rt.frame(0.05);
            assert_eq!(
                rt.state.position, edges[0],
                "the backward walk clamps exactly at the first edge"
            );
        }
        // From a position strictly between two edges the walk lands on the
        // nearest edge in the pressed direction - never skipping past it.
        let low = edges[1];
        let high = edges[2];
        let mid = (low + high) / 2;
        assert!(low < mid && mid < high, "the fixture has a strict gap");
        rt.update(|s, _| s.seek(mid));
        crate::journey::await_audio(&mut rt, |s| s.position == mid);
        ctrl_key(&mut rt, rune::Key::Right);
        crate::journey::await_audio(&mut rt, |s| s.position == high);
        rt.update(|s, _| s.seek(mid));
        crate::journey::await_audio(&mut rt, |s| s.position == mid);
        ctrl_key(&mut rt, rune::Key::Left);
        crate::journey::await_audio(&mut rt, |s| s.position == low);
        Ok(())
    }

    #[test]
    /// WI-EDGEGUARD-100: both Windows Ctrl+arrow mappings walk the edges,
    /// a blocked seek stays put, held repeat keeps walking, nothing ever
    /// moves a clip or writes history - and plain arrows keep their
    // selection behavior. Seven real document edges witness the walk.
    #[test]
    fn ctrl_cmd_arrows_walk_seven_edges_without_mutation() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.poll = Some(crate::poll);
        rt.frame(0.);
        // Setup: chain four duplicates of the second clip so the document
        // carries exactly seven distinct edges - real placements written
        // through the controller, setup rather than part of the walk.
        let c1 = rt.state.song.doc().tracks()[0].clips()[1].id();
        let mut previous = c1;
        for _ in 0..4 {
            previous = rt.state.song.ctl.duplicate_clip(previous)?;
        }
        rt.frame(0.016);
        let edges = arrangement_edges(&rt);
        assert_eq!(
            edges,
            vec![0, 7680, 15360, 23040, 30720, 38400, 46080],
            "seven real document edges witness the walk"
        );
        rt.update(|_, tx| tx.focus("arrangement", true));
        rt.frame(0.016);
        rt.update(|s, _| s.seek(0));
        crate::journey::await_audio(&mut rt, |s| s.position == 0);
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        let placement_before: Vec<_> = rt
            .state
            .song
            .doc()
            .tracks()
            .iter()
            .flat_map(|t| t.clips().iter().map(|c| (c.id(), c.start().get())))
            .collect();
        // Walk forward alternating the two mappings: physical Ctrl alone,
        // then Ctrl reported together with cmd - the Windows pair. Every
        // stop is exactly the next edge for both.
        for (i, target) in edges.iter().copied().filter(|e| *e > 0).enumerate() {
            if i % 2 == 0 {
                ctrl_key(&mut rt, rune::Key::Right);
            } else {
                ctrl_cmd_key(&mut rt, rune::Key::Right);
            }
            crate::journey::await_audio(&mut rt, |s| s.position == target);
            assert_eq!(
                rt.state.position, target,
                "both mappings land on the next edge exactly"
            );
        }
        // Blocked seek: the playhead sits on the last edge - Ctrl+Right is
        // consumed but nothing moves, nothing writes.
        ctrl_key(&mut rt, rune::Key::Right);
        rt.frame(0.016);
        assert_eq!(
            rt.state.position, 46080,
            "a blocked seek leaves the playhead exactly put"
        );
        // Held repeat: key-down events without the release, as the OS
        // repeat delivers them, keep walking backward edge by edge.
        for target in [38400, 30720] {
            let event = KeyEvent {
                key: rune::Key::Left,
                mods: rune::Mods {
                    ctrl: true,
                    ..Default::default()
                },
            };
            rt.key(event);
            rt.frame(0.016);
            crate::journey::await_audio(&mut rt, |s| s.position == target);
        }
        assert_eq!(rt.state.position, 30720, "held repeat walks edge by edge");
        // The Edit page is the QA defect site: Ctrl+cmd+Right there must
        // never move a clip or write history - the seek still fires.
        rt.update(|s, _| s.page = crate::Page::Edit);
        rt.frame(0.016);
        ctrl_cmd_key(&mut rt, rune::Key::Right);
        crate::journey::await_audio(&mut rt, |s| s.position == 38400);
        let placement_after: Vec<_> = rt
            .state
            .song
            .doc()
            .tracks()
            .iter()
            .flat_map(|t| t.clips().iter().map(|c| (c.id(), c.start().get())))
            .collect();
        assert_eq!(placement_after, placement_before, "no clip moved an inch");
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "navigation is not an edit: undo depth unchanged"
        );
        // Plain arrows keep their selection behavior against the walk:
        // on the arrange page a plain Right moves the clip selection.
        rt.update(|s, _| {
            s.page = crate::Page::Arrange;
            s.track = 0;
            s.clip = 0;
        });
        rt.frame(0.016);
        let selection_before = (rt.state.track, rt.state.clip);
        key(&mut rt, rune::Key::Right);
        rt.frame(0.016);
        assert_ne!(
            (rt.state.track, rt.state.clip),
            selection_before,
            "plain arrows keep their selection behavior"
        );
        Ok(())
    }

    fn ctrl_arrows_never_move_clips() -> anyhow::Result<()> {
        let mut rt = arrangement_drag_runtime()?;
        rt.frame(0.);
        let placement = |rt: &Runtime<Studio>| {
            rt.state
                .song
                .doc()
                .tracks()
                .iter()
                .flat_map(|t| t.clips())
                .map(|c| (c.id(), c.start().get()))
                .collect::<Vec<_>>()
        };
        let before = placement(&rt);
        let undo_before = rt.state.song.ctl.undo_stack().undo_len();
        let selection_before = (rt.state.track, rt.state.clip);
        rt.update(|_, tx| tx.focus("arrangement", true));
        rt.frame(0.016);
        for _ in 0..12 {
            ctrl_key(&mut rt, rune::Key::Right);
            ctrl_key(&mut rt, rune::Key::Left);
        }
        assert_eq!(placement(&rt), before, "no clip moved an inch");
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before,
            "navigation is not an edit"
        );
        assert_eq!(
            (rt.state.track, rt.state.clip),
            selection_before,
            "the clip selection is untouched"
        );
        Ok(())
    }
}
