use super::{Palette, Studio};
use rizz_core::{ConstantTempoMap, Ticks, TimeMap};
use rizzdaw_rune::controller::export::{WavDepth, WavRange};
use rune::{El, Tx, el};
use std::{path::PathBuf, thread::JoinHandle};

#[derive(Default)]
pub struct State {
    job: Option<JoinHandle<anyhow::Result<PathBuf>>>,
    depth: WavDepth,
    region: usize,
    last: Option<PathBuf>,
}

impl State {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
}

fn start(s: &mut Studio) {
    if s.output.busy() {
        return;
    }
    let range = match s.output.region {
        1 => WavRange::Loop,
        2 => match s.selected() {
            Some(c) => WavRange::Ticks(c.start().get(), c.end().get()),
            None => {
                s.notice = "Select a clip to define the render range".into();
                return;
            }
        },
        _ => WavRange::Song,
    };
    if s.song.ctl.offline_inserts() > 0 || s.song.ctl.plugins_active() {
        s.notice = match s.song.ctl.export_wav_with(range, s.output.depth) {
            Ok(path) => {
                s.output.last = Some(path);
                "Rendered WAV with external inserts".into()
            }
            Err(e) => format!("Export failed: {e:#}"),
        };
        return;
    }
    match s.song.ctl.export_wav_async_with(range, s.output.depth) {
        Ok(job) => {
            s.output.job = Some(job);
            s.notice.clear();
        }
        Err(e) => s.notice = e.to_string(),
    }
}

pub fn poll(s: &mut Studio, tx: &mut Tx) -> bool {
    let Some(job) = s.output.job.as_ref() else {
        return false;
    };
    if !job.is_finished() {
        tx.wake_after(std::time::Duration::from_millis(100));
        return false;
    }
    let Some(job) = s.output.job.take() else {
        return false;
    };
    s.notice = match job.join() {
        Ok(Ok(path)) => {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            s.output.last = Some(path);
            format!("Rendered  {name}")
        }
        Ok(Err(e)) => format!("Export failed: {e:#}"),
        Err(_) => "Export worker failed".into(),
    };
    true
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let mut panel = el()
        .size(w, h)
        .fill(p.panel)
        .child(
            p.label("Stereo mixdown", 23., 700., p.accent)
                .absolute(32. * u, 26. * u),
        )
        .child(
            p.label(
                "Render the master with current edits. A new WAV is written next to your project.",
                14.,
                500.,
                p.dim,
            )
            .absolute(32. * u, 70. * u),
        );
    for (i, (key, title)) in [
        ("song", "Full song"),
        ("loop", "Loop range"),
        ("clip", "Clip range"),
    ]
    .into_iter()
    .enumerate()
    {
        panel = panel.child(
            p.control(
                &format!("range-{key}"),
                title,
                142.,
                s.output.region == i,
                move |s| s.output.region = i,
            )
            .absolute((32. + 150. * i as f32) * u, 116. * u),
        );
    }
    for (i, (depth, title)) in [
        (WavDepth::Float32, "32-bit float"),
        (WavDepth::Pcm24, "24-bit PCM"),
        (WavDepth::Pcm16, "16-bit PCM"),
    ]
    .into_iter()
    .enumerate()
    {
        panel = panel.child(
            p.control(
                &format!("depth-{i}"),
                title,
                142.,
                s.output.depth == depth,
                move |s| s.output.depth = depth,
            )
            .absolute((32. + 150. * i as f32) * u, 164. * u),
        );
    }
    let directory = s
        .song
        .ctl
        .source()
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .display();
    let doc = s.song.doc();
    let region = match s.output.region {
        1 => doc.loop_range(),
        2 => s.selected().map(|c| (c.start(), c.end())),
        _ => doc
            .tracks()
            .iter()
            .flat_map(|t| t.clips())
            .map(|c| c.end())
            .max()
            .map(|end| (Ticks(0), end)),
    };
    let rate = s.song.ctl.render_rate();
    let info = region
        .and_then(|(a, b)| {
            let map = ConstantTempoMap::new(doc.tempo(), rate).ok()?;
            let frames = map
                .ticks_to_samples(b)
                .get()
                .checked_sub(map.ticks_to_samples(a).get())?;
            let bytes = match s.output.depth {
                WavDepth::Float32 => 8.,
                WavDepth::Pcm24 => 6.,
                WavDepth::Pcm16 => 4.,
            };
            Some(format!(
                "{:.3} s      /      {:.2} MiB PCM",
                frames as f64 / f64::from(rate),
                frames as f64 * bytes / 1048576.
            ))
        })
        .unwrap_or_else(|| "No range — choose a valid selection".to_string());
    panel = panel
        .child(
            p.label("OUTPUT", 11., 700., p.dim)
                .absolute(552. * u, 92. * u),
        )
        .child(
            p.label(format!("{rate} Hz     /     Stereo"), 16., 650., p.accent)
                .absolute(552. * u, 119. * u),
        )
        .child(p.label(info, 14., 600., p.dim).absolute(552. * u, 166. * u));
    panel = panel
        .child(
            p.label(format!("Folder    /    {directory}"), 13., 500., p.dim)
                .absolute(32. * u, 218. * u),
        )
        .child(
            p.control(
                "render",
                if s.output.busy() {
                    "Rendering…"
                } else {
                    "Render WAV"
                },
                142.,
                true,
                start,
            )
            .absolute(32. * u, 264. * u),
        );
    if let Some(last) = &s.output.last {
        let path = last.clone();
        panel = panel.child(
            p.control("reveal-export", "Show last WAV", 142., false, |_| {})
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if let Err(e) = tx.reveal_path(path.clone()) {
                        s.notice = format!("Show WAV: {e}");
                    }
                })
                .absolute(182. * u, 264. * u),
        );
    }
    panel
}
