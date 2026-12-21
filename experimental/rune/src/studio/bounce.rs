//! A compact source timeline and an explicit destination for each print.
use super::{Palette, Studio};
use rizz_core::{ClipId, TrackId};
use rune::{El, Shape, canvas, el};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Target {
    #[default]
    Copy,
    Replace,
    Join,
}

#[derive(Default)]
pub struct State {
    target: Target,
}

fn selection(s: &Studio) -> Vec<ClipId> {
    let mut ids = s.edit.group.clone();
    if let Some(c) = s.selected() {
        ids.insert(c.id());
    }
    ids.into_iter().collect()
}

pub fn consolidate(s: &mut Studio) {
    if let Some(track) = s.song.doc().tracks().get(s.track).map(|t| t.id()) {
        s.bounce.target = Target::Join;
        let ids = selection(s);
        render(s, track, Target::Join, &ids);
    }
}

fn render(s: &mut Studio, track: TrackId, target: Target, ids: &[ClipId]) {
    if s.song
        .doc()
        .tracks()
        .get(s.track)
        .is_none_or(|t| t.id() != track)
        || s.bounce.target != target
        || selection(s) != ids
    {
        s.notice = "Selection changed · review the source".into();
        return;
    }
    let mut result = None;
    s.run(|ctl| {
        result = Some(match target {
            Target::Copy => ctl.print_track(track)?,
            Target::Replace => ctl.bounce_in_place(track)?,
            Target::Join => ctl.consolidate_clips(track, ids)?,
        });
        Ok(())
    });
    if let Some(id) = result
        && let Some((lane, index)) = s
            .song
            .doc()
            .tracks()
            .iter()
            .enumerate()
            .find_map(|(i, t)| t.clips().iter().position(|c| c.id() == id).map(|j| (i, j)))
    {
        s.select_clip(lane, index);
        s.first = s
            .first
            .min(lane)
            .max((lane + 1).saturating_sub(s.visible_rows.get()));
        s.notice = match target {
            Target::Copy => "Print selected · unmute to audition the copy",
            Target::Replace => "Bounced · inserts bypassed · Undo restores the source",
            Target::Join => "Consolidated to audio · Undo restores the clips",
        }
        .into();
    }
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let width = w / u;
    let mut panel = el().key("bounce").size(w, h).fill(p.panel).child(
        p.label("Bounce & print", 22., 700., p.accent)
            .absolute(26. * u, 18. * u),
    );
    let tracks = s.song.doc().tracks();
    let Some(t) = tracks.get(s.track) else {
        return panel.child(
            p.label("Choose a source track in Arrange.", 14., 600., p.dim)
                .absolute(26. * u, 80. * u),
        );
    };
    let id = t.id();
    let name: String = t.name().chars().take(26).collect();
    let ids = selection(s);
    let target = s.bounce.target;
    let join = target == Target::Join;
    let end = t
        .clips()
        .iter()
        .map(|c| c.end().get())
        .max()
        .unwrap_or(0)
        .max(1);
    let enabled = t.devices().iter().filter(|d| d.enabled()).count();
    let mut lane = Shape::new();
    let span = width - 80.;
    for clip in t.clips() {
        let x = span * clip.start().get() as f32 / end as f32;
        let len = span * clip.length().get() as f32 / end as f32;
        let lit = !join || ids.binary_search(&clip.id()).is_ok();
        lane = lane.rounded_rect(
            [x, 0., (len - 2.).max(1.), 24.],
            2.,
            if lit { p.accent } else { p.dim },
        );
    }
    let info = format!(
        "{} clips     /     {enabled} active inserts     /     {} Hz     /     Stereo float",
        t.clips().len(),
        s.song.ctl.render_rate()
    );
    panel = panel
        .child(
            p.label(info, 13., 550., p.dim)
                .absolute(w - 430. * u, 25. * u),
        )
        .child(
            el().size(w - 52. * u, 98. * u)
                .absolute(26. * u, 65. * u)
                .fill(p.bg)
                .child(
                    p.label(format!("{:02}    {name}", s.track + 1), 16., 650., p.accent)
                        .absolute(14. * u, 12. * u),
                )
                .child(
                    p.label(
                        if join {
                            format!("{} selected", ids.len())
                        } else {
                            "Entire track".into()
                        },
                        13.,
                        600.,
                        p.dim,
                    )
                    .absolute(365. * u, 15. * u),
                )
                .child(
                    canvas(lane.view_box(span, 24.))
                        .size(span * u, 24. * u)
                        .absolute(14. * u, 56. * u),
                ),
        );
    for (i, (key, title)) in [
        ("previous", "Previous track"),
        ("next", "Next track"),
        ("all", "Select all clips"),
    ]
    .into_iter()
    .enumerate()
    {
        panel = panel.child(
            p.control(&format!("bounce-{key}"), title, 122., false, move |s| {
                let tracks = s.song.doc().tracks();
                if let Some(t) = tracks.get(s.track) {
                    match i {
                        0 => s.select_track(s.track.saturating_sub(1)),
                        1 => s.select_track((s.track + 1).min(tracks.len() - 1)),
                        _ => {
                            s.edit.group = t.clips().iter().map(|c| c.id()).collect();
                            s.bounce.target = Target::Join;
                        }
                    }
                }
            })
            .absolute(w - (422. - 130. * i as f32) * u, 76. * u),
        );
    }
    let col = (width - 52.) / 3.;
    for (i, (mode, title, source, destination)) in [
        (
            Target::Copy,
            "Print track",
            "Clips + inserts, before the fader",
            "Add a muted copy. Keep the original.",
        ),
        (
            Target::Replace,
            "Bounce in place",
            "Clips + inserts, before the fader",
            "Replace all clips and bypass inserts.",
        ),
        (
            Target::Join,
            "Consolidate",
            "Selected clips, including gaps and fades",
            "Replace with audio. Keep inserts live.",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let x = (26. + col * i as f32) * u;
        panel = panel
            .child(
                p.control(
                    &format!("bounce-mode-{i}"),
                    title,
                    col - 12.,
                    mode == target,
                    move |s| s.bounce.target = mode,
                )
                .absolute(x, 190. * u),
            )
            .child(p.label(source, 13., 600., p.dim).absolute(x, 232. * u))
            .child(p.label(destination, 13., 500., p.dim).absolute(x, 254. * u));
    }
    let (action, hint) = match target {
        Target::Copy => (
            "Print to new track",
            "The print runs from song start to the last clip. Sends and master effects stay out of the WAV.",
        ),
        Target::Replace => (
            "Bounce entire track",
            "From song start to the last clip. Use Undo before closing to restore your original clips.",
        ),
        Target::Join => (
            "Consolidate clips",
            "Select two or more clips on one track in Arrange, or choose Select all clips above.",
        ),
    };
    panel.child(p.control("bounce-render",action,196.,true,move |s| render(s,id,target,&ids)).absolute(26.*u,312.*u))
        .child(p.label(hint,13.,550.,p.dim).absolute(242.*u,317.*u))
        .child(p.label("Each render creates a new 32-bit WAV beside the project. Undo keeps the file for redo.",13.,500.,p.dim).absolute(26.*u,368.*u))
}
