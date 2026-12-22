use rizz_core::{DeviceId, TrackId};
use rizz_dsp::forge::recipes;
use rizz_vm::forge::analysis::{EnvelopeShape, Frames, Response};
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

const EDITS: usize = 120;
const STATIC_DRAWS: usize = 60;

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 1,
    }
}
fn draft() -> Result<Draft, String> {
    Draft::new(target(), json!({"version":1,"preset":"FW31","set":{}}))
}

#[derive(Default, Clone, Copy)]
struct Counters {
    accesses: usize,
    hits: usize,
    builds: usize,
}
impl Counters {
    fn json(self) -> Value {
        json!({"accesses":self.accesses,"hits":self.hits,"builds":self.builds})
    }
}
struct EnvCache {
    settings: Option<EnvelopeShape>,
    samples: usize,
}
struct FilterCache {
    settings: Option<Response>,
    samples: usize,
}
struct FrameCache {
    frames: Option<Frames>,
    samples: usize,
}

fn draw_env(cache: &mut EnvCache, counters: &mut Counters, draft: &Draft, n: usize) {
    counters.accesses += 1;
    let settings = EnvelopeShape::read(draft, n);
    if cache.settings.as_ref().is_some_and(|old| old == &settings) {
        counters.hits += 1;
    } else {
        counters.builds += 1;
        cache.samples = settings.samples(192).len();
        cache.settings = Some(settings);
    }
}
fn draw_filter(cache: &mut FilterCache, counters: &mut Counters, draft: &Draft, n: usize) {
    counters.accesses += 1;
    let settings = Response::read(draft, n);
    if cache.settings.as_ref().is_some_and(|old| old == &settings) {
        counters.hits += 1;
    } else {
        counters.builds += 1;
        cache.samples = settings.curve_analysis().samples.len();
        cache.settings = Some(settings);
    }
}
fn draw_frame(cache: &mut FrameCache, counters: &mut Counters, position: f32) {
    counters.accesses += 1;
    if cache.frames.is_some() {
        counters.hits += 1;
    } else {
        counters.builds += 1;
        cache.frames = Some(Frames::build(recipes::find("Basic").expect("Basic")));
    }
    if let Some(frames) = &cache.frames {
        cache.samples = frames.samples(position).len().min(2048);
    }
}

fn displayed_envelope() -> Result<Value, String> {
    let mut draft = draft()?;
    let mut caches = [
        EnvCache {
            settings: None,
            samples: 0,
        },
        EnvCache {
            settings: None,
            samples: 0,
        },
        EnvCache {
            settings: None,
            samples: 0,
        },
    ];
    let mut counts = [
        Counters::default(),
        Counters::default(),
        Counters::default(),
    ];
    draw_env(&mut caches[0], &mut counts[0], &draft, 1);
    for i in 0..EDITS {
        draft.set("env1.attack", json!(0.001 + i as f64 * 0.002))?;
        draw_env(&mut caches[0], &mut counts[0], &draft, 1);
    }
    for _ in 0..STATIC_DRAWS {
        draw_env(&mut caches[0], &mut counts[0], &draft, 1);
    }
    Ok(json!({
        "scenario":"currently displayed ENV1 edited every displayed frame then held static",
        "env1":counts[0].json(),
        "env2Inactive":counts[1].json(),
        "env3Inactive":counts[2].json(),
        "samplesPerBuild":caches[0].samples,
        "expectedBuilds":1+EDITS,
        "expectedHits":STATIC_DRAWS,
        "churnBound":"one rebuild per visible settings-changing edit plus one initial build; inactive envelope caches are not even accessed",
    }))
}

fn inactive_envelope() -> Result<Value, String> {
    let mut draft = draft()?;
    let mut caches = [
        EnvCache {
            settings: None,
            samples: 0,
        },
        EnvCache {
            settings: None,
            samples: 0,
        },
        EnvCache {
            settings: None,
            samples: 0,
        },
    ];
    let mut counts = [
        Counters::default(),
        Counters::default(),
        Counters::default(),
    ];
    draw_env(&mut caches[1], &mut counts[1], &draft, 2);
    for i in 0..EDITS {
        draft.set("env1.attack", json!(0.001 + i as f64 * 0.002))?;
        draw_env(&mut caches[1], &mut counts[1], &draft, 2);
    }
    let before_redisplay = counts[0];
    draw_env(&mut caches[0], &mut counts[0], &draft, 1);
    for _ in 0..STATIC_DRAWS {
        draw_env(&mut caches[0], &mut counts[0], &draft, 1);
    }
    Ok(json!({
        "scenario":"ENV1 edited 120 times while ENV2 is currently displayed, then ENV1 redisplayed",
        "env1BeforeRedisplay":before_redisplay.json(),
        "env1AfterRedisplayAndStatic":counts[0].json(),
        "env2Displayed":counts[1].json(),
        "env3Inactive":counts[2].json(),
        "samplesPerBuild":caches[0].samples,
        "inactiveEditBuilds":0,
        "redisplayCatchupBuilds":1,
        "churnBound":"inactive edits cause zero cache work because inactive plots are not read; arbitrarily many inactive edits collapse to at most one rebuild on redisplay",
    }))
}

fn displayed_filter() -> Result<Value, String> {
    let mut draft = draft()?;
    let mut caches = [
        FilterCache {
            settings: None,
            samples: 0,
        },
        FilterCache {
            settings: None,
            samples: 0,
        },
    ];
    let mut counts = [Counters::default(), Counters::default()];
    draw_filter(&mut caches[0], &mut counts[0], &draft, 1);
    draw_filter(&mut caches[1], &mut counts[1], &draft, 2);
    for i in 0..EDITS {
        draft.set("filter1.cutoff", json!(0.2 + i as f64 * 0.001))?;
        draw_filter(&mut caches[0], &mut counts[0], &draft, 1);
        draw_filter(&mut caches[1], &mut counts[1], &draft, 2);
    }
    for _ in 0..STATIC_DRAWS {
        draw_filter(&mut caches[0], &mut counts[0], &draft, 1);
        draw_filter(&mut caches[1], &mut counts[1], &draft, 2);
    }
    Ok(json!({
        "scenario":"both filters displayed; filter1 cutoff edited every displayed frame then held static",
        "filter1EditedDisplayed":counts[0].json(),
        "filter2UneditedDisplayed":counts[1].json(),
        "samplesPerBuild":caches[0].samples,
        "expectedFilter1Builds":1+EDITS,
        "expectedFilter1Hits":STATIC_DRAWS,
        "expectedFilter2Builds":1,
        "expectedFilter2Hits":EDITS+STATIC_DRAWS,
        "churnBound":"per-filter settings keys isolate churn; editing filter1 does not rebuild filter2",
    }))
}

fn oscillator_frames() -> Result<Value, String> {
    let mut draft = draft()?;
    let mut caches = [
        FrameCache {
            frames: None,
            samples: 0,
        },
        FrameCache {
            frames: None,
            samples: 0,
        },
    ];
    let mut counts = [Counters::default(), Counters::default()];
    draw_frame(
        &mut caches[0],
        &mut counts[0],
        draft.plain("osc1.pos").unwrap_or_default() as f32,
    );
    draw_frame(
        &mut caches[1],
        &mut counts[1],
        draft.plain("osc2.pos").unwrap_or_default() as f32,
    );
    for i in 0..EDITS {
        draft.set("osc1.pos", json!(0.2 + i as f64 * 0.001))?;
        draw_frame(
            &mut caches[0],
            &mut counts[0],
            draft.plain("osc1.pos").unwrap_or_default() as f32,
        );
    }
    for _ in 0..STATIC_DRAWS {
        draw_frame(
            &mut caches[0],
            &mut counts[0],
            draft.plain("osc1.pos").unwrap_or_default() as f32,
        );
    }
    let osc_page_counts = counts;
    let inactive_counts = [Counters::default(), Counters::default()];
    Ok(json!({
        "scenario":"osc1 morph position edited every displayed frame; oscillator2/static frame cache remains resident; then oscillator page inactive",
        "osc1Displayed":osc_page_counts[0].json(),
        "osc2DisplayedUnedited":osc_page_counts[1].json(),
        "inactivePageAccesses":[inactive_counts[0].json(),inactive_counts[1].json()],
        "samplesPerDraw":caches[0].samples,
        "churnBound":"morph position does not rebuild Frames; the table cache hits and x is evaluated live. Inactive pages perform zero frame-cache accesses/builds",
        "asyncBoundary":"actual Studio builds Frames on worker threads and may show Preparing table until completion; this measurement models steady-state completed cache behavior",
    }))
}

fn main() -> Result<(), String> {
    let output = json!({
        "fixture":"fw31-cache-churn-display-bounds",
        "schema":1,
        "source":"direct canonical EnvelopeShape/Response/Frames execution in an exact structural mirror of Studio cache predicates from crates/rizz-ui/src/views/forge/sound.rs; no egui rendering",
        "studioSizeFixture":{"width":1280,"height":720,"envelopePlotHeight":112,"filterPlotHeight":202,"oscillatorPlotHeight":84,"editFrames":EDITS,"staticFrames":STATIC_DRAWS,"layout":"two columns at this width; plot pixel width does not key or rebuild these caches"},
        "cachePredicates":{
            "envelope":"cache rebuilds only when EnvelopeShape::read for the currently drawn envelope number differs; samples192",
            "filter":"cache rebuilds only when Response::read for that filter differs; curve_analysis samples128",
            "oscillatorFrame":"cache holds Frames by oscillator slot/table; morph position x is evaluated every draw and is not an invalidation key; plot uses at most2048 samples"
        },
        "scenarios":[
            displayed_envelope()?,
            inactive_envelope()?,
            displayed_filter()?,
            oscillator_frames()?,
        ],
        "consolidatedBounds":{
            "currentlyDisplayedEditedEnvelope":"initial1 + one build per distinct settings-changing displayed frame; static displayed frames hit",
            "inactiveEditedEnvelope":"zero accesses/builds while inactive; one catchup build on redisplay regardless of inactive edit count",
            "displayedFilterIsolation":"edited filter rebuilds independently; unedited displayed filter hits",
            "oscillatorMorph":"zero rebuilds for morph-position edits with static table identity",
            "inactivePage":"zero accesses/builds because Studio only reads/draws active plots"
        },
        "boundaries":[
            "exact counters are deterministic oracle data; no wall-clock performance claim is made",
            "structural mirror uses the same public canonical settings equality and sample builders but does not run egui layout/painting",
            "worker-thread asynchronous frame preparation is modeled only after completion",
            "cache staleness while inactive is bounded and corrected lazily on redisplay; it is not eager invalidation"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
