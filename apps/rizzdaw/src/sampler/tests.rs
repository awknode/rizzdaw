use super::*;

fn prepare(s: &mut Sampler, bpm: f64) {
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !s
        .fit
        .prepare(s.audio.as_ref().unwrap(), &s.patch, bpm)
        .unwrap()
    {
        assert!(std::time::Instant::now() < limit);
        std::thread::sleep(std::time::Duration::from_millis(2));
        s.poll();
    }
}

#[test]
fn fit_region_preserves_pitch_stereo_and_exact_output_duration() {
    let mut s = Sampler::default();
    let frames = (0..96000)
        .map(|i| {
            let y = (std::f64::consts::TAU * i as f64 * 220. / 48000.).sin() as f32;
            [y, -0.5 * y]
        })
        .collect();
    s.audio = Some(Audio::new(frames, 48000));
    s.patch.edges = vec![0, 48000, 96000];
    s.patch.beat = false;
    s.patch.fit_steps = Some(12);
    s.patch.steps.fill(None);
    assert_eq!(s.length_ticks(), 2880);
    for (pitch, hz) in [(0., 220.), (12., 440.), (-12., 110.)] {
        s.patch.pitch = pitch;
        prepare(&mut s, 120.);
        let out = s.render(120., 44100).unwrap();
        assert_eq!(out.len(), 66150);
        assert!(out.iter().all(|[l, r]| (r + 0.5 * l).abs() < 1e-6));
        let cycles = out
            .windows(2)
            .filter(|pair| pair[0][0] <= 0. && pair[1][0] > 0.)
            .count();
        assert!(
            (cycles as f64 / 1.5 - hz).abs() < 1.5,
            "{pitch} st: {cycles} cycles"
        );
    }
    assert!(s.render(93., 44100).is_err());
    prepare(&mut s, 93.);
    assert_eq!(s.render(93., 44100).unwrap().len(), 85355);
}

#[test]
fn stale_worker_and_invalid_fits_cannot_play() {
    let mut s = Sampler::default();
    s.patch.beat = false;
    s.patch.fit_steps = Some(4);
    assert!(
        !s.fit
            .prepare(s.audio.as_ref().unwrap(), &s.patch, 120.)
            .unwrap()
    );
    let saved = s.save();
    s.restore(&saved).unwrap();
    assert_eq!(s.save(), saved);
    s.audio = Some(Audio::new(vec![[0.; 2]; 96000], 48000));
    prepare(&mut s, 120.);
    assert!(s.render(120., 48000).unwrap().iter().all(|f| *f == [0.; 2]));
    s.patch.move_edge(0, 100);
    assert!(s.render(120., 48000).is_err());
    s.patch.move_edge(0, 11999);
    assert!(fit::available_steps(&s.patch, 120.).is_none());
    assert!(
        s.fit
            .prepare(s.audio.as_ref().unwrap(), &s.patch, 120.)
            .is_err()
    );
    s.patch.move_edge(0, 0);
    // The demo slice is 250 ms; at 120 BPM, 8 sixteenths is the 4× ceiling.
    assert_eq!(fit::available_steps(&s.patch, 120.), Some(1..=8));
    s.patch.fit_steps = Some(64);
    assert!(
        s.fit
            .prepare(s.audio.as_ref().unwrap(), &s.patch, 120.)
            .is_err()
    );
    for invalid in [0, 65] {
        let mut data = saved.clone();
        data["fit_steps"] = serde_json::json!(invalid);
        assert!(s.restore(&data).is_err());
    }
}

#[test]
fn free_stretch_uses_original_duration_across_tuning_and_tempo_changes() {
    let mut s = Sampler::default();
    s.patch.beat = false;
    s.patch.stretch = Some(150);
    s.patch.pitch = 12.;
    let saved = s.save();
    s.restore(&saved).unwrap();
    prepare(&mut s, 120.);
    assert_eq!(s.render(91., 48000).unwrap().len(), 18_000);
    assert_eq!(s.audition(60, 127, 48000).len(), 6_000);
    let mut bad = saved;
    bad["fit_steps"] = 3.into();
    assert!(s.restore(&bad).is_err());
}

#[test]
fn fit_panel_with_project_theme_fits_920_by_480() {
    let ctx = egui::Context::default();
    rizz_ui::theme::install(&ctx);
    let mut s = Sampler::default();
    s.patch.beat = false;
    s.patch.fit_steps = Some(4);
    prepare(&mut s, 120.);
    let size = egui::vec2(920., 480.);
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        s.ui(ui, 120., Some(240));
        let used = ui.min_rect().size();
        assert!(used.x <= size.x && used.y <= size.y, "{used:?}");
    });
    output.textures_delta.clear();
}

#[test]
fn bpm_from_stereo_attacks_not_silence_or_sparse_hits() {
    for bpm in [90., 120., 140.] {
        let mut frames = vec![[0.; 2]; 44100 * 6];
        for beat in 0..9 {
            let i = (44100. * 60. * beat as f64 / bpm).round() as usize;
            frames[i] = [0.8, -0.8];
        }
        let pulse = Audio::new(frames, 44100).pulse.unwrap();
        assert!((pulse.bpm - bpm).abs() < 0.5, "{pulse:?}");
        assert!(pulse.confidence > 0.9);
    }
    let mut frames = vec![[0.; 2]; 96000];
    assert!(Audio::new(frames.clone(), 48000).pulse.is_none());
    for i in [0, 24000, 48000] {
        frames[i] = [1., 1.];
    }
    assert!(Audio::new(frames, 48000).pulse.is_none());
}

#[test]
fn tempo_corrections_round_trip_without_editing_project_tempo() {
    use egui_kittest::{Harness, kittest::Queryable};
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(egui::vec2(920., 480.))
        .build_ui_state(
            |ui, s: &mut Sampler| s.ui(ui, 97., None),
            Sampler::default(),
        );
    let old = h.state().save();
    assert!(old.get("source_bpm").is_none());
    h.get_by_label("½").click();
    h.run();
    assert!((h.state().patch.source_bpm.unwrap() - 60.).abs() < 1.);
    h.get_by_label("×2").click();
    h.run();
    assert!((h.state().patch.source_bpm.unwrap() - 120.).abs() < 1.);
    let mut manual = h.state().save();
    manual["source_bpm"] = serde_json::json!(91.25);
    let mut restored = Sampler::default();
    restored.restore(&manual).unwrap();
    assert_eq!(restored.patch.source_bpm, Some(91.25));
    restored.restore(&old).unwrap();
    assert_eq!(restored.save(), old);
    h.get_by_label("Auto").click();
    h.run();
    assert_eq!(h.state().save(), old);
}

#[test]
fn pad_trigger_and_grid_edit_round_trip() {
    use egui_kittest::{Harness, kittest::Queryable};
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(egui::vec2(920., 460.))
        .build_ui_state(
            |ui, s: &mut Sampler| s.ui(ui, 120., None),
            Sampler::default(),
        );
    h.get_by_label("Clear grid").click();
    h.run();
    h.get_by_label("02\nC#4").click();
    h.run();
    assert_eq!(h.state_mut().take_triggers(), [(61, 127)]);
    h.get_by_label("3\n·").click();
    h.run();
    let s = h.state();
    assert!(s.revision() >= 3);
    let mut other = Sampler::default();
    other.restore(&s.save()).unwrap();
    let out = other.render(120., 48000).unwrap();
    assert!(out[..12000].iter().all(|x| *x == [0.; 2]));
    assert!(out[12000..].iter().any(|x| x[0].abs() > 0.05));
}

#[test]
fn panel_fits_project_theme_and_idle_does_not_edit() {
    let ctx = egui::Context::default();
    rizz_ui::theme::install(&ctx);
    let mut s = Sampler::default();
    let initial = s.save();
    use panel::Tools;
    for (width, height) in [(960., 210.), (1280., 340.), (920., 460.), (960., 210.)] {
        let size = egui::vec2(width, height);
        for tools in [Tools::Cuts, Tools::Sound, Tools::Timing, Tools::Grid] {
            s.tools = tools;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                s.ui(ui, 120., Some(1920));
                let used = ui.min_rect().size();
                assert!(
                    used.x <= width && used.y <= height,
                    "{tools:?}: {used:?} in {size:?}"
                );
            });
            output.textures_delta.clear();
        }
    }
    assert_eq!(s.save(), initial);
    assert_eq!(s.revision(), 0);
    assert!(s.take_triggers().is_empty());
}

#[test]
fn dock_tools_keep_pads_visible_and_grid_editable_across_resize() {
    use egui_kittest::{Harness, kittest::Queryable};
    let dock = egui::vec2(960., 210.);
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(dock)
        .build_ui_state(
            |ui, s: &mut Sampler| s.ui(ui, 120., None),
            Sampler::default(),
        );
    let pad = h.get_by_label("02\nC#4").rect();
    for (tab, tool) in [
        ("Sound", "Loop gate"),
        ("Timing", "Fit region"),
        ("Cuts", "Even cuts"),
        ("Grid", "16\n·"),
    ] {
        h.get_by_label(tab).click();
        h.run();
        assert_eq!(h.get_by_label("02\nC#4").rect(), pad);
        let rect = h.get_by_label(tool).rect();
        assert!(
            rect.bottom() <= dock.y && rect.right() <= dock.x,
            "{tool}: {rect:?}"
        );
    }
    assert_eq!(h.state().revision(), 0);
    h.get_by_label("02\nC#4").click();
    h.run();
    assert_eq!(h.state_mut().take_triggers(), [(61, 127)]);
    h.get_by_label("16\n·").click();
    h.run();
    assert_eq!(h.state().patch.steps[15], Some(1));
    let edited = h.state().save();
    let revision = h.state().revision();
    h.set_size(egui::vec2(1100., 540.)).run();
    h.get_by_label("Fit region");
    h.get_by_label("16\n02");
    h.set_size(dock).run();
    h.get_by_label("16\n02");
    assert_eq!(h.state().save(), edited);
    assert_eq!(h.state().revision(), revision);
    assert!(h.state_mut().take_triggers().is_empty());
}

#[test]
fn covered_waveform_ignores_drag_but_exposed_handle_moves() {
    use egui::{Area, Order, Sense, pos2, vec2};
    use egui_kittest::Harness;
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(vec2(960., 210.))
        .build_ui_state(
            |ui, (s, covered): &mut (Sampler, bool)| {
                s.ui(ui, 120., None);
                if *covered {
                    Area::new(egui::Id::unique("cover"))
                        .order(Order::Foreground)
                        .fixed_pos(pos2(400., 20.))
                        .show(ui.ctx(), |ui| {
                            ui.allocate_exact_size(vec2(200., 80.), Sense::click_and_drag());
                        });
                }
            },
            (Sampler::default(), true),
        );
    let original = h.state().0.patch.edges[4];
    for covered in [true, false] {
        h.state_mut().1 = covered;
        h.run_steps(3);
        // The midpoint of the demo is a slice boundary in either layout.
        h.drag_at(pos2(480., 54.));
        h.run_steps(1);
        h.hover_at(pos2(530., 54.));
        h.run_steps(1);
        h.drop_at(pos2(530., 54.));
        h.run();
        if covered {
            assert_eq!(h.state().0.revision(), 0);
            assert_eq!(h.state().0.cursor, 0);
        } else {
            assert!(h.state().0.patch.edges[4] > original);
        }
    }
}

fn finish(s: &mut Sampler) {
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while s.worker.is_some() {
        assert!(std::time::Instant::now() < limit);
        s.poll();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

fn clip_wav() -> PathBuf {
    let path = std::env::temp_dir().join(format!("clip-{}.wav", uuid::Uuid::new_v4()));
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 44100,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut wav = hound::WavWriter::create(&path, spec).unwrap();
    for i in 0..4410 {
        let level = if i < 2205 { 0.25f32 } else { 0.75 };
        wav.write_sample(level).unwrap();
        wav.write_sample(-level).unwrap();
    }
    wav.finalize().unwrap();
    path
}

#[test]
fn rapid_clip_selection_installs_only_latest_native_range_on_same_wav() {
    let path = clip_wav();
    let mut s = Sampler::default();
    s.load_clip(path.clone(), 0, 2205);
    finish(&mut s);
    assert_eq!(s.render(120., 44100).unwrap(), vec![[0.25, -0.25]; 2205]);
    s.triggers.push((60, 127));
    let revision = s.revision();
    s.load_clip(path.clone(), 0, 441);
    s.load_clip(path.clone(), 441, 882);
    s.load_clip(path.clone(), 2205, 441);
    assert!(s.clip_pending());
    assert!(s.source_path().is_none());
    assert!(s.take_triggers().is_empty());
    assert!(s.render(120., 44100).is_err());
    assert!(s.audition(60, 127, 44100).is_empty());
    finish(&mut s);
    assert!(!s.clip_pending());
    assert_eq!(s.revision(), revision + 1);
    assert_eq!(s.cursor, 2205);
    assert_eq!(s.patch.edges, [2205, 2646]);
    assert_eq!(s.render(120., 48000).unwrap(), vec![[0.75, -0.75]; 480]);
    s.patch.move_edge(0, 2204);
    let saved = s.save();
    s.load_clip(path.clone(), 0, 1);
    s.restore(&saved).unwrap();
    assert!(!s.clip_pending());
    finish(&mut s);
    assert_eq!(s.save(), saved);
    let out = s.render(120., 44100).unwrap();
    assert_eq!(out.len(), 442);
    assert_eq!(out[0], [0.25, -0.25]);
    assert_eq!(out[1], [0.75, -0.75]);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn clip_range_clamps_at_eof_and_unavailable_selection_stays_silent() {
    let path = clip_wav();
    let mut s = Sampler::default();
    s.load_clip(path.clone(), 4409, usize::MAX);
    finish(&mut s);
    assert_eq!(s.render(120., 44100).unwrap(), [[0.75, -0.75]]);
    let saved = s.save();
    for (start, len) in [(0, 0), (4410, 100), (usize::MAX, 1)] {
        s.load_clip(path.clone(), start, len);
        finish(&mut s);
        assert!(!s.clip_pending());
        assert!(s.source_path().is_none());
        assert!(s.render(120., 44100).unwrap_err().contains("range"));
        assert_eq!(s.save(), saved);
    }
    s.load_clip(path.clone(), 0, 10);
    s.load(path.clone());
    assert!(!s.clip_pending());
    finish(&mut s);
    assert_eq!(s.render(120., 44100).unwrap().len(), 4410);
    std::fs::File::create(&path)
        .unwrap()
        .set_len(33 * 1024 * 1024)
        .unwrap();
    s.load_clip(path.clone(), 0, 10);
    finish(&mut s);
    assert!(s.render(120., 44100).unwrap_err().contains("32 MiB"));
    assert!(s.audition(60, 127, 44100).is_empty());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn source_identity_restore_offline_retry_and_stale_worker() {
    let path = std::env::temp_dir().join(format!("sampler-{}.wav", uuid::Uuid::new_v4()));
    let write = |level: f32| {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 44100,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut wav = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..4410 {
            wav.write_sample(level).unwrap();
        }
        wav.finalize().unwrap();
    };
    write(0.25);
    let mut s = Sampler::default();
    let demo = s.save();
    s.load(path.clone());
    finish(&mut s);
    assert_eq!(s.source_path(), Some(path.as_path()), "{}", s.message);
    assert_eq!(s.render(120., 48000).unwrap().len(), 4800);
    s.patch.split(2205);
    s.patch.pitch = 12.;
    let expected = s.render(120., 44100).unwrap();
    assert_eq!(expected[0], [0.25; 2]);
    assert_eq!(expected.len(), 1103);
    let saved = s.save();
    std::fs::remove_file(&path).unwrap();
    s.restore(&saved).unwrap();
    assert!(s.render(120., 44100).is_err());
    finish(&mut s);
    assert!(s.audition(60, 127, 44100).is_empty());
    assert_eq!(s.save(), saved);
    write(0.75);
    s.restore(&saved).unwrap();
    finish(&mut s);
    assert!(s.render(120., 44100).is_err());
    write(0.25);
    s.load(path.clone());
    finish(&mut s);
    assert_eq!(s.render(120., 44100).unwrap(), expected);
    assert_eq!(s.save(), saved);
    s.load(path.clone());
    s.restore(&demo).unwrap();
    finish(&mut s);
    assert_eq!(s.save(), demo);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn native_half_open_cuts_never_round_accumulate_or_cross() {
    let mut p = Patch::new(Source::Demo);
    p.move_edge(0, 51);
    p.move_edge(1, 62);
    p.divide(4);
    assert_eq!(p.edges, [51, 53, 56, 59, 62]);
    p.move_edge(2, 999);
    p.split(60);
    p.split(60);
    p.split(1);
    assert_eq!(p.edges, [51, 53, 58, 59, 60, 62]);
    p.divide(16);
    assert_eq!(p.count(), 11);
    assert!(p.valid());
}

#[test]
fn stereo_flux_backtracks_and_keeps_strongest_close_attack() {
    let mut frames = vec![[0.; 2]; 48000];
    for start in [4800, 24000, 24960] {
        for (i, frame) in frames[start..start + 720].iter_mut().enumerate() {
            let level = if start == 24960 { 0.2 } else { 1. };
            let v = if i < 240 { 0.1 } else { level };
            *frame = [v, -v];
        }
    }
    let audio = Audio::new(frames, 48000);
    assert_eq!(audio.detect(0, 48000, 48000, 75.), [4800, 24000]);
    assert_eq!(audio.detect(10000, 48000, 48000, 75.), [24000]);
    assert!(
        Audio::new(vec![[0.; 2]; 48000], 48000)
            .detect(0, 48000, 48000, 100.)
            .is_empty()
    );
}

fn ramp() -> Sampler {
    let mut s = Sampler::default();
    s.patch.beat = false;
    s.patch.edges = vec![10, 18, 22];
    s.patch.steps = [None; 16];
    s.patch.release_ms = 0.;
    for (i, f) in std::sync::Arc::make_mut(&mut s.audio.as_mut().unwrap().frames)
        .iter_mut()
        .enumerate()
        .take(22)
    {
        *f = [i as f32, -(i as f32)];
    }
    s
}

#[test]
fn audition_and_region_share_tuning_velocity_and_direction() {
    let mut s = ramp();
    assert_eq!(s.length_ticks(), 0);
    let region = s.render(120., 48000).unwrap();
    assert_eq!(region, s.audition(60, 127, 48000));
    assert_eq!(region.len(), 8);
    assert_eq!(region[7], [17., -17.]);
    assert_eq!(s.audition(61, 127, 48000)[0], [18., -18.]);
    assert!(s.audition(62, 127, 48000).is_empty());
    s.patch.pitched = true;
    s.patch.reverse = true;
    assert_eq!(
        s.audition(72, 127, 48000),
        [[17., -17.], [15., -15.], [13., -13.], [11., -11.]]
    );
    s.patch.pitch = -12.;
    s.patch.gain_db = -6.;
    let lower = s.audition(60, 64, 48000);
    assert_eq!(lower.len(), 16);
    assert!((lower[1][0] - 16.5 * 0.5011872 * 64. / 127.).abs() < 1e-5);
}

#[test]
fn beat_absolute_rounding_and_gate_to_next_step() {
    let mut s = ramp();
    s.patch.beat = true;
    s.patch.sustain = true;
    s.patch.steps[4] = Some(0);
    s.patch.steps[15] = Some(1);
    assert_eq!(s.length_ticks(), 3840);
    let out = s.render(120., 48000).unwrap();
    assert_eq!(out.len(), 96000);
    assert_eq!(out[23999], [0.; 2]);
    assert_eq!(out[24000], [10., -10.]);
    assert_eq!(out[89999], [17., -17.]);
    assert_eq!(out[90000], [18., -18.]);
    let odd = s.render(137., 44100).unwrap();
    assert_eq!(odd.len(), 77255);
    assert_eq!(odd[19314], [10., -10.]);
}

#[test]
fn midi_loops_overlap_fade_and_stop_on_the_gate() {
    let mut s = ramp();
    s.patch.sustain = true;
    s.patch.attack_ms = 1.;
    s.patch.release_ms = 1.;
    let out = s
        .render_notes(&[(0, 960, 60, 127), (480, 480, 61, 127)], 1920, 120., 48000)
        .unwrap();
    assert_eq!(out.len(), 48000);
    assert_eq!(out[0], [0.; 2]);
    assert_eq!(out[24], [5., -5.]);
    assert_eq!(out[12048], [28., -28.]);
    assert_eq!(out[23999], [0.; 2]);
    assert!(out[24000..].iter().all(|x| *x == [0.; 2]));
}

#[test]
fn invalid_data_and_outsize_renders_are_rejected() {
    let mut s = Sampler::default();
    let saved = s.save();
    for (key, value) in [
        ("version", 99),
        ("root", 127),
        ("selected", 100),
        ("pitch", 9000),
    ] {
        let mut bad = saved.clone();
        bad[key] = value.into();
        assert!(s.restore(&bad).is_err());
        assert_eq!(s.save(), saved);
    }
    assert!(s.render(f64::NAN, 48000).is_err());
    assert!(s.render(120., 0).is_err());
    assert!(s.render_notes(&[], u32::MAX, 20., 192000).is_err());
    assert!(
        s.render_notes(&[(0, 480, 250, 127)], 960, 120., 48000)
            .is_err()
    );
}

#[test]
fn layer_splits_stack_and_rotate_in_time_order_even_after_focus_change() {
    let mut s = ramp();
    s.patch.pitched = true;
    s.patch.zone.keys = [48, 72];
    s.patch.zone.velocity = [64, 127];
    s.patch.zone.group = 1;
    let mut second = s.patch.clone();
    second.selected = 1;
    s.others.push(Layer {
        patch: second,
        audio: s.audio.clone(),
    });
    let mut soft = s.patch.clone();
    soft.zone.velocity = [1, 63];
    soft.zone.group = 0;
    soft.reverse = true;
    s.others.push(Layer {
        patch: soft,
        audio: s.audio.clone(),
    });
    assert!(s.audition(73, 127, 48000).is_empty());
    assert_eq!(s.audition(60, 127, 48000)[0][0], 10.);
    assert!((s.audition(60, 63, 48000)[0][0] - 17. * 63. / 127.).abs() < 1e-5);
    assert_eq!(s.audition(72, 127, 48000).len(), 4);
    assert!((s.audition(60, 64, 48000)[0][0] - 18. * 64. / 127.).abs() < 1e-5);
    s.select_layer(1);
    let notes = [(480, 120, 60, 127), (0, 120, 60, 127), (960, 120, 60, 127)];
    for _ in 0..2 {
        let out = s.render_notes(&notes, 1200, 120., 48000).unwrap();
        assert_eq!([out[0][0], out[12000][0], out[24000][0]], [10., 18., 10.]);
    }
    s.patch.beat = true;
    s.patch.steps[0] = Some(0);
    s.patch.steps[1] = Some(0);
    let grid = s.render(120., 48000).unwrap();
    assert_eq!([grid[0][0], grid[6000][0]], [10., 18.]);
    s.patch.zone.group = 0;
    assert_eq!(s.audition(60, 127, 48000)[0], [28., -28.]);
}

#[test]
fn loop_window_repeats_after_intro_and_bounces_without_doubled_endpoints() {
    let mut s = ramp();
    s.patch.zone.window = [25, 75];
    s.patch.sustain = true;
    let phrase = |s: &Sampler| {
        let out = s.render_notes(&[(0, 2, 60, 127)], 4, 120., 48000).unwrap();
        assert!(out[50..].iter().all(|x| *x == [0.; 2]));
        out[..12].iter().map(|x| x[0] as i32).collect::<Vec<_>>()
    };
    assert_eq!(phrase(&s), [10, 11, 12, 13, 14, 15, 12, 13, 14, 15, 12, 13]);
    s.patch.zone.bounce = true;
    s.patch.reverse = true;
    assert_eq!(phrase(&s), [17, 16, 15, 14, 13, 12, 13, 14, 15, 14, 13, 12]);
    s.patch.edges[1] = 11;
    assert_eq!(phrase(&s), [10; 12]);
}

#[test]
fn detects_steady_pitch_after_trim_with_anti_phase_stereo_but_not_silence() {
    for (rate, hz, key) in [
        (8000, 110., 45),
        (44100, 440., 69),
        (48000, 261.6256, 60),
        (192000, 880., 81),
    ] {
        let mut frames = vec![[0.; 2]; rate as usize];
        for (i, x) in frames[rate as usize / 2..].iter_mut().enumerate() {
            let y = (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin();
            *x = [y, -y];
        }
        let a = Audio::new(frames, rate);
        let (note, estimate) = a.pitch(rate as usize / 2, rate as usize, rate).unwrap();
        assert_eq!(note, key);
        assert!((estimate - hz).abs() < 2., "{estimate}");
        assert!(a.pitch(0, rate as usize / 2, rate).is_none());
    }
}

#[test]
fn sampler_bank_recall_is_all_or_nothing_and_preserves_external_identity() {
    let path = clip_wav();
    let mut s = Sampler::default();
    let demo = s.save();
    let clip = |hash: String| {
        Some(ClipSource {
            range: 2205..2646,
            rate: 44100,
            hash,
        })
    };
    s.add_layer(path.clone(), clip("a".repeat(64))).unwrap();
    finish(&mut s);
    assert_eq!(s.save(), demo);
    s.add_layer(
        path.clone(),
        clip(rizz_media::hash_file(&path).unwrap().to_string()),
    )
    .unwrap();
    finish(&mut s);
    s.patch.zone.velocity = [65, 127];
    assert_eq!(s.render(120., 44100).unwrap(), vec![[0.75, -0.75]; 441]);
    s.select_layer(0);
    let saved = s.save();
    assert_eq!(saved["layers"][0], demo);
    assert_eq!(saved["layers"][1]["edges"], serde_json::json!([2205, 2646]));
    for (key, bad) in [
        ("keys", serde_json::json!([127, 1])),
        ("velocity", serde_json::json!([0, 64])),
        ("window", serde_json::json!([80, 80])),
        ("group", serde_json::json!(5)),
    ] {
        let mut invalid = saved.clone();
        invalid["layers"][1]["zone"][key] = bad;
        assert!(s.restore(&invalid).is_err());
        assert_eq!(s.save(), saved);
    }
    let mut invalid = saved.clone();
    invalid["active"] = 2.into();
    assert!(s.restore(&invalid).is_err());
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(&path, b"different").unwrap();
    s.restore(&saved).unwrap();
    finish(&mut s);
    assert_eq!(s.save(), saved);
    assert!(s.render(120., 48000).is_err());
    assert!(s.audition(60, 1, 48000).is_empty());
    std::fs::write(&path, bytes).unwrap();
    s.load(path.clone());
    finish(&mut s);
    assert_eq!(s.save(), saved);
    assert!(s.render(120., 48000).is_ok());
    s.select_layer(1);
    s.remove_layer();
    assert_eq!(s.save(), demo);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn sampler_drum_slots_preserve_unequal_slices_stereo_and_grid() {
    let mut s = ramp();
    s.patch.reverse = true;
    s.patch.steps[1] = Some(1);
    let (rack, pcm) = s.drum_bank(48000).unwrap();
    assert_eq!(rack.pads.len(), 4);
    assert_eq!(rack.pads[1].sound, "slice:2");
    assert_eq!(rack.pads[1].steps[1], 127);
    assert_eq!(pcm.len(), 128);
    assert_eq!(pcm[0], [17., -17.]);
    assert_eq!(pcm[8], [21., -21.]);
    assert_eq!(pcm[11], [18., -18.]);
    assert!(pcm[12..].iter().all(|f| *f == [0.; 2]));
    s.patch.edges = vec![0, 96000];
    assert!(s.drum_bank(192000).is_err());
}
