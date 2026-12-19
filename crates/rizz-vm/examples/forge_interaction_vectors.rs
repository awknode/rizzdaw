//! Replay and print the canonical paired Forge interaction vectors.
//! The JSON report is host-independent scalar, rotary, direct-visual,
//! structural and accessibility evidence; consumers still test native event
//! routing separately.
use rizz_core::{DeviceId, TrackId};
use rizz_vm::forge::{Target, vectors};
use serde_json::json;

fn main() {
    let target = Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 1,
    };
    let mut reports = Vec::new();
    for vector in vectors::scalar_vectors() {
        match vectors::validate_scalar_vector(vector, target) {
            Ok(report) => reports.push(report),
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
    }
    let mut direct_reports = Vec::new();
    for vector in vectors::direct_vectors() {
        match vectors::validate_direct_vector(vector, target) {
            Ok(report) => direct_reports.push(report),
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
    }
    let mut topology_reports = Vec::new();
    for vector in vectors::topology_vectors() {
        match vectors::validate_topology_vector(vector, target) {
            Ok(report) => topology_reports.push(report),
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
    }
    let stale_apply = match vectors::validate_stale_apply_fixture(target) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    };
    let rotary = match vectors::validate_rotary_control_vectors(target) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    };
    let accessibility = match vectors::validate_accessibility_vectors(target) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "vector_count": reports.len(),
            "direct_vector_count": direct_reports.len(),
            "topology_vector_count": topology_reports.len(),
            "rotary_control_count": rotary.controls.len(),
            "accessibility_control_count": accessibility.controls.len(),
            "reports": reports,
            "direct_reports": direct_reports,
            "topology_reports": topology_reports,
            "stale_apply": stale_apply,
            "rotary": rotary,
            "accessibility": accessibility,
        }))
        .expect("serialize vector reports")
    );
}
