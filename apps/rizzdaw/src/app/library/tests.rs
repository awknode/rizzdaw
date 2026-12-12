use super::*;
use rizzdaw_cli::Staging;
use std::fs;

#[test]
fn recursive_scan_ignores_links_and_caps_depth() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let root = dir.path();
    let nested = root.join("Set/Drums");
    fs::create_dir_all(&nested).unwrap();
    fs::write(nested.join("Kick.WAV"), []).unwrap();
    fs::write(root.join("snare.FlAc"), []).unwrap();
    fs::write(root.join("notes.txt"), []).unwrap();
    fs::create_dir(root.join("fake.ogg")).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root, nested.join("loop")).unwrap();
        std::os::unix::fs::symlink(root.join("snare.FlAc"), root.join("link.wav")).unwrap();
    }
    let cancel = AtomicBool::default();
    let found = index::scan(root, &cancel).unwrap();
    assert_eq!(found.samples.len(), 2);
    assert_eq!(Path::new(&found.samples[0].path), nested.join("Kick.WAV"));
    assert!(!found.partial);
    let deep = root.join("d/".repeat(13));
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("hidden.mp3"), []).unwrap();
    let capped = index::scan(root, &cancel).unwrap();
    assert!(capped.partial);
    assert_eq!(capped.samples.len(), 2);
    cancel.store(true, Relaxed);
    assert!(index::scan(root, &cancel).is_err());
}

fn wait<T>(worker: &Latest<T>) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !worker.running.as_ref().unwrap().is_finished() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn completed_scan_cannot_replace_newer_folder() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let next = dir.path().join("new");
    fs::create_dir(&next).unwrap();
    fs::write(dir.path().join("old.wav"), []).unwrap();
    fs::write(next.join("new.wav"), []).unwrap();
    let mut library = Library::new(Some(dir.path()));
    let ctx = egui::Context::default();
    library.poll(&ctx, true, true).unwrap();
    wait(&library.scan);
    library.refresh(&next);
    library.poll(&ctx, true, true).unwrap();
    assert!(library.view.samples.is_empty());
    wait(&library.scan);
    library.poll(&ctx, true, true).unwrap();
    assert_eq!(library.view.samples.len(), 1);
    assert!(library.view.samples[0].path.ends_with("new.wav"));
}

#[test]
fn preview_boundaries_stop_and_null_audio() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let path = dir.path().join("test.wav");
    let mut writer = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            sample_rate: 8000,
            channels: 1,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for _ in 0..56000 {
        writer.write_sample(16384i16).unwrap();
    }
    writer.finalize().unwrap();
    let audio = decode(&path, &AtomicBool::default()).unwrap();
    assert_eq!(audio.frames.len(), 48000);
    assert_eq!(audio.frames[0], [0.25; 2]);
    assert!(decode(&path, &AtomicBool::new(true)).is_err());
    let mut library = Library::new(None);
    let ctx = egui::Context::default();
    let name = path.to_str().unwrap().to_owned();
    library.preview(name.clone(), true);
    assert!(library.decode.pending.is_none());
    for null in [false, true] {
        library.preview(name.clone(), false);
        library.poll(&ctx, false, true).unwrap();
        wait(&library.decode);
        if !null {
            library.stop();
        }
        library.poll(&ctx, null, true).unwrap();
        assert!(library.view.preview.is_none());
        assert!(library.player.position().is_none());
    }
    fs::File::create(&path)
        .unwrap()
        .set_len(8 * 1024 * 1024 + 1)
        .unwrap();
    assert!(
        decode(&path, &AtomicBool::default())
            .err()
            .unwrap()
            .contains("8 MiB")
    );
}
