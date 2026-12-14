//! B2: duck v2 behaviour and v1 routing compatibility.
mod common;

use common::*;
use rizz_core::Passthrough;
use rizz_engine::mix::v2::{Duck, Patch};
use rizz_engine::mix::{Patch as Legacy, Role};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn keyed(p: &mut Proj, samples: Vec<f32>) -> rizz_core::TrackId {
    let media = p.mono(samples);
    let t = track(vec![clip(media, 0, BEAT)]).with_pan(1.).unwrap();
    p.add_track(t)
}

fn wire_v2(t: rizz_core::Track, patch: &Patch) -> rizz_core::Track {
    patch.validate_for(&t).unwrap();
    let json = serde_json::json!({"org.rizzdaw.mix": patch});
    t.with_passthrough(Passthrough::from_json(json.to_string()))
}

fn bits(a: &(Vec<f32>, Vec<f32>), b: &(Vec<f32>, Vec<f32>)) {
    for (x, y) in [(&a.0, &b.0), (&a.1, &b.1)] {
        assert!(
            x.iter()
                .map(|s| s.to_bits())
                .eq(y.iter().map(|s| s.to_bits()))
        );
    }
}

fn example_projects() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut found = Vec::new();
    let mut dirs = vec![root];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.to_string_lossy().ends_with(".rizz.json") {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

#[test]
fn v2_duck_hits_twelve_db_floor_and_releases() {
    let mut p = Proj::new();
    let mut trigger = dc(0., 24000);
    trigger[..14400].fill(-1.);
    let key = keyed(&mut p, trigger);
    let media = p.mono(dc(0.4, 24000));
    let target = hard_left(track(vec![clip(media, 0, BEAT)])).with_solo(true);
    let patch = Patch {
        duck_from: Some(key),
        duck: Duck {
            amount_db: 12.,
            attack_ms: 3.,
            ..Duck::default()
        },
        ..Patch::default()
    };
    p.add_track(patch.apply(&target).unwrap());
    let (l, r) = render(p.compile(73), 73, 24000);
    assert!(r.iter().all(|&s| s == 0.));
    let floor = 0.4 * 10f32.powf(-12. / 20.);
    for &s in &l[12000..14400] {
        assert!((s - floor).abs() <= 1e-6, "{s} vs {floor}");
    }
    // The configured amount is a floor: no sample is reduced more deeply.
    assert!(l.iter().all(|&s| s >= floor - 1e-7 && s <= 0.4 + 1e-7));
    assert!(l[14400] > floor);
    assert!(l[23999] > floor && l[23999] < 0.4);
    // One release time constant (140 ms) recovers ~63% of the reduction.
    let expected = 0.4 * 10f32.powf(-(12. * (-1f32).exp()) / 20.);
    assert!(
        (l[21119] - expected).abs() < 5e-4,
        "{} vs {expected}",
        l[21119]
    );
    assert!(l[14400..].windows(2).all(|w| w[1] >= w[0] - 1e-7));
}

#[test]
fn v2_duck_depth_threshold_and_oversize_key_cap() {
    let mut p = Proj::new();
    let media = p.add_media(vec![dc(0.125, 24000)]);
    let key = p.add_track(track(vec![clip(media, 0, BEAT)]).with_pan(1.).unwrap());
    let target = p.mono(dc(0.4, 24000));
    let target = hard_left(track(vec![clip(target, 0, BEAT)]));
    p.add_track(target.clone());
    for (dbfs, scale) in [(0., 1f32), (-18., 10f32.powf(18. / 20.))] {
        let patch = Patch {
            duck_from: Some(key),
            duck: Duck {
                amount_db: 12.,
                full_depth_dbfs: dbfs,
                ..Duck::default()
            },
            ..Patch::default()
        };
        p.replace_track(patch.apply(&target).unwrap());
        let (l, _) = render(p.compile(64), 64, 14400);
        let reduction = 12. * (scale * 0.125).min(1.);
        let expected = 0.4 * 10f32.powf(-reduction / 20.);
        assert!(
            (l[14399] - expected).abs() < 2e-5,
            "{dbfs} dBFS: {} vs {expected}",
            l[14399]
        );
    }
    // Above-threshold keys still stop at the configured amount.
    let loud = p.mono(dc(4., 24000));
    let loud = p.add_track(track(vec![clip(loud, 0, BEAT)]).with_pan(1.).unwrap());
    for amount in [6., 12., 24.] {
        let patch = Patch {
            duck_from: Some(loud),
            duck: Duck {
                amount_db: amount,
                ..Duck::default()
            },
            ..Patch::default()
        };
        p.replace_track(patch.apply(&target).unwrap());
        let (l, _) = render(p.compile(64), 64, 14400);
        let expected = 0.4 * 10f32.powf(-amount / 20.);
        assert!(
            (l[14399] - expected).abs() < 2e-5,
            "{amount} dB: {} vs {expected}",
            l[14399]
        );
    }
}

#[test]
fn v1_and_v2_default_ducks_match_bit_for_bit() {
    let mut p = Proj::new();
    let mut trigger = dc(0., 24000);
    trigger[..2880].fill(-1.);
    trigger[9600..].fill(-1.);
    let key = keyed(&mut p, trigger);
    let mut l = dc(1., 24000);
    let mut r = dc(-0.5, 24000);
    l[9600..].fill(0.);
    r[2880..].fill(0.);
    let media = p.add_media(vec![l, r]);
    let t = track(vec![clip(media, 0, BEAT)]).with_solo(true);
    let id = p.add_track(t.clone());
    for amount in [12., 9.] {
        let legacy = Legacy {
            role: Role::Group,
            duck_from: Some(key),
            duck_db: amount,
            ..Legacy::default()
        };
        p.replace_track(legacy.apply(&t).unwrap());
        let reference = render(p.compile(113), 113, 12480);
        p.replace_track(wire_v2(p.track(id), &Patch::from(legacy)));
        bits(&reference, &render(p.compile(113), 113, 12480));
    }
}

/// Expensive four-bar parity against the frozen v1 CLI. Ignored by default:
///
/// RIZZDAW_V1_CLI=/tmp/opencode/nl1-8894eaf/rizzdaw-cli \
/// RIZZDAW_CANDIDATE_CLI=<candidate-cli> \
/// cargo test --locked -p rizz-engine --test routing_compat -- --ignored --nocapture
#[test]
#[ignore]
fn example_projects_render_identically_to_frozen_v1_cli() {
    let reference = PathBuf::from(
        std::env::var_os("RIZZDAW_V1_CLI").expect("set RIZZDAW_V1_CLI to the frozen v1 CLI"),
    );
    let candidate = PathBuf::from(
        std::env::var_os("RIZZDAW_CANDIDATE_CLI").expect("set RIZZDAW_CANDIDATE_CLI"),
    );
    let scratch = std::env::temp_dir().join(format!("rizz-routing-compat-{}", std::process::id()));
    fs::create_dir_all(&scratch).unwrap();
    let projects = example_projects();
    assert!(!projects.is_empty());
    for (i, project) in projects.iter().enumerate() {
        let reference_wav = scratch.join(format!("{i}-reference.wav"));
        let candidate_wav = scratch.join(format!("{i}-candidate.wav"));
        for (cli, out) in [(&reference, &reference_wav), (&candidate, &candidate_wav)] {
            let status = Command::new(cli)
                .arg("render")
                .arg(project)
                .arg(out)
                .args(["--range", "4", "--block", "512"])
                .status()
                .unwrap_or_else(|e| panic!("run {} on {}: {e}", cli.display(), project.display()));
            assert!(
                status.success(),
                "{} failed on {}",
                cli.display(),
                project.display()
            );
        }
        let a = fs::read(&reference_wav).unwrap();
        let b = fs::read(&candidate_wav).unwrap();
        assert!(
            a == b,
            "render differs from frozen v1 for {}",
            project.display()
        );
    }
    fs::remove_dir_all(&scratch).unwrap();
}
