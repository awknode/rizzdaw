// Appended to the pinned bench fixture by spike_pair.py.
struct Capture {
    left: Vec<f32>,
    right: Vec<f32>,
    times: Vec<u64>,
    wall_ns: u128,
}

impl Capture {
    fn new(frames: usize, block: usize) -> Self {
        Self {
            left: vec![0.0; frames],
            right: vec![0.0; frames],
            times: vec![0; frames / block],
            wall_ns: 0,
        }
    }

    fn run(&mut self, block: usize, mut callback: impl FnMut(&mut [f32], &mut [f32])) {
        let wall = Instant::now();
        for ((l, r), ns) in self
            .left
            .chunks_exact_mut(block)
            .zip(self.right.chunks_exact_mut(block))
            .zip(&mut self.times)
        {
            let start = Instant::now();
            callback(l, r);
            *ns = start.elapsed().as_nanos() as u64;
        }
        self.wall_ns = wall.elapsed().as_nanos();
    }

    fn pcm(&self) -> impl Iterator<Item = f32> + '_ {
        self.left
            .iter()
            .zip(&self.right)
            .flat_map(|(&l, &r)| [l, r])
    }

    fn stats(&mut self, block: usize, side: &str) -> String {
        let mut hash = 0xcbf29ce484222325u64;
        let mut signal = false;
        for (i, sample) in self.pcm().enumerate() {
            assert!(sample.is_finite(), "{side} nonfinite at stereo scalar {i}");
            signal |= sample != 0.0;
            for byte in sample.to_le_bytes() {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
            }
        }
        assert!(signal, "silent {side}");
        self.times.sort_unstable();
        let n = self.times.len();
        let deadline = block as u64 * 1_000_000_000 / u64::from(RATE);
        let misses = self.times.iter().filter(|&&ns| ns > deadline).count();
        let p95 = self.times[(95 * n).div_ceil(100) - 1];
        let p99 = self.times[(99 * n).div_ceil(100) - 1];
        let max = self.times[n - 1];
        let wall = self.wall_ns;
        format!(
            r#"{{"wall_ns":{wall},"callbacks":{n},"p95_ns":{p95},"p99_ns":{p99},"max_ns":{max},"deadline_ns":{deadline},"misses":{misses},"finite":true,"fnv1a64":"{hash:016x}"}}"#
        )
    }
}

fn residual(a: &Capture, b: &Capture) -> String {
    let mut first = None;
    let mut peak = 0.0f64;
    let mut squares = 0.0;
    for (i, (x, y)) in a.pcm().zip(b.pcm()).enumerate() {
        if first.is_none() && x.to_bits() != y.to_bits() {
            let frame = i / 2;
            let channel = ["L", "R"][i % 2];
            let (ax, bx) = (x.to_bits(), y.to_bits());
            first = Some(format!(
                r#"{{"frame":{frame},"channel":"{channel}","a_bits":{ax},"b_bits":{bx}}}"#
            ));
        }
        let d = f64::from(x) - f64::from(y);
        peak = peak.max(d.abs());
        squares += d * d;
    }
    let rms = (squares / (2 * a.left.len()) as f64).sqrt();
    let first = first.as_deref().unwrap_or("null");
    format!(r#"{{"first":{first},"peak":{peak:e},"rms":{rms:e}}}"#)
}

fn case(tracks: usize, block: usize, seconds: usize, spread: bool, limiter: bool) {
    let frames = seconds * RATE as usize;
    assert_eq!(frames % block, 0);
    let (mut doc, pool, latency_devices) = build_session(tracks, seconds);
    if !spread {
        let centered = doc
            .tracks()
            .iter()
            .map(|t| Arc::new((**t).clone().with_pan(0.0).unwrap()))
            .collect();
        doc = doc.with_tracks(centered);
    }
    if !limiter {
        let master = doc.master().as_ref().clone().with_devices(vec![]);
        doc = doc.with_master(Arc::new(master));
    }
    let factory = LatencyFactory(latency_devices.clone());
    let overrides = SpikeOverrides {
        latency_devices,
        ..Default::default()
    };
    for pair in 0..4 {
        let cfg = EngineConfig::new(RATE, block);
        let plan = Arc::new(compile(&doc, &pool, &factory, &NoPlugins, cfg).unwrap());
        let mut owner = OfflineRenderer::new(plan, block).unwrap();
        let engine = owner.engine_mut();
        let mut manifold = ManifoldDawBackend::compile(
            &doc,
            &pool,
            RATE,
            block,
            1,
            CompileLimits::default(),
            &overrides,
            vec![],
        )
        .unwrap();
        let mut a = Capture::new(frames, block);
        let mut b = Capture::new(frames, block);
        let mut run_a = || a.run(block, |l, r| engine.process_block(&mut [l, r], block));
        let mut run_b = || b.run(block, |l, r| manifold.process_block(l, r));
        let order = if pair % 2 == 0 {
            run_a();
            run_b();
            "AB"
        } else {
            run_b();
            run_a();
            "BA"
        };
        assert!(!engine.is_faulted());
        let a_stats = a.stats(block, "A");
        let b_stats = b.stats(block, "B");
        let diff = residual(&a, &b);
        println!(
            r#"{{"tracks":{tracks},"block":{block},"frames":{frames},"rate":{RATE},"spread":{spread},"limiter":{limiter},"pair":{pair},"order":"{order}","a":{a_stats},"b":{b_stats},"residual":{diff}}}"#
        );
    }
}

fn main() {
    for (tracks, block, seconds) in [
        (1, 256, 2),
        (2, 256, 2),
        (4, 256, 2),
        (16, 256, 30),
        (16, 128, 30),
        (32, 256, 20),
    ] {
        for spread in [false, true] {
            for limiter in [false, true] {
                case(tracks, block, seconds, spread, limiter);
            }
        }
    }
}
