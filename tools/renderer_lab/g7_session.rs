//! Scratch example in manifold-project-js. Only the pinned upstream generated
//! fixture runs; the cross-build exchange must never use a user's project.
use manifold_core::custom_node::NodeRegistry;
use manifold_core::descriptor_catalog::DescriptorCatalog;
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::package::ProjectPackage;
use manifold_project_js::{
    HostCommand, ProjectJsRuntime, ScriptError, session_build_fingerprint, session_build_identity,
};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

#[path = "../tests/support/bundles.rs"]
mod bundles;

const BUNDLE: &str = bundles::GENERATIVE_BUNDLE;

fn drive(runtime: &ProjectJsRuntime, steps: usize) -> Vec<HostCommand> {
    let mut commands = Vec::new();
    for _ in 0..steps {
        assert!(runtime.begin_call("tick", &[]).unwrap().is_none());
        for last in [false, true] {
            let cmd = runtime.take_command().expect("missing tick command");
            let reply = runtime.acknowledge(cmd.id, true).unwrap();
            assert_eq!(reply.is_some(), last);
            commands.push(cmd);
        }
    }
    commands
}

fn write_new(path: &Path, bytes: &[u8]) {
    fs::File::create_new(path)
        .unwrap()
        .write_all(bytes)
        .unwrap();
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mode = args.next().expect("write | resume | refuse");
    let dir = args.next().expect("private generated exchange directory");
    assert!(args.next().is_none());
    let dir = Path::new(&dir);
    let session_path = dir.join("session.bin");
    let registry = Arc::new(NodeRegistry::new());
    let fingerprint = session_build_fingerprint();
    let saved = match mode.as_str() {
        "write" => {
            fs::create_dir(dir).unwrap();
            let project = bundles::synth_project();
            let package_json = json!({"format":"manifold.package", "schemaVersion":1,
                "packageId":"lab.synthetic", "packageVersion":"1.0",
                "control":{"language":"javascript","format":"iife","bundle":BUNDLE,
                    "sha256":sha256_hex(BUNDLE.as_bytes())},
                "state":serde_json::from_slice::<Value>(&project).unwrap()});
            let wire = serde_json::to_vec(&package_json).unwrap();
            let package = ProjectPackage::parse(&wire).unwrap();
            let copy = package.save_with_state(package.state()).unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&copy).unwrap(),
                package_json
            );
            write_new(&dir.join("package.json"), &wire);
            let catalog = DescriptorCatalog::try_build(&registry).unwrap();
            write_new(
                &dir.join("catalog.json"),
                catalog.to_canonical_json().as_bytes(),
            );
            let runtime = ProjectJsRuntime::load_with_project(BUNDLE, Some(&project)).unwrap();
            drive(&runtime, 7);
            let saved = runtime.save_session_state().unwrap().unwrap();
            write_new(&session_path, &saved);
            saved
        }
        "resume" | "refuse" => {
            let saved = fs::read(session_path).unwrap();
            assert_eq!(&saved[..8], b"MFJSSES2");
            let restored =
                ProjectJsRuntime::load_with_session_state(BUNDLE, &saved, registry.clone());
            if mode == "resume" {
                assert_eq!(&saved[40..72], &fingerprint);
                let restored = restored.unwrap();
                assert_eq!(restored.presentation().unwrap()["step"], 7);
                let fresh =
                    ProjectJsRuntime::load_with_project(BUNDLE, Some(&bundles::synth_project()))
                        .unwrap();
                drive(&fresh, 7);
                assert_eq!(drive(&fresh, 12), drive(&restored, 12));
            } else {
                let foreign: [u8; 32] = saved[40..72].try_into().unwrap();
                assert_ne!(foreign, fingerprint);
                assert!(
                    matches!(restored,Err(ScriptError::InvalidSession(msg)) if msg.contains("different build"))
                );
                let explicit = ProjectJsRuntime::load_with_session_state_checked(
                    BUNDLE, &saved, foreign, registry,
                );
                assert!(
                    matches!(explicit,Err(ScriptError::InvalidSession(msg)) if msg.contains("running build"))
                );
            }
            saved
        }
        _ => panic!("unknown mode"),
    };
    let id = session_build_identity();
    println!(
        "{}",
        json!({"mode":mode, "features":id.features, "rustc":id.rustc_version,
        "version":id.crate_version,"revision":id.vcs_rev, "source":id.source_sha256,
        "profile":id.profile, "vm":id.psychoscript_identity, "target":id.target,
        "build":fingerprint,"session_sha256":sha256_hex(&saved)})
    );
}
