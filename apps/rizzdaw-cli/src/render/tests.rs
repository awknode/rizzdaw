use super::*;
use rizz_core::{MediaRef, ProjectId, ProjectMeta, Rgb, Track, TrackId};
use rizz_engine::{MediaBuffer, MediaCacheProvider};
use rizz_media::MediaCache;
use rizzdaw_cli::Staging;
use std::cell::{RefCell, RefMut};
use std::collections::VecDeque;

mod live_midi;

// One block per pass: activation, block, retirement (no block on an
// activation retry). Exercise real compilation, rendering and staged files.
struct Script {
    host: PluginHostService,
    batches: VecDeque<Vec<PluginHostEvent>>,
    restarted: Vec<PluginInstanceId>,
    fails: Option<PluginInstanceId>,
    progress: PathBuf,
}

impl WorkerHost for RefMut<'_, Script> {
    fn service(&self) -> &PluginHostService {
        &self.host
    }

    fn poll(&mut self) -> Vec<PluginHostEvent> {
        assert!(std::fs::metadata(&self.progress).unwrap().len() < 100);
        self.batches.pop_front().expect("unexpected extra poll")
    }

    fn restart_instance(&mut self, instance: PluginInstanceId) -> Result<()> {
        self.restarted.push(instance);
        if self.fails == Some(instance) {
            return Err("restart failed".into());
        }
        Ok(())
    }
}

fn output(staging: &Staging) -> Output {
    let wav = staging.path().join("mix.wav");
    Output {
        wav: File::create_new(&wav).unwrap(),
        progress: File::create_new(wav.with_extension("progress")).unwrap(),
        cancel: wav.with_extension("cancel"),
        frames: 64,
        pcm24: false,
    }
}

fn document() -> Document {
    Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Restart",
        "2026-12-12T00:00:00Z",
        "1.0.0",
    ))
}

fn exercise(batches: Vec<Vec<PluginHostEvent>>, success: bool) -> Vec<PluginInstanceId> {
    let staging = Staging::new(&std::env::temp_dir()).unwrap();
    let wav = staging.path().join("mix.wav");
    let script = RefCell::new(Script {
        host: PluginHostService::new_with_clap(ScanCache::new()),
        batches: batches.into(),
        restarted: Vec::new(),
        fails: None,
        progress: wav.with_extension("progress"),
    });
    let result = render(
        output(&staging),
        || Ok(script.borrow_mut()),
        &document(),
        &MediaCacheProvider::new(Arc::new(MediaCache::new())),
        &rizz_engine::DspProcessorFactory,
        EngineConfig::new(48_000, 64),
    );
    let script = script.into_inner();
    let progress = std::fs::metadata(script.progress).unwrap().len();
    if success {
        result.unwrap();
        assert_eq!(progress, 100);
        assert_eq!(hound::WavReader::open(wav).unwrap().duration(), 64);
    } else {
        assert!(progress < 100, "invalid pass marked complete");
        assert!(result.unwrap_err().to_string().contains("restart"));
    }
    assert!(script.batches.is_empty(), "worker skipped callbacks");
    script.restarted
}

fn restart(instance: PluginInstanceId) -> PluginHostEvent {
    PluginHostEvent::RestartRequested { instance }
}

fn latency(instance: PluginInstanceId) -> PluginHostEvent {
    PluginHostEvent::LatencyChanged {
        instance,
        latency_samples: 64,
    }
}

#[test]
fn matching_activation_latency_is_ignored_but_restart_errors_do_not_skip_peers() {
    let staging = Staging::new(&std::env::temp_dir()).unwrap();
    let progress = staging.path().join("mix.progress");
    File::create_new(&progress).unwrap();
    let a = PluginInstanceId::new();
    let b = PluginInstanceId::new();
    let script = RefCell::new(Script {
        host: PluginHostService::new_with_clap(ScanCache::new()),
        batches: VecDeque::from([vec![latency(a)], vec![restart(a), latency(b)]]),
        restarted: Vec::new(),
        fails: Some(a),
        progress,
    });
    let mut script = script.borrow_mut();
    assert!(!poll_restarts(&mut script, |_| Some(64)).unwrap());
    let err = poll_restarts(&mut script, |_| Some(32)).unwrap_err();
    assert_eq!(err.to_string(), "restart failed");
    assert_eq!(script.restarted, [a, b]);
}

#[test]
fn activation_services_every_instance_before_retry() {
    let a = PluginInstanceId::new();
    let b = PluginInstanceId::new();
    let batches = vec![
        vec![restart(a), latency(a), latency(b)],
        vec![PluginHostEvent::RestartReady { instance: a }],
        vec![],
        vec![],
        vec![],
    ];
    assert_eq!(exercise(batches, true), [a, b]);
}

#[test]
fn block_restart_does_not_mask_a_retirement_request() {
    let a = PluginInstanceId::new();
    let b = PluginInstanceId::new();
    let batches = vec![
        vec![],
        vec![restart(a)],
        vec![latency(b)],
        vec![],
        vec![],
        vec![],
    ];
    assert_eq!(exercise(batches, true), [a, b]);
}

#[test]
fn late_restart_and_latency_invalidate_the_finished_wav() {
    let a = PluginInstanceId::new();
    let b = PluginInstanceId::new();
    let batches = vec![
        vec![],
        vec![],
        vec![
            PluginHostEvent::ProcessorReleased { instance: a },
            restart(a),
        ],
        vec![],
        vec![],
        vec![latency(b)],
        vec![],
        vec![],
        vec![],
    ];
    assert_eq!(exercise(batches, true), [a, b]);
}

#[test]
fn repeated_retirement_requests_exhaust_three_attempts_without_completion() {
    let a = PluginInstanceId::new();
    let batches = (0..3)
        .flat_map(|_| [vec![], vec![], vec![restart(a)]])
        .collect();
    assert_eq!(exercise(batches, false), [a; 3]);
}

#[test]
fn failed_restore_cannot_promote_a_finished_but_invalidated_pass() {
    let staging = Staging::new(&std::env::temp_dir()).unwrap();
    let progress = staging.path().join("mix.progress");
    let script = RefCell::new(Script {
        host: PluginHostService::new_with_clap(ScanCache::new()),
        batches: VecDeque::from([vec![], vec![], vec![restart(PluginInstanceId::new())]]),
        restarted: Vec::new(),
        fails: None,
        progress: progress.clone(),
    });
    let mut first = Some(script.borrow_mut());
    let result = render(
        output(&staging),
        || first.take().ok_or_else(|| "restore failed".into()),
        &document(),
        &MediaCacheProvider::new(Arc::new(MediaCache::new())),
        &rizz_engine::DspProcessorFactory,
        EngineConfig::new(48_000, 64),
    );
    assert_eq!(result.unwrap_err().to_string(), "restore failed");
    assert_eq!(std::fs::metadata(progress).unwrap().len(), 99);
}

// The engine catches a panic in a resident buffer and substitutes silence.
// Exercise that real fault path, not an error returned by a fake driver.
struct FaultyMedia;

impl MediaProvider for FaultyMedia {
    fn decoded(&self, _: &MediaRef, _: u32) -> Option<Arc<dyn MediaBuffer>> {
        Some(Arc::new(Self))
    }
}

impl MediaBuffer for FaultyMedia {
    fn channel_count(&self) -> usize {
        1
    }
    fn frames(&self) -> usize {
        128
    }
    fn channel(&self, _: usize) -> &[f32] {
        panic!("injected resident read fault")
    }
}

#[test]
fn resident_engine_fault_never_completes_the_staged_wav() {
    use rizz_core::document::Blake3Hex;
    use rizz_core::{Clip, ClipId, MediaId, Ticks};

    let staging = Staging::new(&std::env::temp_dir()).unwrap();
    let id = MediaId::new();
    let source = MediaRef::new(
        id,
        "/fixture.wav",
        Blake3Hex::new("0".repeat(64)).unwrap(),
        1,
        48_000,
        128,
    )
    .unwrap();
    let clip = Clip::new(ClipId::new(), id, Ticks(0), Ticks(4)).unwrap();
    let track = Track::new(TrackId::new(), "Fault", Rgb::new(1, 2, 3)).with_clip(Arc::new(clip));
    let doc = document()
        .with_media(Arc::new(source))
        .with_track(Arc::new(track));
    let result = render(
        output(&staging),
        || restore(ScanCache::new(), false, &doc),
        &doc,
        &FaultyMedia,
        &rizz_engine::DspProcessorFactory,
        EngineConfig::new(48_000, 64),
    );
    assert!(result.unwrap_err().to_string().contains("fault"));
    assert_eq!(
        std::fs::metadata(staging.path().join("mix.progress"))
            .unwrap()
            .len(),
        0
    );
}

// Capture the real plugin state at activation, after processing, and at
// retirement. Only the late restart notice is injected.
struct ObservedHost<'a> {
    host: PluginHostService,
    instance: PluginInstanceId,
    observations: &'a RefCell<Vec<(u64, f64)>>,
}

impl WorkerHost for ObservedHost<'_> {
    fn service(&self) -> &PluginHostService {
        &self.host
    }

    fn poll(&mut self) -> Vec<PluginHostEvent> {
        let mut events = self.host.poll();
        let blob = self.host.capture_state(self.instance).unwrap().unwrap();
        let state = rizz_test_plugin::decode_state(&blob).unwrap();
        let mut seen = self.observations.borrow_mut();
        seen.push((state.counter, state.gain));
        if seen.len() == 3 {
            assert!(
                events
                    .iter()
                    .any(|e| matches!(e, PluginHostEvent::ProcessorReleased { .. }))
            );
            events.push(restart(self.instance));
        }
        events
    }

    fn restart_instance(&mut self, instance: PluginInstanceId) -> Result<()> {
        self.host.restart_instance(instance)?;
        Ok(())
    }
}

#[test]
fn late_retry_restores_saved_clap_state_before_replaying_automation() {
    use rizz_core::document::Blob;
    use rizz_core::{DeviceId, DeviceSlot};
    use rizz_engine::automation::{Lane, Lanes, Parameter, Point, Shape};
    use rizz_plugin::{EntryStatus, FileKey};
    use rizz_test_plugin::{PARAM_GAIN, PLUGIN_ID, PLUGIN_NAME};
    use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};

    let staging = Staging::new(&std::env::temp_dir()).unwrap();
    let target = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/rizz-test-plugin-build/normal");
    assert!(
        std::process::Command::new(env!("CARGO"))
            .args([
                "build",
                "--quiet",
                "--locked",
                "-p",
                "rizz-test-plugin",
                "--lib",
                "--target-dir"
            ])
            .arg(&target)
            .status()
            .unwrap()
            .success()
    );
    let library = target
        .join("debug")
        .join(format!("{DLL_PREFIX}rizz_test_plugin{DLL_SUFFIX}"));
    let path = staging.path().join("gain.clap");
    std::fs::copy(library, &path).unwrap();
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(&path).unwrap(),
        status: EntryStatus::Ok {
            plugins: rizz_plugin_clap::scan_one(&path).unwrap(),
        },
    });
    let mut host = PluginHostService::new_with_clap(cache.clone());
    let instance = host.instantiate(PLUGIN_ID).unwrap();
    host.set_param(instance, PARAM_GAIN, 0.75).unwrap();
    let saved = host.capture_state(instance).unwrap().unwrap();
    drop(host);
    let device = DeviceId::new();
    let slot = DeviceSlot::new(
        device,
        DeviceKind::Clap {
            instance,
            plugin_id: PLUGIN_ID.into(),
            plugin_name: PLUGIN_NAME.into(),
            state: Some(Blob::new(saved)),
        },
    );
    let track =
        Track::new(TrackId::new(), "Gain", Rgb::new(1, 2, 3)).with_devices(vec![Arc::new(slot)]);
    let mut lanes = Lanes::default();
    lanes.lanes.push(Lane {
        device,
        parameter: Parameter::Plugin {
            plugin_id: PLUGIN_ID.into(),
            id: PARAM_GAIN,
        },
        points: vec![Point {
            tick: 0,
            value: 0.25,
            shape: Shape::Step,
        }],
    });
    let data = lanes.apply(&track).unwrap();
    let doc = document().with_track(Arc::new(track.with_passthrough(data)));
    let observations = RefCell::new(Vec::new());
    render(
        output(&staging),
        || {
            Ok(ObservedHost {
                host: restore(cache.clone(), false, &doc)?,
                instance,
                observations: &observations,
            })
        },
        &doc,
        &MediaCacheProvider::new(Arc::new(MediaCache::new())),
        &rizz_engine::DspProcessorFactory,
        EngineConfig::new(48_000, 64),
    )
    .unwrap();
    let pass = [(0, 0.75), (1, 0.25), (1, 0.25)];
    assert_eq!(observations.into_inner(), pass.repeat(2));
}
