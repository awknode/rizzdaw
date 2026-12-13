//! Offline worker. This process's main thread owns every CLAP object; only
//! the actual render_into call below enters the allocation-free engine.

use std::error::Error;
use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rizz_core::{DeviceKind, Document};
use rizz_engine::plugin_node::ClapPluginProvider;
use rizz_engine::{
    CompileIssueKind, DspProcessorFactory, EngineConfig, MediaCacheProvider, OfflineRenderer,
    compile,
};
use rizz_plugin::{EntryStatus, FileKey, ScanCache};
use rizz_plugin_clap::host_service::{PluginHostEvent, PluginHostService, RestoreOutcome};

use crate::args::RenderArgs;
use crate::wav::Wav;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn restore(args: &RenderArgs, doc: &Document) -> Result<PluginHostService> {
    let mut cache = ScanCache::new();
    if doc
        .tracks()
        .iter()
        .flat_map(|t| t.devices())
        .chain(doc.master().devices())
        .any(|s| matches!(s.kind(), DeviceKind::Clap { .. }))
    {
        let path = args
            .plugin_cache
            .clone()
            .or_else(crate::scan::default_cache)
            .ok_or("Cannot locate CLAP scan cache. Run scan-plugins and specify --plugin-cache.")?;
        if !path.is_absolute() {
            return Err("Use an absolute path for the trusted CLAP cache".into());
        }
        cache = ScanCache::load(&path)?;
        // Do not resolve relative binaries against the working directory,
        // or load a stale or redirected entry. Only scanner results count.
        cache.entries.retain(|entry| {
            let path = &entry.key.path;
            matches!(&entry.status, EntryStatus::Ok { plugins } if plugins.iter().all(|p| &p.path == path))
                && path.is_absolute()
                && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("clap"))
                && FileKey::from_file(path).is_ok_and(|key| key == entry.key)
        });
    }
    let mut host = PluginHostService::new_with_clap(cache);
    if args.trust_instruments {
        for track in doc.tracks() {
            if let Some(slot) = track.devices().first()
                && let DeviceKind::Clap {
                    instance,
                    plugin_id,
                    ..
                } = slot.kind()
                && host
                    .cache()
                    .plugins()
                    .any(|d| d.is_instrument && d.id == *plugin_id)
            {
                host.authorize_instrument(*instance, plugin_id)?;
            }
        }
    }
    for report in host.restore_instances_from_document(doc) {
        let name = host.instance_plugin_id(report.instance).unwrap_or_default();
        match report.outcome {
            RestoreOutcome::Restored => (),
            RestoreOutcome::Missing(e) => {
                return Err(format!(
                    "Unavailable CLAP plugin {name}: {e}. Check installation and rescan plugins."
                )
                .into());
            }
            RestoreOutcome::StateError(e) => {
                return Err(format!("Cannot restore CLAP plugin {name} state: {e}").into());
            }
        }
    }
    Ok(host)
}

struct Output {
    wav: File,
    progress: File,
    cancel: PathBuf,
    frames: usize,
    pcm24: bool,
}

impl Output {
    /// True requests a fresh plan. Never splice uncompensated audio or a
    /// transitional (bypassed) plan into an export after a latency change.
    fn pass(
        &mut self,
        host: &mut PluginHostService,
        doc: &Document,
        media: &MediaCacheProvider,
        config: EngineConfig,
    ) -> Result<bool> {
        let plan = compile(
            doc,
            media,
            &DspProcessorFactory,
            &ClapPluginProvider::new(host),
            config,
        )?;
        for warning in &plan.report().warnings {
            if matches!(
                warning.kind,
                CompileIssueKind::DeviceUnavailable | CompileIssueKind::MediaUnavailable
            ) {
                return Err(warning.message.clone().into());
            }
            eprintln!("compile warning: {}", warning.message);
        }
        // CLAP allows latency notifications during activation. If the plan
        // already queried that exact latency, restarting would loop forever.
        for event in host.poll() {
            let instance = match event {
                PluginHostEvent::RestartRequested { instance } => instance,
                PluginHostEvent::LatencyChanged {
                    instance,
                    latency_samples,
                } => {
                    let slot = doc
                        .tracks()
                        .iter()
                        .flat_map(|t| t.devices())
                        .chain(doc.master().devices())
                        .find(|s| {
                            matches!(s.kind(),
                            DeviceKind::Clap { instance: id, .. } if *id == instance)
                        });
                    if slot.and_then(|s| plan.device_latency(s.id())) == Some(latency_samples) {
                        continue;
                    }
                    instance
                }
                _ => continue,
            };
            host.restart_instance(instance)?;
            return Ok(true);
        }
        let block = config.max_block;
        let mut renderer = OfflineRenderer::new(Arc::new(plan), block)?;
        let mut writer = Wav::new(&mut self.wav, config.sample_rate, self.pcm24)?;
        let (mut left, mut right) = (vec![0.; block], vec![0.; block]);
        let mut last_check = Instant::now();
        let mut percent = 0;
        self.progress.set_len(0)?;
        for start in (0..self.frames).step_by(block) {
            let n = block.min(self.frames - start);
            renderer.render_into(&mut left[..n], &mut right[..n]);
            let mut restart = false;
            for event in host.poll() {
                if let PluginHostEvent::RestartRequested { instance }
                | PluginHostEvent::LatencyChanged { instance, .. } = event
                {
                    host.restart_instance(instance)?;
                    restart = true;
                }
            }
            if restart {
                return Ok(true);
            }
            writer.write(&left[..n], &right[..n])?;
            let complete = ((start + n) as u64 * 100 / self.frames as u64).min(99);
            if complete != percent || last_check.elapsed() >= Duration::from_millis(30) {
                if self.cancel.try_exists()? {
                    return Err("Export cancelled".into());
                }
                if complete != percent {
                    self.progress.set_len(complete)?;
                    percent = complete;
                }
                last_check = Instant::now();
            }
        }
        writer.finish()?;
        Ok(false)
    }
}

pub fn run(
    args: &RenderArgs,
    doc: &Document,
    media: &MediaCacheProvider,
    config: EngineConfig,
    frames: usize,
) -> Result<()> {
    let mut output = Output {
        wav: File::create_new(&args.output)?,
        progress: File::create_new(args.output.with_extension("progress"))?,
        cancel: args.output.with_extension("cancel"),
        frames,
        pcm24: args.pcm24,
    };
    let mut host = restore(args, doc)?;
    for _ in 0..3 {
        let result = output.pass(&mut host, doc, media, config);
        // The offline engine and all its plan Arcs are gone, even on error.
        // Retirement is synchronous here: one poll drains all releases.
        let _ = host.poll();
        if !host.checked_out_instances().is_empty() {
            return Err("CLAP processor not retired".into());
        }
        if !result? {
            drop(host);
            output.wav.sync_all()?;
            output.progress.set_len(100)?;
            return Ok(());
        }
    }
    Err("A CLAP plugin keeps requesting a restart. Check latency settings.".into())
}
