// Diagnostic appended only in an isolated clone after clean consumer checks.
#[test]
fn linux_staged_forge_authored_steps_match_aligned_blocks() {
    const PLUGIN: &str = "vst3:52495a5a464f52474553594e00000001";
    const EDGE: usize = 48_000;
    let path = std::path::PathBuf::from(std::env::var_os("FORGE_PROBE_BINARY").unwrap());
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(&path).unwrap(),
        status: EntryStatus::Ok {
            plugins: scan_one(&path).unwrap(),
        },
    });
    let play = |block: usize, param: u32, first: f64, last: f64| {
        let mut host = PluginHostService::new_with_clap(cache.clone());
        let id = PluginInstanceId::new();
        host.authorize_instrument(id, PLUGIN).unwrap();
        host.instantiate_with_id(PLUGIN, id).unwrap();
        assert!(host.instrument_automation_ids(id).contains(&param));
        let p = project_with_note(id, 0, 3600);
        let slot = DeviceSlot::new(
            DeviceId::new(),
            DeviceKind::Clap {
                plugin_id: PLUGIN.into(),
                plugin_name: "Forge".into(),
                instance: id,
                state: None,
            },
        );
        let steps = json!({"org.rizzdaw.live-params":{"version":1,"instance":id,"points":[
            {"tick":0,"id":param,"value":first},{"tick":1920,"id":param,"value":last}
        ]}});
        let track = p.doc.tracks()[0]
            .as_ref()
            .clone()
            .with_devices(vec![Arc::new(slot)])
            .with_passthrough(Passthrough::from_json(steps.to_string()));
        let doc = p.doc.with_tracks(vec![Arc::new(track)]);
        let plan = compile(
            &doc,
            &p.media,
            &TestFactory::default(),
            &ClapPluginProvider::new(&host),
            cfg(block),
        )
        .unwrap();
        assert!(plan.report().is_clean());
        let (l, r) = render(plan, block, 96_000);
        assert!(l.iter().chain(&r).all(|v| v.is_finite()));
        assert!(l[..EDGE].iter().any(|v| v.abs() > 0.001));
        l.into_iter()
            .zip(r)
            .map(|(a, b)| [a, b])
            .collect::<Vec<_>>()
    };
    let mut failures = Vec::new();
    for (param, first, last) in [(0x46470001, 1., 0.05), (0x46470103, 0.5, 1.)] {
        let mut aligned = None;
        for block in [64, 128, 256, 512, 1024] {
            let constant = play(block, param, first, first);
            let step = play(block, param, first, last);
            let first_change = constant.iter().zip(&step).position(|(a, b)| a != b);
            let delta =
                |(a, b): (&[f32; 2], &[f32; 2])| (a[0] - b[0]).abs().max((a[1] - b[1]).abs());
            let peak = |begin: usize, end: usize| {
                constant[begin..end]
                    .iter()
                    .zip(&step[begin..end])
                    .map(delta)
                    .fold(0., f32::max)
            };
            let pre = peak(0, EDGE);
            let post = peak(EDGE, 96_000);
            let reference = aligned.get_or_insert_with(|| step.clone());
            let mismatch = reference.iter().zip(&step).position(|(a, b)| {
                a[0].to_bits() != b[0].to_bits() || a[1].to_bits() != b[1].to_bits()
            });
            println!(
                "param={param:#x} block={block} first={first_change:?} pre={pre} post={post} aligned_mismatch={mismatch:?}"
            );
            if pre != 0. || post <= 1e-7 || mismatch.is_some() {
                failures.push((param, block));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "timing or block mismatch: {failures:?}"
    );
}
