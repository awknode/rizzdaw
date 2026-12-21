//! Registry-backed contextual help. The shell supplies a continuous hover
//! duration and the current target, and opens `anchor` for F1.
use rizz_core::{
    BuiltinKind as K,
    params::{ParamDesc, ParamUnit},
};
use std::time::Duration;

pub const HOVER_DELAY: Duration = Duration::from_millis(600);

#[derive(Debug, PartialEq)]
pub struct Card {
    pub device: &'static str,
    pub name: &'static str,
    pub value: String,
    pub range: String,
    pub explanation: &'static str,
    pub tip: &'static str,
    pub anchor: &'static str,
}

pub fn hover(kind: K, key: &str, value: f32, elapsed: Duration) -> Option<Card> {
    if elapsed < HOVER_DELAY {
        return None;
    }
    card(kind, key, value)
}

pub fn card(kind: K, key: &str, value: f32) -> Option<Card> {
    let p = rizz_dsp::builtin_params(kind)
        .iter()
        .find(|p| p.key == key)?;
    let (explanation, tip) = copy(kind, key)?;
    let range = if p.is_discrete() {
        p.choices.join(" · ").replace('_', " ")
    } else {
        format!("{} to {}", display(p, p.min), display(p, p.max))
    };
    Some(Card {
        device: kind.label(),
        name: p.name,
        value: display(p, p.clamp(value)),
        range,
        explanation,
        tip,
        anchor: link(kind),
    })
}

fn display(p: &ParamDesc, v: f32) -> String {
    if p.is_discrete() {
        return p.choices[v as usize].replace('_', " ");
    }
    match p.unit {
        ParamUnit::Db => format!("{v} dB"),
        ParamUnit::Ms => format!("{v} ms"),
        ParamUnit::Ratio => format!("{v}:1"),
        ParamUnit::Hz if v >= 1000. => format!("{} kHz", v / 1000.),
        ParamUnit::Hz => format!("{v} Hz"),
        ParamUnit::Percent => format!("{v}%"),
        ParamUnit::Pan if v == 0. => "Center".into(),
        ParamUnit::Pan => format!(
            "{:.0}% {}",
            v.abs() * 100.,
            if v < 0. { "left" } else { "right" }
        ),
        ParamUnit::None if p.key == "lfo_phase_deg" => format!("{v}°"),
        ParamUnit::None => v.to_string(),
    }
}

fn link(k: K) -> &'static str {
    match k {
        K::Equalizer => "docs/sound-eq.md#eight-band-equalizer",
        K::Reverb => "docs/sound-space.md#reverb",
        K::Delay => "docs/sound-space.md#delay",
        K::Chorus | K::Flanger | K::Phaser => "docs/sound-space.md#chorus-flanger-and-phaser",
        K::Saturation | K::Distortion => {
            "docs/sound-color.md#shape-the-attack-without-losing-the-original"
        }
        K::Imager => "docs/sound-color.md#keep-bass-centred-while-widening-a-stereo-part",
        K::Gate => "docs/sound-dynamics.md#gate",
        K::Limiter => "docs/sound-dynamics.md#limiter",
        K::DeEsser => "docs/sound-dynamics.md#de-esser",
        K::Multiband => "docs/sound-dynamics.md#multiband-compressor",
        K::Pump => "docs/sound-bass.md#pump",
        K::AutoFilter => "docs/sound-bass.md#auto-filter",
        K::Squash => "docs/sound-bass.md#squash",
        K::Shaper => "docs/sound-bass.md#shaper",
        K::Crush => "docs/sound-bass.md#crush",
        _ => "docs/sound.md#choose-a-processor",
    }
}

fn copy(kind: K, key: &str) -> Option<(&'static str, &'static str)> {
    let key = match kind {
        K::Equalizer => key.split_once('_')?.1,
        K::Squash | K::Multiband if !matches!(key, "low_hz" | "high_hz") => {
            ["low_", "mid_", "high_"]
                .iter()
                .find_map(|prefix| key.strip_prefix(prefix))
                .unwrap_or(key)
        }
        K::Pump if key.starts_with("point_") => "point",
        K::Pump if key.starts_with("tension_") => "tension",
        _ => key,
    };
    Some(match (kind, key) {
        (K::GainPan, "gain_db") => (
            "Raises or lowers both channels together.",
            "Trim a loud recording before the next insert.",
        ),
        (_, "pan") => (
            "Moves the sound between the left and right outputs.",
            "Keep the kick central and move the supporting part aside.",
        ),
        (_, "phase_invert_l" | "phase_invert_r") => (
            "Reverses the selected channel's polarity.",
            "Compare in mono when combining two microphones.",
        ),
        (_, "mono") => (
            "Sums the left and right signals into both speakers.",
            "Check whether a wide pad disappears when summed.",
        ),
        (K::Reverb, "mode") => (
            "Chooses the reflection pattern of the simulated space.",
            "Compare a short room with a plate on a snare.",
        ),
        (K::Saturation | K::Distortion, "mode") => (
            "Selects the nonlinear shape that produces extra harmonics.",
            "Match output level when comparing textures.",
        ),
        (K::AutoFilter, "mode") => (
            "Chooses a moving filter response or a vowel resonance.",
            "Choose formant before moving Vowel.",
        ),
        (K::FreqShift, "mode") => (
            "Shifts the spectrum in one direction or creates two sidebands with a ring modulator.",
            "Compare Shift and Ring on a sustained chord.",
        ),
        (K::FreqShift, "shift_hz") => (
            "Adds the same frequency offset to each partial in Shift mode.",
            "Try a small negative offset on a drum loop.",
        ),
        (K::FreqShift, "fine_hz") => (
            "Adds a fine offset to the main shift in hertz.",
            "Try half a hertz with Mix at 50% for slow beating.",
        ),
        (K::FreqShift, "carrier_hz") => (
            "Sets the spacing of the two sidebands in Ring mode.",
            "Tune the carrier to a note in the bass line.",
        ),
        (K::FreqShift, "feedback") => (
            "Returns processed sound to the shifter input.",
            "Raise slowly to build a staircase of shifted tones.",
        ),
        (K::Transient, "attack_db") => (
            "Boosts or softens the front of each hit.",
            "Reduce it to round off a sharp drum attack.",
        ),
        (K::Transient, "sustain_db") => (
            "Adjusts the decaying portion of each hit.",
            "Lower it to shorten the room sound after a snare.",
        ),
        (K::Formant, "mode") => (
            "Chooses vowel resonances or a comb of regularly spaced notches.",
            "Compare both modes on a bright sustained note.",
        ),
        (K::Formant, "morph") => (
            "Moves continuously through A, E, I, O and U resonances.",
            "Map a slow tempo-synced LFO to this control.",
        ),
        (K::Formant, "shift_st") => (
            "Transposes the vowel resonances in semitones.",
            "Lower by an octave to darken the vowel.",
        ),
        (K::Formant, "tuning") => (
            "Selects a frequency in hertz or a note number for the comb.",
            "Use Note for a pitched sound and Frequency for fine sweeps.",
        ),
        (K::Formant, "frequency_hz") => (
            "Spaces the comb notches in hertz in Frequency mode.",
            "Sweep slowly over a held chord.",
        ),
        (K::Formant, "note") => (
            "Tunes the comb by note number in Note mode.",
            "Start at 69 for a 440 Hz spacing.",
        ),
        (K::Formant, "feedback") => (
            "Sets the amount and polarity of comb feedback.",
            "Compare opposite signs at the same setting.",
        ),
        (_, "mode") => (
            "Chooses which frequencies the filter passes or reshapes.",
            "Use high-pass to remove low rumble.",
        ),
        (_, "enabled") => (
            "Places this EQ band in the signal path.",
            "Switch it off to compare just this correction.",
        ),
        (K::DeEsser, "freq_hz") => (
            "Tunes the detector to the harsh part of the voice.",
            "Use Listen and sweep across an S sound.",
        ),
        (_, "freq_hz") => (
            "Positions the filter's centre or cutoff frequency.",
            "Sweep slowly across the note that stands out.",
        ),
        (_, "q") => (
            "Controls how narrowly the filter focuses around its frequency.",
            "Raise Q to isolate a whistle, then lower the gain.",
        ),
        (_, "slope") => (
            "Sets how steeply the filter rejects sound beyond the cutoff.",
            "Compare both slopes while listening to the bass.",
        ),
        (K::Squash, "gain_db") => (
            "Trims the level of this band after compression.",
            "Lower the high band if quiet cymbals become too bright.",
        ),
        (_, "gain_db") => (
            "Boosts or cuts the selected frequency region.",
            "Start with a 2 dB cut before adding more bands.",
        ),
        (K::Gate, "threshold_db") => (
            "Sets the level needed to open the gate.",
            "Set it between the room noise and the quietest wanted note.",
        ),
        (_, "threshold_db" | "down_threshold_db") => (
            "Sets the level above which the detector requests attenuation.",
            "Lower it until only the loudest syllables trigger a cut.",
        ),
        (_, "ratio" | "down_ratio") => (
            "Limits how far peaks rise above threshold.",
            "At 4:1, 8 dB above the knee becomes 2 dB.",
        ),
        (_, "up_threshold_db") => (
            "Sets the boundary below which quiet details are lifted.",
            "Lower it if the space between notes becomes noisy.",
        ),
        (_, "up_ratio") => (
            "Compresses the distance of quiet sounds below the upward threshold.",
            "Return to 1:1 to hear the unlifted tail.",
        ),
        (_, "knee_db") => (
            "Softens the transition into compression around threshold.",
            "Widen the knee to smooth a vocal entrance.",
        ),
        (K::Gate, "attack_ms") => (
            "Sets how quickly the gate opens after a trigger.",
            "Lengthen slightly if the opening clicks.",
        ),
        (K::Gate, "release_ms") => (
            "Sets how quickly the gate closes after its hold time.",
            "Lengthen until the drum tail ends naturally.",
        ),
        (_, "attack_ms") => (
            "Sets how quickly gain reduction responds to a loud sound.",
            "Lengthen to let the first drum hit through.",
        ),
        (_, "release_ms") => (
            "Sets how quickly attenuation recovers after a peak.",
            "Listen for recovery before the next beat.",
        ),
        (_, "makeup_db") => (
            "Adds level after compression.",
            "Match the bypass loudness before judging the compression.",
        ),
        (_, "mix") => (
            "Blends processed sound with the original signal.",
            "Pull back from fully wet to restore the original attack.",
        ),
        (_, "detector") => (
            "Chooses peak or averaged level sensing.",
            "Use peak for short spikes and RMS for sustained notes.",
        ),
        (_, "key") => (
            rizz_dsp::key::help(key)?,
            "Route the kick to the key input, then select External.",
        ),
        (_, "key_hp" | "key_hp_hz") => (
            rizz_dsp::key::help(key)?,
            "Raise the cutoff if low notes dominate the trigger.",
        ),
        (_, "predelay_ms") => (
            "Separates the dry attack from the first reflections.",
            "Add 20 ms to keep the words clear.",
        ),
        (_, "decay_ms") => (
            "Controls how long reflections linger.",
            "Shorten until the harmony changes cleanly.",
        ),
        (_, "size") => (
            "Changes the spacing of reflections in the room.",
            "Choose a smaller size for intimate percussion.",
        ),
        (_, "damping") => (
            "Reduces high frequencies as reflections decay.",
            "Increase for a darker tail behind bright hats.",
        ),
        (_, "width") => (
            "Changes the spread between left and right.",
            "Check a wider setting in mono before keeping it.",
        ),
        (_, "sync") => (
            "Locks echo time to the project tempo.",
            "Enable it before selecting a dotted repeat.",
        ),
        (_, "division") => (
            "Chooses the musical distance between synced echoes.",
            "Compare a straight eighth with a triplet.",
        ),
        (_, "time_ms") => (
            "Sets the repeat interval when tempo sync is off.",
            "Try a short slap behind one vocal line.",
        ),
        (_, "bpm") => (
            "Supplies the tempo for synchronized repeats.",
            "Change the song tempo to move the repeat spacing.",
        ),
        (_, "feedback") => (
            "Feeds part of the processed signal back into the effect.",
            "Start low and listen for ringing as you increase it.",
        ),
        (_, "ping_pong") => (
            "Alternates echoes between channels.",
            "Leave space between notes to hear the stereo path.",
        ),
        (_, "filter_hz") => (
            "Limits brightness in the echo path.",
            "Lower it to keep repeats behind the lead.",
        ),
        (K::Crush, "rate_hz") => (
            "Sets the target rate at which new samples are held.",
            "Reduce to 8 kHz for a rougher edge.",
        ),
        (_, "rate_hz") => (
            "Sets how quickly the sweep repeats.",
            "Slow the sweep to make movement less obvious.",
        ),
        (_, "delay_ms") => (
            "Sets the short delay around which the sweep moves.",
            "Increase until the moving copy starts to separate.",
        ),
        (_, "center_hz") => (
            "Positions the phaser sweep in the frequency spectrum.",
            "Move it into the midrange to animate a chord.",
        ),
        (_, "stereo") => (
            "Offsets modulation between left and right.",
            "Reduce the offset if mono playback sounds hollow.",
        ),
        (_, "drive_db") => (
            "Raises the signal entering the processing stage.",
            "Increase gradually while watching output peaks.",
        ),
        (_, "tone") => (
            "Tilts the colour of the driven signal.",
            "Darken the result if the new harmonics sound sharp.",
        ),
        (_, "output_db") => (
            "Trims the processed output level.",
            "Match the original loudness before comparing.",
        ),
        (_, "input_db") => (
            "Adjusts how hard the signal enters the dynamics stage.",
            "Reduce it if every band compresses continuously.",
        ),
        (_, "low_hz" | "high_hz") => (
            "Splits adjacent frequency bands at this crossover.",
            "Solo a band and move the split away from a prominent note.",
        ),
        (_, "solo") => (
            "Isolates the selected band for listening.",
            "Locate harshness, then clear solo to check the full mix.",
        ),
        (_, "bypass") => (
            "Skips dynamics processing in this band.",
            "Toggle to hear what happens to the attack.",
        ),
        (_, "hold_ms") => (
            "Keeps the gate open briefly after the trigger drops.",
            "Increase to prevent chatter between syllables.",
        ),
        (_, "range_db") => (
            "Limits the maximum attenuation.",
            "Use a smaller range to leave some room tone.",
        ),
        (_, "hysteresis_db") => (
            "Separates the gate's opening and closing thresholds.",
            "Increase when a fading note repeatedly opens the gate.",
        ),
        (_, "listen") => (
            "Auditions the frequencies driving the detector.",
            "Find the harsh consonant, then turn Listen off.",
        ),
        (_, "ceiling_db") => (
            "Sets the limiter's output peak ceiling.",
            "Leave a decibel of headroom for export.",
        ),
        (_, "balance") => (
            "Adjusts left and right levels relative to each other.",
            "Correct an off-centre stereo recording before widening.",
        ),
        (_, "mono_bass_hz") => (
            "Centres low frequencies below the chosen crossover.",
            "Check the kick in mono around 100 Hz.",
        ),
        (K::Pump, "curve") => (
            "Chooses a repeating dip or a custom sixteen-point envelope.",
            "Start with the quarter-note curve on a pad.",
        ),
        (_, "curve") => (
            "Selects the transfer shape applied to each sample.",
            "Compare soft clipping with folding at matched levels.",
        ),
        (K::Pump, "depth") => (
            "Scales how deeply the curve lowers the volume.",
            "Start at half depth to leave the beat audible.",
        ),
        (K::Squash, "depth") => (
            "Scales both upward lift and downward compression.",
            "Raise it from zero until quiet tails are audible.",
        ),
        (_, "depth") => (
            "Sets how far the modulation sweeps.",
            "Reduce the excursion if pitch movement distracts.",
        ),
        (_, "offset") => (
            "Delays the dip by a fraction of the cycle.",
            "Move it just behind the kick transient.",
        ),
        (_, "smoothing_ms") => (
            "Softens changes in the target gain.",
            "Increase a little if sharp custom points click.",
        ),
        (_, "point") => (
            "Sets the custom gain at this sixteenth of a beat.",
            "Lower the first point to clear space for the kick.",
        ),
        (_, "tension") => (
            "Bends the custom segment leading into the next point.",
            "Use positive tension to delay the recovery.",
        ),
        (_, "bias") => (
            "Offsets the asymmetric shaping curve.",
            "Choose Asymmetric and listen for even harmonics.",
        ),
        (_, "oversample") => (
            "Processes the nonlinear curve at a multiple of the sample rate.",
            "Compare on high notes for less folded noise.",
        ),
        (_, "bits") => (
            "Controls the number of available amplitude levels.",
            "Lower to eight bits on a quiet tail.",
        ),
        (_, "jitter") => (
            "Varies the time between sample holds.",
            "Add a little to break up a steady buzz.",
        ),
        (_, "anti_alias") => (
            "Filters high frequencies before rate reduction.",
            "Enable at low rates for smoother grit.",
        ),
        (_, "time") => (
            "Scales the response time of all three bands.",
            "Increase to preserve the beginning of drum hits.",
        ),
        (_, "cutoff_hz") => (
            "Sets the filter's base frequency before modulation.",
            "Lower it until the sweep crosses the main harmonics.",
        ),
        (_, "resonance") => (
            "Emphasizes frequencies around the moving cutoff.",
            "Raise slowly while watching peaks.",
        ),
        (_, "vowel") => (
            "Morphs the resonance pattern in formant mode.",
            "Sweep slowly on a sustained bright note.",
        ),
        (_, "lfo_shape") => (
            "Chooses the repeating motion of the cutoff.",
            "Compare a triangle sweep with a square jump.",
        ),
        (_, "lfo_sync") => (
            "Selects a tempo division or a free-running frequency.",
            "Choose an eighth for two cycles per beat.",
        ),
        (_, "lfo_rate_hz") => (
            "Sets cycles per second in free mode.",
            "Try 0.5 Hz for a two-second sweep.",
        ),
        (_, "lfo_depth") => (
            "Sets the width of the cyclic frequency sweep.",
            "Reduce to zero to hear the follower alone.",
        ),
        (_, "lfo_phase_deg") => (
            "Moves the starting point within the cycle.",
            "Offset by 180 degrees to reverse a sine sweep.",
        ),
        (_, "follower_amount") => (
            "Moves the cutoff in response to input level.",
            "Try a negative amount to close the filter on accents.",
        ),
        (_, "follower_attack_ms") => (
            "Sets how fast the follower responds to rising levels.",
            "Lengthen to let the attack pass before the sweep.",
        ),
        (_, "follower_release_ms") => (
            "Sets how fast the follower settles after a note.",
            "Shorten so the filter resets between notes.",
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_registered_parameters_have_meaningful_help() {
        for k in rizz_dsp::available_builtins() {
            for p in rizz_dsp::builtin_params(k) {
                let c =
                    card(k, p.key, p.default).unwrap_or_else(|| panic!("missing {k:?}.{}", p.key));
                assert!(c.explanation.len() > 20 && c.tip.len() > 15 && c.anchor.contains(".md#"));
                assert!(!c.value.is_empty() && !c.range.is_empty());
            }
        }
    }
    #[test]
    fn hover_threshold_units_and_distinct_curves() {
        assert!(
            hover(
                K::AutoFilter,
                "cutoff_hz",
                1200.,
                Duration::from_millis(599)
            )
            .is_none()
        );
        let c = hover(
            K::AutoFilter,
            "cutoff_hz",
            1200.,
            Duration::from_millis(600),
        )
        .unwrap();
        assert_eq!(c.value, "1.2 kHz");
        assert_eq!(c.range, "20 Hz to 20 kHz");
        assert_eq!(card(K::Pump, "curve", 1.).unwrap().value, "eighth");
        assert_ne!(
            card(K::Pump, "curve", 0.).unwrap().tip,
            card(K::Shaper, "curve", 0.).unwrap().tip
        );
        assert!(card(K::Gate, "mix", 0.).is_none());
    }
}
