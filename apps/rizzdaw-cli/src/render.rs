//! Offline worker. This process's main thread owns every CLAP object; only
//! the actual render_into call below enters the allocation-free engine.

use std::collections::BTreeSet;
use std::error::Error;
use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rizz_core::{DeviceKind, Document, PluginInstanceId};
use rizz_engine::plugin_node::ClapPluginProvider;
use rizz_engine::{
    CompileIssueKind, EngineConfig, MediaProvider, OfflineRenderer, PagedRenderer,
    ProcessorFactory, compile,
};
use rizz_plugin::{CacheEntry, ScanCache};
use rizz_plugin_clap::host_service::{PluginHostEvent, PluginHostService, RestoreOutcome};

use crate::args::RenderArgs;
use crate::wav::Wav;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type RenderBlock = dyn FnMut(&mut [f32], &mut [f32]) -> Result<()>;

#[cfg(test)]
mod tests;

// Keep the callback boundary separate from plan compilation so tests can
// deliver exact batches, including callbacks during processor retirement.
trait WorkerHost {
    fn service(&self) -> &PluginHostService;
    fn poll(&mut self) -> Vec<PluginHostEvent>;
    fn restart_instance(&mut self, instance: PluginInstanceId) -> Result<()>;
}

impl WorkerHost for PluginHostService {
    fn service(&self) -> &PluginHostService {
        self
    }

    fn poll(&mut self) -> Vec<PluginHostEvent> {
        PluginHostService::poll(self)
    }

    fn restart_instance(&mut self, instance: PluginInstanceId) -> Result<()> {
        PluginHostService::restart_instance(self, instance)?;
        Ok(())
    }
}

/// A poll consumes the entire batch. Service all affected instances even if
/// one restart fails, coalescing restart + latency for the same instance.
fn poll_restarts(
    host: &mut impl WorkerHost,
    activated_latency: impl Fn(PluginInstanceId) -> Option<u32>,
) -> Result<bool> {
    let mut requested = BTreeSet::new();
    let mut result = Ok(());
    for event in host.poll() {
        let instance = match event {
            PluginHostEvent::RestartRequested { instance } => instance,
            PluginHostEvent::LatencyChanged {
                instance,
                latency_samples,
            } if activated_latency(instance) != Some(latency_samples) => instance,
            _ => continue,
        };
        if requested.insert(instance) {
            result = result.and(host.restart_instance(instance));
        }
    }
    result?;
    Ok(!requested.is_empty())
}

fn load_cache(args: &RenderArgs, doc: &Document) -> Result<ScanCache> {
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
            .ok_or(
                "Cannot locate plugin scan cache. Run scan-plugins and specify --plugin-cache.",
            )?;
        if !path.is_absolute() {
            return Err("Use an absolute path for the trusted plugin cache".into());
        }
        cache = ScanCache::load(&path)?;
        // Pin the initially trusted entries for all attempts. Never reread
        // a replaced cache or let a newly current entry affect a retry.
        cache.entries.retain(CacheEntry::is_current);
    }
    Ok(cache)
}

fn restore(cache: ScanCache, trust_instruments: bool, doc: &Document) -> Result<PluginHostService> {
    let mut host = PluginHostService::new_with_clap(cache);
    if trust_instruments {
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
        let format = if name.starts_with("vst3:") {
            "VST3"
        } else {
            "CLAP"
        };
        match report.outcome {
            RestoreOutcome::Restored => (),
            RestoreOutcome::Missing(e) => {
                return Err(format!(
                    "Unavailable {format} plugin {name}: {e}. Check installation and rescan plugins."
                )
                .into());
            }
            RestoreOutcome::StateError(e) => {
                return Err(format!("Cannot restore {format} plugin {name} state: {e}").into());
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
        host: &mut impl WorkerHost,
        doc: &Document,
        media: &dyn MediaProvider,
        processors: &dyn ProcessorFactory,
        config: EngineConfig,
    ) -> Result<bool> {
        let plan = compile(
            doc,
            media,
            processors,
            &ClapPluginProvider::new(host.service()),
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
        if poll_restarts(host, |instance| {
            doc.tracks()
                .iter()
                .flat_map(|t| t.devices())
                .chain(doc.master().devices())
                .find(|s| matches!(s.kind(), DeviceKind::Clap { instance: id, .. } if *id == instance))
                .and_then(|s| plan.device_latency(s.id()))
        })? {
            return Ok(true);
        }
        let block = config.max_block;
        // Both drivers remain on the export worker. Errors abort the staged
        // output before the supervisor's atomic publication step.
        let mut render: Box<RenderBlock> = if plan.has_paged_media() {
            let mut driver = PagedRenderer::new(plan, block, 32)?;
            eprintln!("paged export: verified WAV (32 shared pages)");
            Box::new(move |l, r| Ok(driver.render_into(l, r)?))
        } else {
            let mut driver = OfflineRenderer::new(Arc::new(plan), block)?;
            Box::new(move |l, r| {
                driver.render_into(l, r);
                // Live processing falls back to silence on a fault. Offline
                // that silence must never be committed to the exported WAV.
                if driver.engine_mut().is_faulted() {
                    return Err("Offline engine fault during resident render".into());
                }
                Ok(())
            })
        };
        let mut writer = Wav::new(&mut self.wav, config.sample_rate, self.pcm24)?;
        let (mut left, mut right) = (vec![0.; block], vec![0.; block]);
        let mut last_check = Instant::now();
        let mut percent = 0;
        self.progress.set_len(0)?;
        for start in (0..self.frames).step_by(block) {
            let n = block.min(self.frames - start);
            render(&mut left[..n], &mut right[..n])?;
            if poll_restarts(host, |_| None)? {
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
    media: &dyn MediaProvider,
    processors: &dyn ProcessorFactory,
    config: EngineConfig,
    frames: usize,
) -> Result<()> {
    let output = Output {
        wav: File::create_new(&args.output)?,
        progress: File::create_new(args.output.with_extension("progress"))?,
        cancel: args.output.with_extension("cancel"),
        frames,
        pcm24: args.pcm24,
    };
    // Import reports the aggregate fallback decision before plugin startup.
    // The supervisor retains that prefix even when the log is truncated.
    let cache = load_cache(args, doc)?;
    let mut retry = false;
    render(
        output,
        || {
            if retry && !cache.entries.iter().all(CacheEntry::is_current) {
                return Err("Plugin installation changed during export. Rescan plugins.".into());
            }
            retry = true;
            restore(cache.clone(), args.trust_instruments, doc)
        },
        doc,
        media,
        processors,
        config,
    )
}

fn render<H: WorkerHost>(
    mut output: Output,
    mut fresh_host: impl FnMut() -> Result<H>,
    doc: &Document,
    media: &dyn MediaProvider,
    processors: &dyn ProcessorFactory,
    config: EngineConfig,
) -> Result<()> {
    for _ in 0..3 {
        // Deactivation does not undo automation, counters or other plugin
        // state. Drop the retired host between attempts and restore every
        // instance from the immutable project before rendering frame zero.
        let mut host = fresh_host()?;
        let result = output.pass(&mut host, doc, media, processors, config);
        // The offline engine and all its plan Arcs are gone, even on error.
        // Retirement synchronously drains all releases. Deactivation callbacks
        // can still invalidate a finished WAV, even after the last block poll.
        let retirement = poll_restarts(&mut host, |_| None);
        if !host.service().checked_out_instances().is_empty() {
            return Err("Plugin processor not retired".into());
        }
        let retry = result?;
        let late_retry = retirement?;
        if !retry && !late_retry {
            drop(host);
            output.wav.sync_all()?;
            output.progress.set_len(100)?;
            return Ok(());
        }
    }
    Err("A plugin keeps requesting a restart. Check latency settings.".into())
}
