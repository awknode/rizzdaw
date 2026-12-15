//! Expand key families at compile time. No string building or first-use
//! initialization on the render thread.
use super::{
    Descriptor,
    Taper::{self, Choice, Integer, Linear, Log},
};
use crate::forge::recipes;

const TABLES: [&str; recipes::ALL.len()] = {
    let mut names = [""; recipes::ALL.len()];
    let mut i = 0;
    while i < names.len() {
        names[i] = recipes::ALL[i].name;
        i += 1;
    }
    names
};
const SYNC: &[&str] = &[
    "free", "1/1", "1/1D", "1/1T", "1/2", "1/2D", "1/2T", "1/4", "1/4D", "1/4T", "1/8", "1/8D",
    "1/8T", "1/16", "1/16D", "1/16T", "1/32", "1/32D", "1/32T", "1/64", "1/64D", "1/64T",
];
const BOOL: &[&str] = &["false", "true"];

const fn param(
    key: &'static str,
    unit: &'static str,
    min: f32,
    max: f32,
    default: f32,
    taper: Taper,
    help: &'static str,
) -> Descriptor {
    Descriptor {
        key,
        unit,
        min,
        max,
        default,
        taper,
        smoothing_ms: match taper {
            Linear | Log => 5.,
            _ => 0.,
        },
        help,
    }
}
const fn ratio(key: &'static str, default: f32, help: &'static str) -> Descriptor {
    param(key, "r", 0., 1., default, Linear, help)
}
const fn select(
    key: &'static str,
    choices: &'static [&'static str],
    default: usize,
    help: &'static str,
) -> Descriptor {
    param(
        key,
        "",
        0.,
        (choices.len() - 1) as f32,
        default as f32,
        Choice(choices),
        help,
    )
}
const fn cutoff(key: &'static str) -> Descriptor {
    param(
        key,
        "Hz",
        20.,
        20000.,
        1000.,
        Log,
        "Tune the filter. Comb frequency stops at 5 kHz.",
    )
}

pub(super) const fn build() -> [Descriptor; 394] {
    let mut out = [cutoff("filter1.cutoff"); 394];
    let mut i = 0;
    macro_rules! push {
        ($($item:expr),+ $(,)?) => {$(out[i]=$item; i+=1;)+};
    }
    // Keep this prefix in forge_node::control_id order.
    push!(
        cutoff("filter1.cutoff"),
        cutoff("filter2.cutoff"),
        ratio("osc1.pos", 0., "Sweep between table frames."),
        ratio("osc2.pos", 0., "Sweep between table frames."),
        ratio("osc1.level", 0.5, "Mix oscillator one."),
        ratio("osc2.level", 0., "Mix oscillator two."),
        param(
            "glide.time",
            "s",
            0.,
            2.,
            0.,
            Linear,
            "Set pitch slide duration."
        ),
        select(
            "mode",
            &["poly", "mono", "legato"],
            0,
            "Choose how notes share voices."
        ),
        param(
            "polyphony",
            "",
            1.,
            32.,
            32.,
            Integer,
            "Limit simultaneous voices."
        ),
        select(
            "routing",
            &["serial", "parallel"],
            0,
            "Connect the two filters in series or parallel."
        ),
        select(
            "glide.trigger",
            &["always", "legato"],
            0,
            "Require overlapping notes for slides."
        ),
        select(
            "glide.type",
            &["time", "rate"],
            0,
            "Keep slide time or pitch speed constant."
        )
    );
    macro_rules! oscillator {
        ($o:literal) => {
            push!(
                select(
                    concat!($o, ".table"),
                    &TABLES,
                    0,
                    "Choose the wavetable recipe."
                ),
                select(
                    concat!($o, ".warp.mode"),
                    &["none", "bend", "sync", "mirror", "pulse-width", "sync-aa", "mirror-aa"],
                    0,
                    "Choose phase distortion. AA modes soften seams and return to the base wave at extreme pitches."
                ),
                ratio(
                    concat!($o, ".warp.amount"),
                    0.,
                    "Set phase deformation or sync ratio."
                ),
                param(
                    concat!($o, ".unison"),
                    "",
                    1.,
                    16.,
                    1.,
                    Integer,
                    "Set copies per note."
                ),
                param(
                    concat!($o, ".detune"),
                    "cents",
                    0.,
                    100.,
                    10.,
                    Linear,
                    "Tune the outer unison voices."
                ),
                param(
                    concat!($o, ".curve"),
                    "r",
                    0.25,
                    4.,
                    1.,
                    Log,
                    "Redistribute inner pitches."
                ),
                ratio(concat!($o, ".spread"), 0.5, "Widen unison in stereo."),
                ratio(
                    concat!($o, ".blend"),
                    0.5,
                    "Balance center against side voices."
                ),
                ratio(
                    concat!($o, ".random"),
                    0.,
                    "Scatter initial oscillator phase."
                )
            );
        };
    }
    oscillator!("osc1");
    oscillator!("osc2");
    macro_rules! filter {
        ($f:literal,$default:literal) => {
            push!(
                select(
                    concat!($f, ".mode"),
                    &[
                        "off", "low", "band", "high", "notch", "peak", "ladder", "comb", "formant"
                    ],
                    $default,
                    "Choose filter response or bypass."
                ),
                select(
                    concat!($f, ".cascade"),
                    BOOL,
                    0,
                    "Double the state-variable filter slope."
                ),
                select(concat!($f, ".negative"), BOOL, 0, "Invert comb feedback."),
                ratio(concat!($f, ".resonance"), 0., "Emphasize the cutoff."),
                param(
                    concat!($f, ".drive"),
                    "dB",
                    0.,
                    36.,
                    0.,
                    Linear,
                    "Boost before saturation."
                ),
                ratio(
                    concat!($f, ".vowel"),
                    0.,
                    "Morph vowel formants from A to U."
                )
            );
        };
    }
    filter!("filter1", 1);
    filter!("filter2", 0);
    macro_rules! envelope {
        ($e:literal) => {push!(
            param(concat!($e,".attack"),"s",0.,10.,0.005,Linear,"Rise to peak."),
            param(concat!($e,".decay"),"s",0.001,20.,0.2,Log,"Fall to sustain."),
            ratio(concat!($e,".sustain"),0.8,"Hold this level while gated."),
            param(concat!($e,".release"),"s",0.001,20.,0.2,Log,"Set time to −60 dB after gate off."),
            param(concat!($e,".attack_curve"),"%",-100.,100.,0.,Linear,"Bend the attack around linear."),
            param(concat!($e,".decay_curve"),"%",-100.,100.,0.,Linear,"Bend the decay around linear."),
            param(concat!($e,".release_curve"),"%",-100.,100.,0.,Linear,"Bend the release around linear."),
            select(concat!($e,".retrigger"), &["restart","legato","reset-to-zero"],0,"Choose how a new gate affects the level."));};
    }
    envelope!("env1");
    envelope!("env2");
    envelope!("env3");
    macro_rules! steps {
        ($l:literal,$($n:literal),+) => {$(push!(
            param(concat!($l,".step.",$n,".value"),"r",-1.,1.,0.,Linear,"Set step height."),
            ratio(concat!($l,".step.",$n,".glide"),0.,"Slide over this fraction of the step."));)+};
    }
    macro_rules! lfo {
        ($l:literal) => {
            push!(
                select(
                    concat!($l, ".sync"),
                    SYNC,
                    7,
                    "Choose free speed or musical division."
                ),
                select(
                    concat!($l, ".origin"),
                    &["transport", "note", "free"],
                    0,
                    "Choose the phase anchor."
                ),
                select(
                    concat!($l, ".shape"),
                    &[
                        "sine",
                        "triangle",
                        "saw-up",
                        "saw-down",
                        "square",
                        "pulse",
                        "hold",
                        "smooth-random",
                        "steps"
                    ],
                    0,
                    "Choose the modulation waveform."
                ),
                select(
                    concat!($l, ".bipolar"),
                    BOOL,
                    1,
                    "Allow negative modulation."
                ),
                select(
                    concat!($l, ".global"),
                    BOOL,
                    0,
                    "Share transport phase across voices."
                ),
                param(
                    concat!($l, ".count"),
                    "",
                    2.,
                    32.,
                    2.,
                    Integer,
                    "Set active step count."
                ),
                param(
                    concat!($l, ".rate"),
                    "Hz",
                    0.01,
                    40.,
                    1.,
                    Log,
                    "Set free-running speed."
                ),
                param(
                    concat!($l, ".fine"),
                    "×",
                    0.5,
                    2.,
                    1.,
                    Log,
                    "Multiply the clock rate."
                ),
                param(
                    concat!($l, ".phase"),
                    "degrees",
                    0.,
                    360.,
                    0.,
                    Linear,
                    "Offset the starting cycle."
                ),
                param(
                    concat!($l, ".delay"),
                    "bars",
                    0.,
                    4.,
                    0.,
                    Linear,
                    "Wait before modulation."
                ),
                param(
                    concat!($l, ".fade"),
                    "bars",
                    0.,
                    4.,
                    0.,
                    Linear,
                    "Fade to full modulation depth."
                ),
                param(
                    concat!($l, ".width"),
                    "r",
                    0.01,
                    0.99,
                    0.5,
                    Linear,
                    "Set pulse duty cycle."
                )
            );
            steps!(
                $l, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22,
                23, 24, 25, 26, 27, 28, 29, 30, 31, 32
            );
        };
    }
    lfo!("lfo1");
    lfo!("lfo2");
    lfo!("lfo3");
    lfo!("lfo4");
    macro_rules! macros {
        ($($n:literal),+) => {$(push!(ratio(concat!("macro",$n),0.,"Scale mapped controls together."));)+};
    }
    macro_rules! depths {
        ($($n:literal),+) => {$(push!(param(concat!("matrix.",$n,".depth"),"r",-1.,1.,0.,Linear,"Override the signed depth of this occupied route."));)+};
    }
    macros!(1, 2, 3, 4, 5, 6, 7, 8);
    depths!(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16);
    assert!(i == out.len());
    out
}
