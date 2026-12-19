//! Offline worker. forge_lab.py binds the consumer, binary and analysis identities.
#[path = "lab/performance.rs"]
mod performance;
#[path = "lab/portable.rs"]
mod portable;
use hound::{SampleFormat, WavSpec, WavWriter};
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::forge::presets;
use rizz_engine::{alloc_guard, forge_node::ForgeNode, forge_patch::RecipeBanks};
use serde_json::{Value, json};
use std::{env, error::Error, fs::OpenOptions, io::BufWriter, time::Instant};

#[global_allocator]
static ALLOC: alloc_guard::CountingAllocator = alloc_guard::CountingAllocator;

#[derive(Default)]
struct Trace(Vec<(usize, u64)>);

impl Trace {
    fn measure(&mut self, n: usize, render: impl FnOnce()) {
        let clock = Instant::now();
        let ((), calls) = alloc_guard::count_allocations(render);
        let elapsed = clock.elapsed().as_nanos() as u64;
        assert_eq!(calls, 0, "live callback allocated");
        self.0.push((n, elapsed));
    }

    fn summary(&self, hz: u32) -> Value {
        let mut wall: Vec<_> = self.0.iter().map(|x| x.1).collect();
        wall.sort_unstable();
        let at = |p: usize| wall[(p * wall.len()).div_ceil(100) - 1];
        let late = self
            .0
            .iter()
            .filter(|&&(n, ns)| ns * u64::from(hz) > n as u64 * 1_000_000_000)
            .count();
        json!({"callbacks":wall.len(),"allocations":0,"late":late,"wall_ns":wall.iter().sum::<u64>(),
            "p50_ns":at(50),"p95_ns":at(95),"p99_ns":at(99),"worst_ns":at(100)})
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().collect();
    if args.len() != 6 {
        return Err("expected PROGRAM FIXTURE HZ BLOCK NEW.wav".into());
    }
    let index: usize = args[1].parse()?;
    let fixture = &args[2];
    let hz: u32 = args[3].parse()?;
    let block: usize = args[4].parse()?;
    if !matches!(hz, 44100 | 48000 | 88200 | 96000) || !(1..=2048).contains(&block) {
        return Err("unsupported configuration".into());
    }
    assert!(alloc_guard::is_installed());
    assert_eq!(presets::ALL.len(), 128);
    let preset = presets::ALL.get(index).ok_or("invalid program")?;
    let raw = preset.patch_json();
    let patch = RecipeBanks::default().bind(&raw)?;
    let recipe: Value = serde_json::from_str(&raw)?;
    let filters:Vec<_>=patch.filters.iter().zip(patch.filter_enabled).enumerate().map(|(i,(f,enabled))|
        json!({"enabled":enabled,"recipe_mode":recipe["set"][format!("filter{}.mode",i+1)],"cascade":f.cascade,"cutoff":f.cutoff_hz,"resonance":f.resonance})).collect();
    let voices = patch.voices.polyphony;
    use rizz_dsp::forge::voice::Mode;
    let mode = match patch.voices.mode {
        Mode::Poly => "poly",
        Mode::Mono => "mono",
        Mode::Legato => "legato",
    };
    let schedule: Value = serde_json::from_str(&performance::schedule(hz, fixture))?;
    let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), hz).unwrap();
    let notes = performance::compiled(hz, fixture)?;
    let mut node = ForgeNode::prepare(map, patch, &notes).map_err(|e| format!("{e:?}"))?;
    let mut trace = Trace::default();
    let (left, right) = performance::performance(&mut node, hz, block, fixture, &mut trace);
    assert_eq!(node.invalid_samples(), 0);
    let spec = WavSpec {
        channels: 2,
        sample_rate: hz,
        bits_per_sample: 32,
        sample_format: SampleFormat::Float,
    };
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&args[5])?;
    let mut wav = WavWriter::new(BufWriter::new(file), spec)?;
    for (l, r) in left.into_iter().zip(right) {
        wav.write_sample(l)?;
        wav.write_sample(r)?;
    }
    wav.finalize()?;
    println!(
        "{}",
        json!({"program":index,"name":preset.name,"bank":preset.bank,"key_range":preset.key_range,
        "recipe_blake3":blake3::hash(raw.as_bytes()).to_hex().as_str(),"filters":filters,"mode":mode,"polyphony":voices,
        "schedule":schedule,"block":block,"pending_tail":node.has_pending_tail(),"invalid":node.invalid_samples(),"timing":trace.summary(hz)})
    );
    Ok(())
}
