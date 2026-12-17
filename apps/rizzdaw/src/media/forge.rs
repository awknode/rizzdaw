//! A verified print and its lane bank become editable together. Keep the
//! worker alive across reset so a late receipt can't race another render.
use super::*;
use rizz_core::{NativeInstrumentSlot, Track};
use rizz_engine::{DspProcessorFactory, forge_node::lanes::Lanes};
use rizz_media::import::VerifiedSnapshot;
use rizz_ui::{model::ForgeChange, vm::forge::Request};
use rizzdaw_cli::forge::{PendingPrint, ProjectForge};

// PendingPrint checks the file identity at publication. A temporary path
// substitution must not feed different bytes to the decoder in the meantime.
fn capture_print(media: &MediaRef) -> Result<VerifiedSnapshot, String> {
    // Stereo float WAV, with the same payload and header bounds as the receipt.
    let limit = media.length_frames().saturating_mul(8).min(2_u64 << 30) + 16_384;
    VerifiedSnapshot::capture(Path::new(media.path_absolute()), media, limit)
        .map_err(|e| e.to_string())
}

fn decode_print(
    snapshot: VerifiedSnapshot,
    media: &MediaRef,
    options: ImportOptions,
    cache: &MediaCache,
) -> Result<Decoded, String> {
    let output = snapshot.import(options).map_err(|e| e.to_string())?;
    finish_decode(output, Some(media), cache, false)
}

// Hold the exact cache used for decode. Reset replaces the session's cache
// before a late worker finishes. The result can also outlive the session.
struct Cached {
    cache: Arc<MediaCache>,
    unpublished: Option<MediaId>,
}

impl Drop for Cached {
    fn drop(&mut self) {
        if let Some(id) = self.unpublished {
            self.cache.evict(id);
        }
    }
}

type Output = Result<(Arc<Track>, Decoded, PendingPrint, Cached), String>;
type Touch = (TrackId, rizz_core::DeviceId, &'static str);

// Only the UI thread resolves a ticket (on close or during poll). The worker
// still owns the print, and dropping a ticket never detaches or joins it.
pub(crate) type PatchTicket = Arc<std::sync::OnceLock<PatchOutcome>>;

pub(crate) enum PatchOutcome {
    Published,
    Cancelled,
    Failed(String),
}

pub(super) struct Job {
    original: Arc<Document>,
    generation: u64,
    project: PathBuf,
    cancelled: bool,
    change: ForgeChange,
    conversion_touch: Option<Touch>,
    ticket: Option<PatchTicket>,
    worker: JoinHandle<Output>,
}

impl Job {
    pub(super) fn cancel(&mut self) {
        self.cancelled = true;
        if let Some(ticket) = &self.ticket {
            let _ = ticket.set(PatchOutcome::Cancelled);
        }
    }
}

impl Media {
    pub(crate) fn print_forge_lanes(
        &mut self,
        editor: &DocumentController,
        audio: &Audio,
        project: PathBuf,
        owner: TrackId,
        lanes: Lanes,
    ) -> Result<(), String> {
        self.start_forge(
            editor,
            audio,
            project,
            owner,
            ForgeChange::Automation,
            move |host, doc| host.automate(doc, owner, &lanes).map_err(|e| e.to_string()),
        )
    }

    pub(crate) fn print_forge_patch(
        &mut self,
        editor: &DocumentController,
        audio: &Audio,
        project: PathBuf,
        request: Request,
        convert: bool,
    ) -> Result<PatchTicket, String> {
        let target = request.target;
        let conversion_touch = request
            .last_touched
            .filter(|_| convert)
            .map(|key| (target.track, target.slot, key));
        if editor.edit_generation() != Some(target.revision) {
            return Err("The project changed. Reopen Forge to edit this track.".into());
        }
        let track = editor
            .document()
            .track(target.track)
            .ok_or("Missing Forge track")?;
        rizz_engine::freeze::ensure_editable(track)?;
        let shaper = if let Some(grit) = request.grit {
            rizzdaw_cli::forge_edit::shaper_grit(track, grit)?.and_then(|updated| {
                updated
                    .devices()
                    .iter()
                    .zip(track.devices())
                    .find_map(|(new, old)| {
                        if old == new {
                            return None;
                        }
                        Some((new.id(), new.params().get("drive_db")?))
                    })
            })
        } else {
            None
        };
        let change = ForgeChange::Patch {
            slot: target.slot,
            convert,
            shaper,
        };
        let rate = audio.rate();
        self.start_forge(
            editor,
            audio,
            project,
            target.track,
            change,
            move |host, doc| {
                if convert {
                    let slot = NativeInstrumentSlot {
                        id: target.slot,
                        enabled: true,
                        patch_json: rizzdaw_cli::forge_edit::patch(None, &request.body)?,
                    };
                    host.stage_conversion(doc, target.track, slot, rate)
                } else {
                    host.stage_patch(
                        doc,
                        target.track,
                        target.slot,
                        &request.body,
                        request.replace,
                    )
                }
                .map_err(|e| e.to_string())
            },
        )?;
        let job = self.forge.as_mut().ok_or("Missing Forge print job")?;
        job.conversion_touch = conversion_touch;
        let ticket = PatchTicket::default();
        job.ticket = Some(ticket.clone());
        Ok(ticket)
    }

    fn start_forge(
        &mut self,
        editor: &DocumentController,
        audio: &Audio,
        project: PathBuf,
        owner: TrackId,
        change: ForgeChange,
        stage: impl FnOnce(&ProjectForge<'_>, &Document) -> Result<(Document, PendingPrint), String>
        + Send
        + 'static,
    ) -> Result<(), String> {
        if self.pending() != 0 || editor.undo_stack().in_gesture() {
            return Err("Finish the current media operation or edit first".into());
        }
        let generation = editor.edit_generation().ok_or("No edit generation")?;
        let doc = audio.forge_input(editor.document());
        let path = project.clone();
        let peaks = self.peaks.clone();
        let cache = audio.cache.clone();
        let rate = audio.rate();
        #[cfg(test)]
        let fail_after_decode = self.fail_after_forge_decode.take();
        let worker = thread::Builder::new()
            .name("forge-print".into())
            .spawn(move || {
                let dsp = DspProcessorFactory::new();
                let host = ProjectForge::new(&path, &rizz_persist::NoCodec, &dsp);
                let (result, pending) = stage(&host, &doc)?;
                let track = result.track(owner).ok_or("Missing rendered track")?;
                let [wrapper] = track.clips() else {
                    return Err("Missing printed score".into());
                };
                let media = result
                    .media()
                    .get(&wrapper.media())
                    .ok_or("Missing rendered media")?;
                let snapshot = capture_print(media)?;
                let options = ImportOptions {
                    media_id: Some(media.id()),
                    engine_rate: Some(rate),
                    peaks: Some(peaks),
                    cache: None,
                };
                let mut decoded = decode_print(snapshot, media, options, &cache)?;
                let cached = Cached {
                    cache,
                    unpublished: Some(media.id()),
                };
                #[cfg(test)]
                if let Some(tx) = fail_after_decode {
                    let _ = tx.send(media.id());
                    return Err("Injected failure after Forge decode".into());
                }
                // Retain the print's verified relative path for Save As and Collect.
                decoded.media = (**media).clone();
                Ok((track.clone(), decoded, pending, cached))
            })
            .map_err(|e| e.to_string())?;
        self.forge = Some(Job {
            original: editor.document().clone(),
            generation,
            project,
            change,
            conversion_touch: None,
            ticket: None,
            cancelled: false,
            worker,
        });
        Ok(())
    }

    pub(crate) fn poll_forge(
        &mut self,
        editor: &mut DocumentController,
        audio: &mut Audio,
        project: Option<&Path>,
    ) -> Option<Touch> {
        let job = self.forge.as_mut()?;
        if project != Some(job.project.as_path())
            || editor.edit_generation() != Some(job.generation)
            || !Arc::ptr_eq(editor.document(), &job.original)
            || job.ticket.as_ref().is_some_and(|t| t.get().is_some())
        {
            job.cancel();
        }
        if !job.worker.is_finished() || editor.undo_stack().in_gesture() {
            return None;
        }
        let job = self.forge.take()?;
        let result = job
            .worker
            .join()
            .unwrap_or_else(|_| Err("Forge worker stopped".into()));
        let (track, file, pending, mut cached) = match result {
            Ok(pair) => pair,
            Err(e) => {
                if !job.cancelled {
                    if let Some(ticket) = job.ticket {
                        let _ = ticket.set(PatchOutcome::Failed(e.clone()));
                    }
                    self.notices.push(format!("Forge edit cancelled · {e}"));
                }
                return None;
            }
        };
        if job.cancelled && job.ticket.is_some() {
            // The panel was dismissed or its binding was invalidated. Drop the
            // unpublished cache and receipt without notifying a new project.
            return None;
        }
        let stale = job.cancelled || !Arc::ptr_eq(&cached.cache, &audio.cache);
        let commit = if stale {
            Err("Project changed during Forge render".into())
        } else if !pending.current() {
            Err("Forge media changed during render · original edit retained".into())
        } else {
            editor.replace_forge_print(
                &job.original,
                job.generation,
                &track,
                &file.media,
                job.change,
            )
        };
        if let Err(e) = commit {
            if let Some(ticket) = job.ticket {
                let _ = ticket.set(if stale {
                    PatchOutcome::Cancelled
                } else {
                    PatchOutcome::Failed(e.clone())
                });
            }
            self.notices.push(e);
            return None;
        }
        pending.keep();
        cached.unpublished = None;
        self.register(editor, audio, file, false, false);
        self.resample(editor.document(), audio);
        if let Some(ticket) = job.ticket {
            let _ = ticket.set(PatchOutcome::Published);
            self.notices
                .push("Forge edit applied · Undo restores the previous track.".into());
        }
        job.conversion_touch
    }

    #[cfg(test)]
    pub(crate) fn forge_ready(&self) -> bool {
        self.forge.as_ref().is_some_and(|j| j.worker.is_finished())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forge_decode_uses_verified_pcm_after_same_format_replacement() {
        let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let path = root.path().join("forge.wav");
        let write = |left: f32| {
            let mut wav = hound::WavWriter::create(
                &path,
                hound::WavSpec {
                    channels: 2,
                    sample_rate: 48_000,
                    bits_per_sample: 32,
                    sample_format: hound::SampleFormat::Float,
                },
            )
            .unwrap();
            for _ in 0..1024 {
                wav.write_sample(left).unwrap();
                wav.write_sample(-left).unwrap();
            }
            wav.finalize().unwrap();
        };
        write(0.25);
        let id = MediaId::new();
        let media = MediaRef::new(
            id,
            path.to_str().unwrap(),
            rizz_media::to_hex(&rizz_media::hash_file(&path).unwrap()),
            2,
            48_000,
            1024,
        )
        .unwrap();
        let snapshot = capture_print(&media).unwrap();
        // Replace the path before import, with no timing or scheduling dependency.
        std::fs::rename(&path, root.path().join("original.wav")).unwrap();
        write(-0.75);
        assert!(capture_print(&media).is_err());
        let cache = MediaCache::new();
        let options = ImportOptions {
            engine_rate: Some(48_000),
            ..Default::default()
        };
        let decoded = decode_print(snapshot, &media, options, &cache).unwrap();
        assert_eq!(decoded.media.content_hash(), media.content_hash());
        assert!(!decoded.bins.is_empty());
        for pcm in [cache.native(id).unwrap(), cache.get(id, 48_000).unwrap()] {
            assert_eq!(pcm.frames(), 1024);
            assert!(pcm.channels()[0].iter().all(|&v| v == 0.25));
            assert!(pcm.channels()[1].iter().all(|&v| v == -0.25));
        }
    }
}
