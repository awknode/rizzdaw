//! Read-only projection of the arrangement clock into the active editor.
use super::{Session, Studio, Tab, pattern};
use rizz_core::{Clip, ConstantTempoMap, MediaRef, Samples, Ticks, TimeMap, time::TICKS_PER_BAR};
use rizz_ui::model::{EngineStatusSnapshot, UiModel};

impl Studio {
    pub(super) fn song_head(&mut self, session: &Session) -> Option<u32> {
        self.song_head_at(session, session.engine())
    }

    fn song_head_at(&mut self, session: &Session, engine: EngineStatusSnapshot) -> Option<u32> {
        if !engine.playing || self.epoch != Some(session.studio_epoch()) {
            return None;
        }
        let doc = session.document();
        let tab = self.tab?;
        let clip = match tab {
            Tab::Midi if !self.sampled && !self.midi.recording() && self.timeline.is_none() => {
                let source = self.source.as_ref()?;
                if session.selection().clips != [source.0.id()]
                    || self.follow.roll_changed(source, &self.midi)
                {
                    return None;
                }
                // Use the latest move/trim, but reject a replaced recipe or backing.
                source.current(doc).ok()?.1
            }
            Tab::Drums | Tab::Sampler => {
                let clip = pattern::selected(session)?;
                if !self.clean_follow_matches(session, clip)
                    || session.media.missing.contains(&clip.media())
                    || (tab == Tab::Sampler && self.sampler.source_path().is_none())
                {
                    return None;
                }
                clip.as_ref()
            }
            _ => return None,
        };
        let map = ConstantTempoMap::new(doc.tempo(), engine.sample_rate).ok()?;
        let tick = project(
            tab,
            clip,
            doc.media().get(&clip.media())?,
            &map,
            engine.position_samples,
            self.midi.length_ticks(),
        )?;
        if tab == Tab::Drums {
            tick.checked_mul(self.drums.rack.bars())
        } else {
            Some(tick)
        }
    }
}

fn project(
    tab: Tab,
    clip: &Clip,
    media: &MediaRef,
    map: &ConstantTempoMap,
    frame: i64,
    roll_ticks: u32,
) -> Option<u32> {
    // Compare absolute frame boundaries before rounding to ticks. In particular,
    // the last frame before a split still belongs to the left clip.
    let start = map.ticks_to_samples(clip.start()).get();
    let end = map.ticks_to_samples(clip.end()).get();
    if !(start..end).contains(&frame) {
        return None;
    }
    let elapsed = frame.checked_sub(start)?;
    let rate = i128::from(map.sample_rate());
    let native = i128::from(media.native_rate());
    let offset = i128::from(clip.source_offset().get()) * rate;
    if tab == Tab::Midi {
        // Live synth timing follows the project tempo. Only the trim is in
        // native frames; the fixed backing WAV may have a different duration.
        let trim = i64::try_from((offset + native / 2).checked_div(native)?).ok()?;
        let source = Samples(trim.checked_add(elapsed)?);
        if source >= map.ticks_to_samples(Ticks(roll_ticks.into())) {
            return None;
        }
        let tick = map.samples_to_ticks(source).get();
        return Some(u32::try_from(tick).ok()?.min(roll_ticks.checked_sub(1)?));
    }

    // Keep fractional native frames until after normalization. A slower song
    // can extend the clip past the printed audio; never wrap its silent tail.
    let source = offset + i128::from(elapsed) * native;
    let length = i128::from(media.length_frames()) * rate;
    if !(0..length).contains(&source) {
        return None;
    }
    match tab {
        Tab::Drums => u32::try_from(source * i128::from(TICKS_PER_BAR) / length).ok(),
        // The sampler already installed the trim as its first slice edge.
        Tab::Sampler => u32::try_from(map.samples_to_ticks(Samples(elapsed)).get()).ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::{
        ClipId, MediaId, Passthrough, Rgb, TempoBpm, TrackId, document::Blake3Hex,
        edit::EditCommand,
    };
    use rizz_ui::model::{ModelAction, Selection};

    fn trimmed() -> (Clip, MediaRef) {
        let media = MediaRef::new(
            MediaId::new(),
            "beat.wav",
            Blake3Hex::new("ab".repeat(32)).unwrap(),
            2,
            44_100,
            88_200,
        )
        .unwrap();
        let clip = Clip::new(ClipId::new(), media.id(), Ticks(960), Ticks(2880))
            .unwrap()
            .with_source_offset(Samples(22_050))
            .unwrap();
        (clip, media)
    }

    #[test]
    fn half_open_boundaries_and_trim_across_rates() {
        let (clip, media) = trimmed();
        let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), 48_000).unwrap();
        let at = |tab, frame| project(tab, &clip, &media, &map, frame, 3840);
        for tab in [Tab::Midi, Tab::Sampler, Tab::Drums] {
            assert_eq!(at(tab, 23_999), None);
            assert_eq!(at(tab, 96_000), None);
        }
        assert_eq!(at(Tab::Midi, 24_000), Some(960));
        assert_eq!(at(Tab::Midi, 95_999), Some(3839));
        assert_eq!(at(Tab::Drums, 95_999), Some(3839));
        assert_eq!(at(Tab::Sampler, 24_000), Some(0));
        assert_eq!(at(Tab::Sampler, 48_000), Some(960));
    }

    #[test]
    fn tempo_changes_stretch_live_notes_but_not_fixed_audio() {
        let (clip, media) = trimmed();
        let map = ConstantTempoMap::new(TempoBpm::new(60.).unwrap(), 48_000).unwrap();
        let at = |tab, frame| project(tab, &clip, &media, &map, frame, 3840);
        assert_eq!(at(Tab::Midi, 72_000), Some(960));
        assert_eq!(at(Tab::Drums, 72_000), Some(1920));
        assert_eq!(at(Tab::Sampler, 72_000), Some(480));
        assert_eq!(at(Tab::Drums, 120_000), None);
        assert_eq!(at(Tab::Sampler, 120_000), None);
        assert_eq!(at(Tab::Midi, 120_000), Some(1920));

        let past_end = clip.with_source_offset(Samples(i64::MAX)).unwrap();
        for tab in [Tab::Midi, Tab::Sampler, Tab::Drums] {
            assert_eq!(project(tab, &past_end, &media, &map, 72_000, 3840), None);
        }
    }

    #[test]
    fn requires_playing_and_selected_current_roll_binding() {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let mut session = Session::new(&crate::AppOptions {
            paths: Some(crate::AppPaths::under(dir.path())),
            null_audio: true,
            ..Default::default()
        })
        .unwrap();
        let (clip, media) = trimmed();
        let track = TrackId::new();
        let mut studio = Studio::default();
        let recipe = serde_json::json!({"org.rizzdaw.pattern":{
            "version":1,"instrument":"synth","midi":studio.midi.save()
        }});
        let id = clip.id();
        let stale = pattern::Source(clip.clone().into());
        let clip = clip.with_passthrough(Passthrough::from_json(recipe.to_string()));
        session.apply(ModelAction::SetTempo(120.)).unwrap();
        for edit in [
            EditCommand::AddTrack {
                id: track,
                name: "Lead".into(),
                color: Rgb::new(80, 200, 200),
                index: None,
            },
            EditCommand::AddMedia { media },
            EditCommand::AddClip { track, clip },
        ] {
            session.apply(ModelAction::Edit(edit)).unwrap();
        }
        session
            .apply(ModelAction::Select(Selection::single(id, track)))
            .unwrap();
        studio.poll(&mut session);
        studio.switch(Some(Tab::Midi));
        let playing = EngineStatusSnapshot {
            playing: true,
            position_samples: 24_000,
            sample_rate: 48_000,
            ..Default::default()
        };
        assert_eq!(studio.song_head_at(&session, playing), None);
        studio.follow_clip(&mut session);
        assert_eq!(studio.song_head(&session), None);
        assert_eq!(studio.song_head_at(&session, playing), Some(960));
        studio.preview(&session).unwrap();
        assert_eq!(studio.song_head_at(&session, playing), None);
        studio.stop();
        assert_eq!(studio.song_head_at(&session, playing), Some(960));
        let stored = studio.midi.save();
        let mut edited = stored.clone();
        edited["notes"] = serde_json::json!([{"start":960,"duration":240,"key":60,"velocity":100}]);
        studio.midi.restore(&edited).unwrap();
        assert_eq!(studio.song_head_at(&session, playing), None);
        studio.midi.restore(&stored).unwrap();
        assert_eq!(studio.song_head_at(&session, playing), Some(960));
        studio.sampled = true;
        assert_eq!(studio.song_head_at(&session, playing), None);
        studio.sampled = false;
        studio.source = Some(stale);
        assert_eq!(studio.song_head_at(&session, playing), None);
        studio.follow_clip(&mut session);
        assert_eq!(studio.song_head_at(&session, playing), Some(960));
        session
            .apply(ModelAction::Select(Selection::default()))
            .unwrap();
        assert_eq!(studio.song_head_at(&session, playing), None);
    }
}
