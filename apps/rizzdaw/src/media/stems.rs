//! One worker, one undo entry. No temporary stem is published independently.
use super::*;
use crate::Session;

impl Session {
    pub(crate) fn drum_stems(
        &mut self,
        rack: &Rack,
        at: i64,
        sample: Option<Arc<[[f32; 2]]>>,
    ) -> Result<usize, String> {
        if self.busy() || self.read_only() || self.media.importing() {
            return Err("Finish editing before printing stems".into());
        }
        rack.validate()?;
        let rate = self.audio.rate();
        let tempo = self.document().tempo();
        let lanes: Vec<_> = (0..rack.pads.len())
            .filter(|&row| rack.active(row))
            .collect();
        let count = lanes.len();
        if count == 0 {
            return Err("Turn on a pad first".into());
        }
        let frames =
            (f64::from(rate) * 240.0 * f64::from(rack.bars()) / tempo.get()).ceil() as usize;
        if frames.saturating_mul(count) > 24_000_000 {
            return Err(
                "Stem print exceeds 24 million frames. Solo fewer pads and try again.".into(),
            );
        }
        let recipes = lanes
            .iter()
            .map(|&row| rack.stem(row))
            .collect::<Result<Vec<_>, _>>()?;
        let jobs = recipes.clone();
        let cache = self.audio.cache.clone();
        let peaks = self.media.peaks.clone();
        let folder = self.paths.local.join("Prints");
        let worker = thread::Builder::new()
            .name("drum-stems".into())
            .spawn(move || {
                let mut results = Vec::with_capacity(count);
                for (row, stem) in lanes.into_iter().zip(jobs) {
                    let result = (|| -> Result<Decoded, String> {
                        let frames = stem.render(tempo.get(), rate, sample.as_deref())?;
                        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
                        let path =
                            folder.join(format!("Pad {} {}.wav", row + 1, uuid::Uuid::new_v4()));
                        crate::studio::write_print(&path, &frames, rate)
                            .map_err(|e| e.to_string())?;
                        let generated = Unpublished(Some(path.clone()));
                        let options = ImportOptions {
                            media_id: None,
                            engine_rate: Some(rate),
                            peaks: Some(peaks.clone()),
                            cache: None,
                        };
                        let mut file = decode(&path, None, options, &cache)?;
                        file.generated = generated;
                        file.name = format!("Pad {:02} · {}", row + 1, stem.pads[row].sound);
                        Ok(file)
                    })();
                    let failed = result.is_err();
                    results.push(result.map_err(|e| (None, e)));
                    if failed {
                        break;
                    }
                }
                results
            })
            .map_err(|e| e.to_string())?;
        self.media.loading.push_back(Batch {
            drop: Some(DropAt::Audio {
                track: None,
                at,
                source: ImportSource::Stems(recipes, tempo),
            }),
            locate: false,
            count,
            worker,
        });
        Ok(count)
    }
}

#[test]
fn stem_print_is_one_edit_and_preserves_late_page_hits() {
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = Session::new(&crate::AppOptions {
        null_audio: true,
        paths: Some(crate::AppPaths::under(root.path())),
        ..Default::default()
    })
    .unwrap();
    let settle = |s: &mut Session| {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while s.busy() {
            assert!(std::time::Instant::now() < until);
            s.tick().unwrap();
            thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    settle(&mut s);
    let mut rack = Rack::preset("empty").unwrap();
    rack.resize(6, 32).unwrap();
    rack.pads[0].steps[0] = 127;
    rack.pads[5].page_mut(1)[9] = 121;
    assert_eq!(s.drum_stems(&rack, 960, None).unwrap(), 2);
    settle(&mut s);
    assert_eq!(s.document().tracks().len(), 2);
    let clip = &s.document().tracks()[1].clips()[0];
    assert_eq!(clip.start(), Ticks(960));
    assert_eq!(clip.length(), Ticks(7680));
    let data: serde_json::Value =
        serde_json::from_str(clip.passthrough().as_json().unwrap()).unwrap();
    let stored: Rack = serde_json::from_value(data["org.rizzdaw.rack"].clone()).unwrap();
    assert_eq!(stored.pads[5].page(1)[9], 121);
    assert!(!stored.active(0));
    s.apply(ModelAction::Undo).unwrap();
    assert!(s.document().tracks().is_empty());
}
