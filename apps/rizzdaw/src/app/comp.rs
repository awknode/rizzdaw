//! Dry take audition uses cached native audio, independently of project edits.
use super::*;
use crate::capture::Audition;
use rizz_core::{ClipId, Ticks};

#[derive(Default)]
pub(super) struct Preview {
    player: Audition,
    playing: Option<ClipId>,
}

impl Preview {
    pub fn toggle(&mut self, s: &Session, id: ClipId, at: i64) -> Result<(), String> {
        self.player.stop();
        if self.playing.take() == Some(id)
            && let Some((track, index)) = s.doc().find_clip(id)
            && at == s.doc().tracks[track].clips[index].start
        {
            return Ok(());
        }
        if s.audio.null {
            return Err("Take preview muted on null audio".into());
        }
        let (frames, rate) = slice(s, id, at)?;
        self.player.play(frames, rate, false)?;
        self.playing = Some(id);
        Ok(())
    }

    pub fn poll(&mut self, ctx: &egui::Context, s: &Session, visible: bool) -> Option<ClipId> {
        self.player.poll();
        let id = self.playing?;
        if !visible || s.audio.null || s.doc().find_clip(id).is_none() {
            self.player.stop();
            self.playing = None;
        } else if self.player.position().is_none() {
            self.playing = None;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
        self.playing
    }
}

fn slice(s: &Session, id: ClipId, at: i64) -> Result<(Vec<[f32; 2]>, u32), String> {
    let (track, index) = s.doc().find_clip(id).ok_or("Take unavailable")?;
    let c = &s.doc().tracks[track].clips[index];
    let pcm = s
        .audio
        .cache
        .native(c.media_id)
        .ok_or("Take audio not loaded")?;
    let rate = pcm.sample_rate();
    let map = ConstantTempoMap::new(s.document().tempo(), rate).map_err(|e| e.to_string())?;
    let frame = |tick| {
        c.source_offset
            .saturating_add(map.ticks_to_samples(Ticks(tick - c.start)).get()) as usize
    };
    let start = frame(at.clamp(c.start, c.end()));
    // Bound preview memory even for unusually long recordings. Click farther
    // along a waveform to hear a different passage.
    let end = frame(c.end())
        .min(pcm.frames())
        .min(start.saturating_add(30 * rate.min(192000) as usize));
    if end <= start {
        return Err("No audio at this position".into());
    }
    let l = pcm.channel(0);
    let r = if pcm.num_channels() > 1 {
        pcm.channel(1)
    } else {
        l
    };
    let frames = (start..end).map(|i| [0.5 * l[i], 0.5 * r[i]]).collect();
    Ok((frames, rate))
}

#[cfg(test)]
#[test]
fn comp_persists_sources_and_auditions_at_native_rate() {
    use rizz_ui::model::comp::Edit;
    use std::time::Duration;
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = Session::new(&AppOptions {
        null_audio: true,
        paths: Some(AppPaths::under(dir.path())),
        ..Default::default()
    })
    .unwrap();
    for i in 0..3 {
        let path = dir.path().join(format!("pass{i}.wav"));
        let mut pcm = vec![[0.5, -0.25]; 44100];
        pcm[..11025].fill([0.0; 2]);
        pcm[11026..].fill([i as f32 * 0.25; 2]);
        crate::studio::write_print(&path, &pcm, 44100).unwrap();
        s.apply(ModelAction::ImportFiles {
            paths: vec![path],
            track: s.document().tracks().first().map(|t| t.id()),
            at_ticks: 960,
        })
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while s.media.pending() > 0 {
            s.tick().unwrap();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let original = s.document().clone();
    let sources = original.tracks()[0].clips();
    assert_eq!(sources.len(), 3);
    let (frames, rate) = slice(&s, sources[0].id(), 1440).unwrap();
    assert_eq!(rate, 44100);
    assert_eq!(frames[0], [0.25, -0.125]);
    assert_eq!(frames.len(), 33075);
    assert!(std::sync::Arc::ptr_eq(&original, s.document()));
    let edit = |take: usize, range| {
        ModelAction::Comp(Edit {
            take: sources[take].id(),
            range,
        })
    };
    s.apply(edit(0, Some(960..2880))).unwrap();
    s.apply(edit(1, Some(1440..1920))).unwrap();
    let path = dir.path().join("comp.rizz");
    s.save_as(&path).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while s.is_saving() {
        s.tick().unwrap();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    s.open(&path).unwrap();
    assert_eq!(s.doc().tracks[0].comps.len(), 1);
    let clips = s.document().tracks()[0].clips();
    assert_eq!(&clips[..3], sources);
    let regions = clips[3..]
        .iter()
        .map(|c| {
            (
                c.start().get(),
                c.length().get(),
                c.source_offset().get(),
                c.media(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        regions,
        [
            (960, 480, 0, sources[0].media()),
            (1440, 480, 11025, sources[1].media()),
            (1920, 960, 22050, sources[0].media()),
        ]
    );
    s.apply(edit(0, Some(1440..1920))).unwrap();
    assert_eq!(s.document().tracks()[0].clips().len(), 4);
    s.apply(edit(2, None)).unwrap();
    assert_eq!(s.document().tracks()[0].clips(), sources);
    s.apply(ModelAction::Undo).unwrap();
    assert_eq!(s.document().tracks()[0].clips().len(), 4);
    s.apply(ModelAction::Redo).unwrap();
    assert_eq!(s.document().tracks()[0].clips(), sources);
}
