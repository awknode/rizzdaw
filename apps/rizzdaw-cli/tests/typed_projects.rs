//! T-164: exercise all checked-in projects with the same codec as the CLI.
use rizz_core::BuiltinKind;
use rizz_persist::{DescriptorCodec, Extensions, FileFormat, decode_any, encode, open_project};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

fn codec() -> DescriptorCodec {
    let tables = BuiltinKind::ALL
        .iter()
        .map(|&k| (k, rizz_dsp::builtin_params(k)))
        .collect::<Vec<_>>();
    DescriptorCodec {
        tables: tables.leak(),
    }
}

fn projects() -> Vec<PathBuf> {
    fn walk(path: &Path, output: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(path).unwrap() {
            let file = entry.unwrap();
            let name = file.file_name();
            let name = name.to_string_lossy();
            if file.file_type().unwrap().is_dir() {
                walk(&file.path(), output);
            } else if name.ends_with(".rizz")
                || name.ends_with(".rizz.json")
                || name.starts_with("v0-synthetic")
            {
                output.push(file.path());
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut paths = Vec::new();
    walk(&root.join("examples"), &mut paths);
    walk(&root.join("tests/fixtures/projects"), &mut paths);
    paths.sort();
    assert!(paths.len() >= 24);
    paths
}

#[test]
fn legacy_and_examples_preserve_the_entire_snapshot_in_both_formats() {
    let codec = codec();
    for path in projects() {
        let loaded = open_project(&path, &codec).unwrap();
        assert!(!loaded.read_only, "{}", path.display());
        rizz_engine::arrangement::validate_graph(&loaded.document).unwrap();
        for format in [FileFormat::Json, FileFormat::Rizz] {
            let out = encode(&loaded.document, &Extensions::default(), &codec, format).unwrap();
            let reopened = decode_any(&out, &codec).unwrap();
            assert_eq!(reopened.source_schema_version, 2);
            assert!(loaded.document == reopened.document, "{}", path.display());
            assert!(
                loaded.extensions == reopened.extensions,
                "{}",
                path.display()
            );
            assert_eq!(loaded.warnings, reopened.warnings);
        }
    }
}

/// Long-running; optionally point RIZZ_T164_BASE at a pre-change CLI.
#[test]
#[ignore = "renders the full factory and showcase library"]
fn migrated_examples_render_byte_identically() {
    let current = env!("CARGO_BIN_EXE_rizzdaw-cli");
    let before = std::env::var_os("RIZZ_T164_BASE").unwrap_or_else(|| current.into());
    let dir = std::env::temp_dir().join(format!("typed-{}", rizz_core::ProjectId::new()));
    fs::create_dir(&dir).unwrap();
    let codec = codec();
    for path in projects()
        .into_iter()
        .filter(|p| p.starts_with(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")))
    {
        let loaded = open_project(&path, &codec).unwrap();
        let mut doc = (*loaded.document).clone();
        for media in loaded.document.media().values() {
            let abs = path
                .parent()
                .unwrap()
                .join(media.path_relative().unwrap())
                .canonicalize()
                .unwrap();
            doc = doc.with_media(Arc::new(
                (**media)
                    .clone()
                    .with_path_relative(None)
                    .with_path_absolute(abs.to_string_lossy()),
            ));
        }
        let upgraded = dir.join("upgraded.rizz");
        fs::write(
            &upgraded,
            encode(&doc, &Extensions::default(), &codec, FileFormat::Rizz).unwrap(),
        )
        .unwrap();
        let render = |cli: &std::ffi::OsStr, project: &Path| {
            let wav = dir.join("output.wav");
            let result = Command::new(cli)
                .arg("render")
                .arg(project)
                .arg(&wav)
                .args(["--rate", "48000", "--block", "512", "--pcm24"])
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}: {}",
                project.display(),
                String::from_utf8_lossy(&result.stderr)
            );
            let bytes = fs::read(&wav).unwrap();
            fs::remove_file(wav).unwrap();
            bytes
        };
        assert!(
            render(&before, &path) == render(current.as_ref(), &upgraded),
            "{}",
            path.display()
        );
        println!("identical: {}", path.display());
    }
    fs::remove_dir_all(dir).unwrap();
}
