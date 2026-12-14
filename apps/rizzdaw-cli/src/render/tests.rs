use super::*;
use rizz_core::{ProjectId, ProjectMeta};
use rizz_engine::MediaCacheProvider;
use rizz_media::MediaCache;
use rizzdaw_cli::Staging;
use std::collections::VecDeque;

// One block per pass: activation, block, retirement (no block on an
// activation retry). Exercise real compilation, rendering and staged files.
struct Script {
    host: PluginHostService,
    batches: VecDeque<Vec<PluginHostEvent>>,
    restarted: Vec<PluginInstanceId>,
    fails: Option<PluginInstanceId>,
    progress: PathBuf,
}

impl WorkerHost for &mut Script {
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

fn exercise(batches: Vec<Vec<PluginHostEvent>>, success: bool) -> Vec<PluginInstanceId> {
    let staging = Staging::new(&std::env::temp_dir()).unwrap();
    let wav = staging.path().join("mix.wav");
    let mut script = Script {
        host: PluginHostService::new_with_clap(ScanCache::new()),
        batches: batches.into(),
        restarted: Vec::new(),
        fails: None,
        progress: wav.with_extension("progress"),
    };
    let output = Output {
        wav: File::create_new(&wav).unwrap(),
        progress: File::create_new(&script.progress).unwrap(),
        cancel: wav.with_extension("cancel"),
        frames: 64,
        pcm24: false,
    };
    let doc = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Restart",
        "2026-12-12T00:00:00Z",
        "1.0.0",
    ));
    let result = render(
        output,
        &mut script,
        &doc,
        &MediaCacheProvider::new(Arc::new(MediaCache::new())),
        EngineConfig::new(48_000, 64),
    );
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
    let mut script = Script {
        host: PluginHostService::new_with_clap(ScanCache::new()),
        batches: VecDeque::from([vec![latency(a)], vec![restart(a), latency(b)]]),
        restarted: Vec::new(),
        fails: Some(a),
        progress,
    };
    assert!(!poll_restarts(&mut &mut script, |_| Some(64)).unwrap());
    let err = poll_restarts(&mut &mut script, |_| Some(32)).unwrap_err();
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
