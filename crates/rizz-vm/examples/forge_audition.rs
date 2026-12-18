//! Offline audible-change probe for the Forge editor slice.
//!
//! ```text
//! cargo run --locked -p rizz-vm --features engine --example forge_audition -- target/forge-audition
//! ```
//!
//! The probe opens a real `NativeInstrumentSlot`, edits it through the shared
//! draft/session contract, validates the Apply request, and renders the exact
//! before/after patches through canonical `forge_patch` + `ForgeNode`. It
//! writes stereo WAVs; it does not implement synthesis or patch merging itself.

#[cfg(feature = "engine")]
mod audition {
    use rizz_core::{
        ConstantTempoMap, DeviceId, NativeInstrumentSlot, Rgb, TempoBpm, Track, TrackId,
    };
    use rizz_dsp::forge::presets;
    use rizz_engine::{
        forge_node::{CompiledNote, ForgeNode},
        forge_patch::RecipeBanks,
    };
    use rizz_vm::forge::editor::SlotEditor;
    use serde_json::json;
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    const RATE: u32 = 48_000;
    const FRAMES: usize = 48_000;

    pub fn run() -> Result<(), String> {
        let out = std::env::args()
            .nth(1)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("target/forge-audition"));
        fs::create_dir_all(&out).map_err(|e| format!("Create {}: {e}", out.display()))?;

        let factory = presets::find("Wobble 1/8T").ok_or("Missing Wobble 1/8T preset")?;
        let track = Track::new(TrackId::new(), "Forge audition", Rgb::new(30, 180, 200))
            .with_native_instrument(Some(NativeInstrumentSlot {
                id: DeviceId::new(),
                enabled: true,
                patch_json: factory.patch_json(),
            }));
        let before_json = track
            .native_instrument()
            .ok_or("Missing native instrument")?
            .patch_json
            .clone();

        let mut session = SlotEditor::open(&track, 1)?;
        let draft = session.draft_mut();
        draft.set_plain("osc1.pos", 0.825)?;
        draft.set("filter1.mode", json!("high"))?;
        draft.set_plain("filter1.cutoff", 900.)?;
        draft.set_plain("env1.attack", 0.12)?;
        let request = session
            .apply_request(&track, 1)?
            .ok_or("Expected an audible Forge edit")?;

        let mut slot = track
            .native_instrument()
            .ok_or("Missing native instrument")?
            .clone();
        slot.patch_json = serde_json::to_string(session.draft().patch())
            .map_err(|e| format!("Encode edited patch: {e}"))?;
        let edited = track.clone().with_native_instrument(Some(slot));
        let after_json = edited
            .native_instrument()
            .ok_or("Missing edited native instrument")?
            .patch_json
            .clone();

        let before = render(&before_json)?;
        let after = render(&after_json)?;
        let before_path = out.join("forge-before.wav");
        let after_path = out.join("forge-after.wav");
        write_wav(&before_path, &before.0, &before.1)?;
        write_wav(&after_path, &after.0, &after.1)?;

        let before_stats = stats(&before.0, &before.1);
        let after_stats = stats(&after.0, &after.1);
        let difference = mean_abs_difference(&before.0, &after.0);
        println!("target={:?}", request.target);
        println!("before={} {}", before_path.display(), before_stats);
        println!("after={} {}", after_path.display(), after_stats);
        println!("mean_abs_left_difference={difference:.6}");
        if difference < 0.001 {
            return Err("Rendered Forge patches are not audibly distinct".into());
        }
        Ok(())
    }

    fn render(patch_json: &str) -> Result<(Vec<f32>, Vec<f32>), String> {
        let mut banks = RecipeBanks::default();
        let patch = banks.bind(patch_json)?;
        let note = CompiledNote {
            start: 0,
            off: 36_000,
            note_tick: 0,
            lane: 0,
            key: 45,
            velocity: 100,
        };
        let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), RATE)
            .map_err(|e| format!("Tempo map: {e}"))?;
        let mut node = ForgeNode::prepare(map, patch, &[note])
            .map_err(|e| format!("Prepare ForgeNode: {e:?}"))?;
        let positions: Vec<_> = (0..FRAMES as i64).collect();
        let mut left = vec![0.; FRAMES];
        let mut right = vec![0.; FRAMES];
        node.render(&positions, &mut left, &mut right);
        Ok((left, right))
    }

    struct Stats {
        peak: f32,
        rms: f32,
        high_ratio: f32,
    }

    impl std::fmt::Display for Stats {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(
                f,
                "peak={:.3} rms={:.3} high_ratio={:.3}",
                self.peak, self.rms, self.high_ratio
            )
        }
    }

    fn stats(left: &[f32], right: &[f32]) -> Stats {
        let mut peak = 0f32;
        let mut energy = 0f64;
        let mut direct = 0f64;
        let mut difference = 0f64;
        for channel in [left, right] {
            let mut previous = 0f32;
            for &sample in channel {
                peak = peak.max(sample.abs());
                energy += f64::from(sample * sample);
                direct += f64::from(sample * sample);
                let delta = sample - previous;
                difference += f64::from(delta * delta);
                previous = sample;
            }
        }
        let count = (left.len() + right.len()) as f64;
        Stats {
            peak,
            rms: (energy / count).sqrt() as f32,
            high_ratio: (difference / direct.max(1e-12)).sqrt() as f32,
        }
    }

    fn mean_abs_difference(a: &[f32], b: &[f32]) -> f32 {
        a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len().max(1) as f32
    }

    fn write_wav(path: &Path, left: &[f32], right: &[f32]) -> Result<(), String> {
        let frames = left.len().min(right.len());
        let data_len = (frames * 2 * 2) as u32;
        let mut bytes = Vec::with_capacity(44 + data_len as usize);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&RATE.to_le_bytes());
        bytes.extend_from_slice(&(RATE * 2 * 2).to_le_bytes());
        bytes.extend_from_slice(&4u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for (&l, &r) in left.iter().zip(right).take(frames) {
            for sample in [l, r] {
                let pcm = (sample.clamp(-1., 1.) * 32767.).round() as i16;
                bytes.extend_from_slice(&pcm.to_le_bytes());
            }
        }
        fs::write(path, bytes).map_err(|e| format!("Write {}: {e}", path.display()))
    }
}

fn main() {
    #[cfg(feature = "engine")]
    if let Err(error) = audition::run() {
        eprintln!("forge_audition: {error}");
        std::process::exit(1);
    }
    #[cfg(not(feature = "engine"))]
    eprintln!("forge_audition: rerun with `--features engine`");
}
