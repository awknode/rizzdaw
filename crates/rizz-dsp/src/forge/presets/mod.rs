//! Factory recipes. Expansion is a worker operation; the resulting v1 patch
//! is self-contained and never looks up the preset label during playback.
use std::fmt::Write;

pub const RATES: [&str; 4] = ["1/4", "1/8", "1/8T", "1/16"];
pub const MACROS: [&str; 4] = ["Wobble Rate", "Wobble Depth", "Grit", "Vowel/Table"];

#[derive(Debug)]
pub struct Preset {
    pub name: &'static str,
    pub bank: &'static str,
    pub genre: &'static str,
    pub character: &'static str,
    pub tags: &'static [&'static str],
    pub key_range: [u8; 2],
    /// One sync division, or one per quarter note for a reset pattern.
    pub rates: &'static [&'static str],
    table: &'static str,
    position: f64,
    cutoff: f64,
    resonance: f64,
    depth: f64,
    drive: f64,
    color: Color,
}

#[derive(Debug)]
enum Color {
    Plain,
    Pattern,
    Mouth(f64),
    Stack(u8, f64),
    Slide(f64),
    Snap(f64),
    Bend(f64),
    Swell(f64, f64),
}
use Color::*;

pub fn find(name: &str) -> Option<&'static Preset> {
    ALL.iter().find(|p| p.name == name)
}

impl Preset {
    pub fn has_macros(&self) -> bool {
        matches!(self.bank, "Wobble" | "Bass")
    }

    pub fn patch_json(&self) -> String {
        self.expand([None; 4])
    }

    /// M1 replaces any pattern with a single sync division. M2 is matrix
    /// depth, M3 up to 18 dB drive (suggest matching normalized Shaper grit
    /// on an external insert), M4 scans the primary table. None keeps default.
    pub fn with_macros(&self, knobs: [Option<f64>; 4]) -> Option<String> {
        (self.has_macros() && knobs.iter().flatten().all(|x| (0.0..=1.0).contains(x)))
            .then(|| self.expand(knobs))
    }

    fn expand(&self, [rate, depth, grit, pos]: [Option<f64>; 4]) -> String {
        // All strings are static factory literals, never caller-supplied text.
        let sync = rate.map_or(self.rates[0], |x| RATES[((x * 4.) as usize).min(3)]);
        let mut s = format!(
            r#"{{"version":1,"preset":"{}","set":{{"osc1.table":"{}","osc1.pos":{:?},"osc1.level":0.45,"filter1.mode":"low","filter1.cutoff":{:?},"filter1.resonance":{:?},"lfo1.global":true,"lfo1.origin":"transport","lfo1.shape":"sine","lfo1.sync":"{}","lfo1.bipolar":true"#,
            self.name,
            self.table,
            pos.unwrap_or(self.position),
            self.cutoff,
            self.resonance,
            sync
        );
        let drive = grit.map_or(self.drive, |x| x * 0.5);
        if drive != 0. {
            write!(s, r#", "filter1.drive":{drive:?}"#).unwrap();
        }
        let mut copies = 1;
        let mut extra = String::new();
        match self.color {
            Plain=>(),
            Swell(attack,release)=>{
                copies=3;
                write!(s,r#", "env1.attack":{},"env1.release":{release},"osc1.random":0.6,"osc1.spread":0.9"#,attack/10.).unwrap();
            }
            Pattern=>{
                s.push_str(r#", "lfo1.phase":0.25"#);
                if rate.is_none(){
                    s.push_str(r#", "lfo1.pattern":{"mode":"reset","steps":["#);
                    for (i,r) in self.rates.iter().enumerate(){
                        if i!=0{s.push(',');}
                        write!(s,r#"{{"length":"1/4","rate":"{r}"}}"#).unwrap();
                    }
                    s.push_str("]}");
                }
            }
            Mouth(d)=>extra=format!(r#",{{"slot":2,"source":"lfo1","dest":"osc1.pos","depth":{d}}}"#),
            Stack(n,cents)=>{
                copies=n;
                write!(s,r#", "osc1.detune":{},"osc1.spread":0.88,"osc1.blend":0.72,"osc1.random":0.42"#,cents/100.).unwrap();
            }
            Slide(time)=>write!(s,r#", "mode":"legato","glide.time":{},"glide.trigger":"legato","env1.decay":0.76,"env1.sustain":0.18"#,time/2.).unwrap(),
            Snap(decay)=>write!(s,r#", "env1.attack":0.0002,"env1.decay":{decay},"env1.sustain":0.06,"env1.release":0.42"#).unwrap(),
            Bend(x)=>write!(s,r#", "osc1.warp.mode":"bend","osc1.warp.amount":{x}"#).unwrap(),
        }
        let amount = depth.map_or(self.depth, |x| x * 0.5);
        write!(s,r#", "osc1.unison":{copies}}},"route":[{{"slot":1,"source":"lfo1","dest":"filter1.cutoff","depth":{amount:?}}}{extra}]}}"#).unwrap();
        s
    }
}

// Rows: name, genre, character, table, position, cutoff, Q, depth, drive,
// division(s), articulation. Keys are inclusive MIDI note numbers.
macro_rules! library {
    ($($bank:literal $tag:literal $range:expr => {
        $($name:literal, $genre:literal, $tone:literal, $table:literal, $pos:expr, $cut:expr, $q:expr, $depth:expr, $drive:expr, $rates:expr, $color:expr;)+
    })+) => {
        pub static ALL: &[Preset] = &[$($(Preset{name:$name,bank:$bank,genre:$genre,character:$tone,tags:&[$tag,$genre,$tone],key_range:$range,rates:&$rates,table:$table,position:$pos,cutoff:$cut,resonance:$q,depth:$depth,drive:$drive,color:$color},)+)+];
    };
}
include!("library.rs");
