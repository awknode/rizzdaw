//! A fake document plus fake engine used for demos, snapshots and tests.

use std::sync::Arc;

use super::peaks::{PeakAtlas, Rng, SynthKind, synth_level0};
use rizz_core::{ClipId, DeviceId, FadeShape, MediaId, TrackId};

use super::{
    ActionResult, Activity, Banner, ClipView, DeviceView, DocView, EngineStatusSnapshot,
    MeterReading, ModelAction, Selection, TrackView, TransportCmd, UiModel,
};
use crate::keymap::CommandId;
use crate::theme::track_color;
use crate::views::devices::CompressorLiveData;

const RATE: u32 = 48_000;
const PPQ: i64 = 960;
const BAR: i64 = PPQ * 4;

/// Mock implementation of [`UiModel`].
#[derive(Debug, Clone)]
pub struct MockModel {
    doc: DocView,
    status: EngineStatusSnapshot,
    atlas: Arc<PeakAtlas>,
    meters: Vec<MeterReading>,
    master: MeterReading,
    time: f64,
    dirty: bool,
    /// Banners to show (tests can toggle these).
    pub banners: Vec<Banner>,
    /// Activity indicators (tests can toggle these).
    pub activity: Activity,
    /// Log of applied actions (tests inspect this).
    pub log: Vec<ModelAction>,
    selection: Selection,
}

impl MockModel {
    /// An empty project (onboarding state).
    #[must_use]
    pub fn empty() -> Self {
        Self {
            doc: DocView::empty(),
            status: EngineStatusSnapshot {
                sample_rate: RATE,
                block_size: 256,
                ..EngineStatusSnapshot::default()
            },
            atlas: Arc::new(PeakAtlas::new()),
            meters: Vec::new(),
            master: MeterReading::default(),
            time: 0.0,
            dirty: false,
            banners: Vec::new(),
            activity: Activity::default(),
            log: Vec::new(),
            selection: Selection::default(),
        }
    }

    /// A demo project with `tracks` tracks of synthetic clips (the T-15a
    /// workload uses 32).
    #[must_use]
    pub fn demo(tracks: usize) -> Self {
        let mut atlas = PeakAtlas::new();
        let kinds = [
            (SynthKind::Drums, "Drums"),
            (SynthKind::Bass, "Bass"),
            (SynthKind::Pad, "Pad"),
            (SynthKind::Pluck, "Pluck"),
            (SynthKind::Vox, "Vox"),
        ];
        // Two takes of every kind, 16 s each (8 bars at 120 BPM).
        let mut media = Vec::new();
        for take in 0..2u64 {
            for (k, (kind, name)) in kinds.iter().enumerate() {
                let seconds = 16.0;
                let bins = synth_level0(*kind, take * 31 + k as u64, seconds, RATE, 120.0);
                let idx = atlas.push_media(
                    format!("{name} {}", take + 1),
                    RATE,
                    (seconds * RATE as f32) as u64,
                    &bins,
                );
                media.push((idx, *name, MediaId::new()));
            }
        }
        let names = [
            "Kick", "Snare", "Hats", "Perc", "Bass", "Sub", "Pad", "Keys", "Pluck", "Arp", "Lead",
            "Vox", "Chops", "FX", "Riser", "Atmos",
        ];
        let mut rng = Rng::new(42);
        let mut doc = DocView {
            title: "Neon Nights".to_owned(),
            tempo_bpm: 120.0,
            loop_range: Some((8 * BAR, 16 * BAR)),
            loop_enabled: true,
            cues: Ok(Vec::new()),
            tracks: Vec::new(),
            master_volume_db: 0.0,
            master_devices: vec![DeviceView {
                id: DeviceId::new(),
                kind_label: "Gain/Pan".to_owned(),
                enabled: true,
                params: vec![("gain_db".to_owned(), 0.0), ("pan".to_owned(), 0.0)],
            }],
        };
        for t in 0..tracks {
            let name = if t < names.len() {
                names[t].to_owned()
            } else {
                format!("{} {}", names[t % names.len()], t / names.len() + 1)
            };
            let kind_idx = match t % names.len() {
                0..=3 => 0,
                4 | 5 => 1,
                6 | 7 | 15 => 2,
                8..=10 => 3,
                _ => 4,
            };
            let mut clips = Vec::new();
            let mut pos = (rng.next_f32() * 2.0) as i64 * BAR;
            // Several clips per track over ~64 bars.
            while pos < 64 * BAR {
                let len_bars = [2, 4, 4, 8][(rng.next_f32() * 4.0) as usize % 4];
                let (m, mname, media_id) = media[kind_idx + 5 * (clips.len() % 2)];
                clips.push(ClipView {
                    id: ClipId::new(),
                    media_id,
                    name: format!("{mname} {}", clips.len() + 1),
                    start: pos,
                    length: len_bars * BAR,
                    media: Some(m),
                    source_offset: 0,
                    gain_db: 0.0,
                    fade_in: 0,
                    fade_out: 0,
                    fade_shape: FadeShape::EqualPower,
                    audio: true,
                    crossfade_from: None,
                    color: None,
                });
                pos += len_bars * BAR + [0, 0, BAR, 2 * BAR][(rng.next_f32() * 4.0) as usize % 4];
            }
            doc.tracks.push(TrackView {
                comps: Vec::new(),
                folder: None,
                id: TrackId::new(),
                name,
                color: track_color(t),
                clips,
                devices: vec![
                    DeviceView {
                        id: DeviceId::new(),
                        kind_label: "Gain/Pan".to_owned(),
                        enabled: true,
                        params: vec![("gain_db".to_owned(), -1.5), ("pan".to_owned(), 0.15)],
                    },
                    DeviceView {
                        id: DeviceId::new(),
                        kind_label: "Filter".to_owned(),
                        enabled: true,
                        params: vec![
                            ("freq_hz".to_owned(), 1250.0),
                            ("gain_db".to_owned(), 5.0),
                            ("mode".to_owned(), 4.0), // Peak
                            ("q".to_owned(), 1.2),
                        ],
                    },
                    DeviceView {
                        id: DeviceId::new(),
                        kind_label: "Compressor".to_owned(),
                        enabled: true,
                        params: vec![
                            ("attack_ms".to_owned(), 10.0),
                            ("knee_db".to_owned(), 6.0),
                            ("makeup_db".to_owned(), 2.0),
                            ("ratio".to_owned(), 4.0),
                            ("release_ms".to_owned(), 120.0),
                            ("threshold_db".to_owned(), -20.0),
                        ],
                    },
                ],
                volume_db: -2.0 - (t % 5) as f32,
                pan: ((t % 7) as f32 - 3.0) / 6.0,
                mute: t == 13,
                solo: false,
            });
        }
        let mut m = Self::empty();
        m.doc = doc;
        m.atlas = Arc::new(atlas);
        m.meters = vec![MeterReading::default(); tracks];
        m.update_meters();
        m
    }

    /// T-21's demo operating point is a meter reading, not a stored parameter.
    /// Key it by the same device IDs used for editing the demo's chains.
    pub fn compressor_readings(&self) -> impl Iterator<Item = (DeviceId, CompressorLiveData)> + '_ {
        self.doc
            .tracks
            .iter()
            .flat_map(|t| &t.devices)
            .filter(|device| device.kind_label == "Compressor")
            .map(|device| {
                (
                    device.id,
                    CompressorLiveData {
                        detector_input_db: -14.0,
                        gain_reduction_db: 3.2,
                    },
                )
            })
    }

    /// Mutable access to the document (tests).
    pub fn doc_mut(&mut self) -> &mut DocView {
        &mut self.doc
    }

    /// Sets the dirty flag (tests).
    pub fn set_dirty(&mut self, dirty: bool) {
        self.dirty = dirty;
    }

    /// Sets the playing state directly (benchmarks).
    pub fn set_playing(&mut self, playing: bool) {
        self.status.playing = playing;
    }

    fn samples_per_tick(&self) -> f64 {
        60.0 * f64::from(RATE) / (self.doc.tempo_bpm * PPQ as f64)
    }

    fn update_meters(&mut self) {
        let playing = self.status.playing;
        let t = self.time as f32;
        for (i, m) in self.meters.iter_mut().enumerate() {
            let lvl = if playing {
                let beat = (t * 2.0 + i as f32 * 0.13) % 1.0;
                let base = 0.25 + 0.15 * ((i * 7 % 5) as f32 / 5.0);
                base + 0.45 * (-beat * 6.0).exp()
            } else {
                0.0
            };
            let wob = 0.9 + 0.1 * (t * 3.0 + i as f32).sin();
            *m = MeterReading {
                peak_l: lvl,
                peak_r: lvl * wob,
                rms_l: lvl * 0.6,
                rms_r: lvl * 0.6 * wob,
            };
        }
        let sum: f32 = self.meters.iter().map(|m| m.peak_l).sum::<f32>();
        let master = (sum / (self.meters.len().max(1) as f32) * 1.4).min(1.05);
        self.master = MeterReading {
            peak_l: master,
            peak_r: master * 0.97,
            rms_l: master * 0.62,
            rms_r: master * 0.6,
        };
    }
}

impl UiModel for MockModel {
    fn doc(&self) -> &DocView {
        &self.doc
    }

    fn engine(&self) -> EngineStatusSnapshot {
        self.status
    }

    fn track_meter(&self, index: usize) -> MeterReading {
        self.meters.get(index).copied().unwrap_or_default()
    }

    fn master_meter(&self) -> MeterReading {
        self.master
    }

    fn peaks(&self) -> Arc<PeakAtlas> {
        self.atlas.clone()
    }

    fn scope(&self, out: &mut Vec<f32>) {
        let t = self.time as f32;
        let amp = if self.status.playing {
            self.master.peak_l.min(1.0)
        } else {
            0.0
        };
        for i in 0..512 {
            let x = t * 48_000.0 + i as f32;
            let s = (x * 0.0131).sin() * 0.6 + (x * 0.0473).sin() * 0.25 + (x * 0.17).sin() * 0.1;
            out.push(s * amp);
        }
    }

    fn is_dirty(&self) -> bool {
        self.dirty
    }

    fn selection(&self) -> Selection {
        self.selection.clone()
    }

    fn banners(&self) -> Vec<Banner> {
        self.banners.clone()
    }

    fn activity(&self) -> Activity {
        self.activity
    }

    fn recent_files(&self) -> Vec<String> {
        vec![
            "Neon Nights.rizz".to_owned(),
            "Late Session.rizz".to_owned(),
            "Vocal Ideas.rizz".to_owned(),
        ]
    }

    fn apply(&mut self, action: ModelAction) -> ActionResult {
        self.log.push(action.clone());
        let spt = self.samples_per_tick();
        match action {
            ModelAction::Transport(cmd) => match cmd {
                TransportCmd::Play => self.status.playing = true,
                TransportCmd::Stop => self.status.playing = false,
                TransportCmd::Seek(t) => {
                    self.status.position_samples = (t.get() as f64 * spt).round() as i64;
                }
                TransportCmd::SetLoop(r, on) => {
                    self.doc.loop_range = r.map(|(a, b)| (a.get(), b.get()));
                    self.doc.loop_enabled = on;
                    self.dirty = true;
                }
            },
            ModelAction::SetTrackVolume(i, db) => {
                if let Some(t) = self.doc.tracks.get_mut(i) {
                    t.volume_db = db;
                    self.dirty = true;
                }
            }
            ModelAction::SetTrackPan(i, p) => {
                if let Some(t) = self.doc.tracks.get_mut(i) {
                    t.pan = p;
                    self.dirty = true;
                }
            }
            ModelAction::SetMute(i, v) => {
                if let Some(t) = self.doc.tracks.get_mut(i) {
                    t.mute = v;
                    self.dirty = true;
                }
            }
            ModelAction::SetSolo(i, v) => {
                if let Some(t) = self.doc.tracks.get_mut(i) {
                    t.solo = v;
                    self.dirty = true;
                }
            }
            ModelAction::SetMasterVolume(db) => {
                self.doc.master_volume_db = db;
                self.dirty = true;
            }
            ModelAction::SetTempo(bpm) => {
                self.doc.tempo_bpm = bpm.clamp(20.0, 999.0);
                self.dirty = true;
            }
            ModelAction::OpenRecent(name) | ModelAction::OpenBrowserSong(name) => {
                *self = Self::demo(32);
                return Ok(Some(format!("Opened “{name}”")));
            }
            ModelAction::InsertDevice(name) => {
                return Ok(Some(format!("Inserted {name} on the selected track")));
            }
            ModelAction::Select(sel) => {
                self.selection = sel;
            }
            ModelAction::Edit(_)
            | ModelAction::Cue(_)
            | ModelAction::Folder(_)
            | ModelAction::Comp(_)
            | ModelAction::Crossfade { .. }
            | ModelAction::RepeatLinked { .. }
            | ModelAction::UnlinkClip(_)
            | ModelAction::BeginGesture(_)
            | ModelAction::EndGesture
            | ModelAction::Undo
            | ModelAction::Redo
            | ModelAction::CopySelection
            | ModelAction::CutSelection
            | ModelAction::Paste { .. } => {
                // The mock has no real document; editing is a no-op.
            }
            ModelAction::ImportFiles { .. } | ModelAction::ImportBrowserAudio { .. } => {
                return Err("Import is not available in the mock model".to_owned());
            }
            ModelAction::Command(id) => {
                return match id {
                    CommandId::Save => {
                        self.dirty = false;
                        Ok(Some(format!("Saved “{}”", self.doc.title)))
                    }
                    CommandId::SaveAs => {
                        self.dirty = false;
                        Ok(Some("Saved a copy".to_owned()))
                    }
                    CommandId::NewProject => {
                        let banners = std::mem::take(&mut self.banners);
                        *self = Self::empty();
                        self.banners = banners;
                        Ok(Some("New project".to_owned()))
                    }
                    CommandId::OpenProject => {
                        *self = Self::demo(32);
                        Ok(Some("Opened “Neon Nights”".to_owned()))
                    }
                    CommandId::ImportAudio => {
                        Err("Import is not available in the mock model".to_owned())
                    }
                    _ => Ok(None),
                };
            }
        }
        Ok(None)
    }

    fn advance(&mut self, dt: f64) {
        self.time += dt;
        if self.status.playing {
            let spt = self.samples_per_tick();
            let mut pos = self.status.position_samples + (dt * f64::from(RATE)) as i64;
            if self.doc.loop_enabled
                && let Some((a, b)) = self.doc.loop_range
            {
                let (a, b) = ((a as f64 * spt) as i64, (b as f64 * spt) as i64);
                if pos >= b && b > a {
                    pos = a + (pos - b) % (b - a);
                }
            }
            self.status.position_samples = pos;
            self.status.callback_load_pct_avg = 18.0 + 4.0 * (self.time as f32 * 0.7).sin();
            self.status.callback_load_pct_max_recent = self.status.callback_load_pct_avg + 9.0;
        } else {
            self.status.callback_load_pct_avg = 0.0;
            self.status.callback_load_pct_max_recent = 0.0;
        }
        self.update_meters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_has_32_tracks_with_several_clips() {
        let m = MockModel::demo(32);
        assert_eq!(m.doc().tracks.len(), 32);
        assert!(m.doc().tracks.iter().all(|t| t.clips.len() >= 4));
        assert_eq!(m.peaks().media.len(), 10);
    }

    #[test]
    fn transport_and_dirty_flag() {
        let mut m = MockModel::demo(4);
        assert!(!m.is_dirty());
        m.apply(ModelAction::Transport(TransportCmd::Play)).ok();
        m.advance(0.5);
        assert!(m.engine().playing);
        assert_eq!(m.engine().position_samples, 24_000);
        m.apply(ModelAction::SetTrackVolume(0, -6.0)).ok();
        assert!(m.is_dirty());
        m.apply(ModelAction::Command(CommandId::Save)).ok();
        assert!(!m.is_dirty());
    }
}
