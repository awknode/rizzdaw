use super::{Palette, Studio};
use rizz_core::{ConstantTempoMap, TimeMap};
use rizzdaw_rune::controller::export::{WavDepth, WavRange};
use rune::{El, FileDialogOptions, Tx, el};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    thread::JoinHandle,
};

#[derive(Default)]
pub struct State {
    job: Option<JoinHandle<anyhow::Result<PathBuf>>>,
    choosing: bool,
    stems: bool,
    depth: WavDepth,
    region: usize,
    last: Option<PathBuf>,
}

impl State {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
}

fn range(s: &Studio) -> Option<WavRange> {
    Some(match s.output.region {
        1 => WavRange::Loop,
        2 => {
            let clip = s.selected()?;
            WavRange::Ticks(clip.start().get(), clip.end().get())
        }
        _ => WavRange::Song,
    })
}

fn ready(s: &mut Studio) -> bool {
    if s.output.busy() || s.output.choosing || s.prompt.is_some() {
        return false;
    }
    if s.record.active() {
        s.notice = "Commit or cancel the current take first".into();
        return false;
    }
    if s.automation.active() || s.song.ctl.undo_stack().in_gesture() || super::forge::pending(s) {
        s.notice = "Finish the current edit before rendering".into();
        return false;
    }
    true
}

fn choose(s: &mut Studio, tx: &mut Tx, stems: bool) {
    if !ready(s) {
        return;
    }
    let Some(requested) = range(s) else {
        s.notice = "Select a clip to define the render range".into();
        return;
    };
    if let Err(e) = requested.bounds(s.song.doc()) {
        s.notice = format!("Export: {e}");
        return;
    }
    if stems && (s.song.ctl.offline_inserts() > 0 || s.song.ctl.plugins_active()) {
        s.notice = "Bounce stems requires native devices only · remove external slots first".into();
        return;
    }
    let depth = s.output.depth;
    super::link::before_chooser(s);
    let session = s.session_id;
    let doc = Arc::downgrade(s.song.doc());
    let rate = s.song.ctl.render_rate();
    let selection = (s.track, s.clip);
    let options = FileDialogOptions {
        directory: s.song.ctl.source().parent().map(PathBuf::from),
        ..Default::default()
    };
    s.output.choosing = true;
    s.output.stems = stems;
    let reply = move |s: &mut Studio, answer: rune::FileDialogResult, _: &mut Tx| {
        if session != s.session_id || !s.output.choosing || stems != s.output.stems {
            return;
        }
        s.output.choosing = false;
        if s.prompt.is_some() {
            return;
        }
        let path = match answer {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(e) => {
                s.notice = format!("Export: {e}");
                return;
            }
        };
        if !ready(s) {
            return;
        }
        // A native dialog can outlive edits and selection changes. Never
        // silently render a different mix than the preview at the click.
        if !doc.ptr_eq(&Arc::downgrade(s.song.doc()))
            || rate != s.song.ctl.render_rate()
            || depth != s.output.depth
            || range(s) != Some(requested)
            || (matches!(requested, WavRange::Ticks(..)) && selection != (s.track, s.clip))
        {
            s.notice = "Mix or range changed · retry WAV export".into();
            return;
        }
        start(s, &path, requested, depth);
    };
    if stems {
        tx.open_folder(
            FileDialogOptions {
                title: "Bounce stems into a new subfolder here".into(),
                ..options
            },
            reply,
        );
    } else {
        tx.save_file(
            FileDialogOptions {
                title: "Render WAV to a new file".into(),
                file_name: Some("Rune Mix.wav".into()),
                ..options
            }
            .filter("WAV audio", &["wav"]),
            reply,
        );
    }
}

fn start(s: &mut Studio, path: &Path, range: WavRange, depth: WavDepth) {
    if !s.output.stems && (s.song.ctl.offline_inserts() > 0 || s.song.ctl.plugins_active()) {
        s.notice = match s.song.ctl.export_wav_to(path, range, depth) {
            Ok(path) => {
                s.output.last = Some(path);
                "Rendered WAV with external inserts".into()
            }
            Err(e) => format!("Export failed: {e:#}"),
        };
        return;
    }
    let job = if s.output.stems {
        s.song.ctl.export_stems_async_to(path, range, depth)
    } else {
        s.song.ctl.export_wav_async_to(path, range, depth)
    };
    match job {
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
            p.label("Stereo mix & stems", 23., 700., p.accent)
                .absolute(32. * u, 26. * u),
        )
        .child(
            p.label(
                "Render the master to one WAV, or bounce each source track with clips into a new folder.",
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
    let doc = s.song.doc();
    let region = range(s).and_then(|r| r.bounds(doc).ok());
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
                "{:.3} s      /      {:.2} MiB per WAV",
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
            p.label(
                s.output.last.as_ref().map_or_else(
                    || "Existing files are never overwritten.".into(),
                    |path| format!("Last export    /    {}", path.display()),
                ),
                13.,
                500.,
                p.dim,
            )
            .absolute(32. * u, 218. * u),
        )
        .child(
            p.control(
                "render",
                if !s.output.stems && s.output.busy() {
                    "Rendering…"
                } else if !s.output.stems && s.output.choosing {
                    "Choose file…"
                } else {
                    "Render WAV"
                },
                142.,
                true,
                |_| {},
            )
            .on_press(|s: &mut Studio, tx: &mut Tx| choose(s, tx, false))
            .absolute(32. * u, 264. * u),
        )
        .child(
            p.control(
                "bounce-stems",
                if s.output.stems && s.output.busy() {
                    "Bouncing…"
                } else if s.output.stems && s.output.choosing {
                    "Choose folder…"
                } else {
                    "Bounce stems"
                },
                142.,
                true,
                |_| {},
            )
            .on_press(|s: &mut Studio, tx: &mut Tx| choose(s, tx, true))
            .absolute(182. * u, 264. * u),
        )
        .child(
            p.label(
                "Stems · Native devices only. Post-fader with pan, ducking and mute/solo routing.",
                13.,
                500.,
                p.dim,
            )
            .absolute(32. * u, 320. * u),
        )
        .child(
            p.label(
                "Aligned to the master clock, before groups, returns and master effects.",
                13.,
                500.,
                p.dim,
            )
            .absolute(32. * u, 342. * u),
        );
    if let Some(last) = &s.output.last {
        let path = last.clone();
        panel = panel.child(
            p.control("reveal-export", "Show last export", 142., false, |_| {})
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if let Err(e) = tx.reveal_path(path.clone()) {
                        s.notice = format!("Show export: {e}");
                    }
                })
                .absolute(332. * u, 264. * u),
        );
    }
    panel
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Page, Score};
    use rune::{Env, Runtime};

    fn runtime() -> anyhow::Result<Runtime<Studio>> {
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let mut studio = Studio::new(Score::load(&source, true)?);
        studio.switch(Page::Output);
        let mut rt = Runtime::new(studio, crate::view, (1280., 720.), Env::new(true, 1.));
        rt.frame(0.);
        Ok(rt)
    }

    #[test]
    fn cancel_and_stale_replies_do_not_start_or_retarget_a_mix() -> anyhow::Result<()> {
        let mut rt = runtime()?;
        let doc = rt.state.song.doc().clone();
        let source = rt.state.song.ctl.source().to_owned();
        let last = source.with_file_name("break.wav");
        rt.state.output.last = Some(last.clone());
        rt.click("range-clip");
        rt.click("depth-2");
        rt.click("render");
        assert!(rt.state.output.choosing);
        let (_, options) = rt.file_dialog().expect("WAV save dialog");
        assert_eq!(options.directory.as_deref(), source.parent());
        assert_eq!(options.file_name.as_deref(), Some("Rune Mix.wav"));
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.016);
        assert!(!rt.state.output.choosing && !rt.state.output.busy());
        assert!(Arc::ptr_eq(rt.state.song.doc(), &doc));
        assert_eq!(rt.state.song.ctl.source(), source);
        assert_eq!(rt.state.output.depth, WavDepth::Pcm16);
        assert_eq!(range(&rt.state), Some(WavRange::Ticks(7680, 15360)));

        let target =
            std::env::temp_dir().join(format!("stale-{}.wav", rizz_core::ProjectId::new()));
        rt.click("render");
        rt.state.clip = 0;
        rt.resolve_file_dialog(Some(target.clone())).unwrap();
        rt.frame(0.016);
        assert!(!rt.state.output.busy());
        rt.click("render");
        rt.state.song.ctl.set_pan(doc.tracks()[0].id(), -1.)?;
        rt.resolve_file_dialog(Some(target.clone())).unwrap();
        rt.frame(0.016);
        assert!(!rt.state.output.busy());
        assert_eq!(rt.state.output.last, Some(last));

        rt.click("render");
        rt.state = Studio::new(Score::load(&source, true)?);
        rt.state.notice = "New session".into();
        rt.resolve_file_dialog(Some(target.clone())).unwrap();
        rt.frame(0.016);
        assert!(!rt.state.output.busy());
        assert_eq!(rt.state.notice, "New session");
        assert!(!target.exists());
        Ok(())
    }

    #[test]
    fn chosen_loop_mix_uses_the_preview_and_preserves_project_identity() -> anyhow::Result<()> {
        let mut rt = runtime()?;
        rt.state.song.ctl.set_loop(Some((240, 480)), true)?;
        let doc = rt.state.song.doc().clone();
        let source = rt.state.song.ctl.source().to_owned();
        let name = std::env::temp_dir().join(format!("Chosen mix {}", rizz_core::ProjectId::new()));
        rt.click("range-loop");
        rt.click("depth-1");
        rt.click("render");
        rt.resolve_file_dialog(Some(name.clone())).unwrap();
        rt.frame(0.016);
        let job = rt.state.output.job.take().expect("WAV worker");
        let path = job.join().expect("worker panicked")?;
        assert_eq!(path, name.with_extension("wav"));
        let wav = hound::WavReader::open(&path)?;
        assert_eq!(wav.duration(), 6_000);
        assert_eq!(wav.spec().bits_per_sample, 24);
        drop(wav);
        std::fs::remove_file(path)?;
        assert!(Arc::ptr_eq(rt.state.song.doc(), &doc));
        assert_eq!(rt.state.song.ctl.source(), source);
        assert!(rt.state.song.ctl.undo_stack().is_dirty());
        Ok(())
    }

    #[test]
    fn stem_folder_chooser_guards_stale_replies_and_uses_the_preview() -> anyhow::Result<()> {
        let mut rt = runtime()?;
        rt.state.song.ctl.set_loop(Some((240, 480)), true)?;
        let doc = rt.state.song.doc().clone();
        let parent =
            std::env::temp_dir().join(format!("stem-test-{}", rizz_core::ProjectId::new()));
        std::fs::create_dir(&parent)?;
        rt.click("range-loop");
        rt.click("bounce-stems");
        let (kind, options) = rt.file_dialog().expect("stem folder chooser");
        assert_eq!(kind, rune::FileDialogKind::Folder);
        assert_eq!(
            options.directory.as_deref(),
            rt.state.song.ctl.source().parent()
        );
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.016);
        assert!(!rt.state.output.busy() && !rt.state.output.choosing);

        rt.click("bounce-stems");
        rt.state.output.depth = WavDepth::Pcm16;
        rt.resolve_file_dialog(Some(parent.clone())).unwrap();
        rt.frame(0.016);
        assert!(!rt.state.output.busy());
        assert_eq!(std::fs::read_dir(&parent)?.count(), 0);

        rt.click("bounce-stems");
        rt.resolve_file_dialog(Some(parent.clone())).unwrap();
        rt.frame(0.016);
        let job = rt.state.output.job.take().expect("stem worker");
        let set = job.join().expect("worker panicked")?;
        assert_eq!(set.parent(), Some(parent.as_path()));
        assert_eq!(std::fs::read_dir(&parent)?.count(), 1);
        assert_eq!(std::fs::read_dir(&set)?.count(), 4);
        for entry in std::fs::read_dir(&set)? {
            let wav = hound::WavReader::open(entry?.path())?;
            assert_eq!(wav.duration(), 6_000);
            assert_eq!(wav.spec().bits_per_sample, 16);
            assert_eq!(wav.spec().channels, 2);
        }
        std::fs::remove_dir_all(&parent)?;
        assert!(Arc::ptr_eq(rt.state.song.doc(), &doc));
        Ok(())
    }
}
