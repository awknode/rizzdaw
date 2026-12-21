//! Offline scales, snapping, key detection and project key extension (K1).
//! Control thread only; nothing here runs in the audio callback.
use rizz_core::{Document, Passthrough};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// One supported scale or mode, ordered from its root in semitones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Scale {
    Major,
    NaturalMinor,
    HarmonicMinor,
    MelodicMinor,
    Dorian,
    Phrygian,
    Lydian,
    Mixolydian,
    Locrian,
    MajorPentatonic,
    MinorPentatonic,
    Blues,
    WholeTone,
    Chromatic,
    PhrygianDominant,
    HungarianMinor,
}

impl Scale {
    pub const ALL: [Self; 16] = [
        Self::Major,
        Self::NaturalMinor,
        Self::HarmonicMinor,
        Self::MelodicMinor,
        Self::Dorian,
        Self::Phrygian,
        Self::Lydian,
        Self::Mixolydian,
        Self::Locrian,
        Self::MajorPentatonic,
        Self::MinorPentatonic,
        Self::Blues,
        Self::WholeTone,
        Self::Chromatic,
        Self::PhrygianDominant,
        Self::HungarianMinor,
    ];

    /// Semitone offsets of each scale degree from the root, ascending.
    pub fn intervals(self) -> &'static [u8] {
        match self {
            Self::Major => &[0, 2, 4, 5, 7, 9, 11],
            Self::NaturalMinor => &[0, 2, 3, 5, 7, 8, 10],
            Self::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
            Self::MelodicMinor => &[0, 2, 3, 5, 7, 9, 11],
            Self::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Self::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
            Self::Lydian => &[0, 2, 4, 6, 7, 9, 11],
            Self::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
            Self::Locrian => &[0, 1, 3, 5, 6, 8, 10],
            Self::MajorPentatonic => &[0, 2, 4, 7, 9],
            Self::MinorPentatonic => &[0, 3, 5, 7, 10],
            Self::Blues => &[0, 3, 5, 6, 7, 10],
            Self::WholeTone => &[0, 2, 4, 6, 8, 10],
            Self::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            Self::PhrygianDominant => &[0, 1, 4, 5, 7, 8, 10],
            Self::HungarianMinor => &[0, 2, 3, 6, 7, 8, 11],
        }
    }
}

/// Direction used by [`snap`]. `Nearest` breaks exact ties downward.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SnapDirection {
    Nearest,
    Up,
    Down,
}

/// Short alias for [`SnapDirection`].
pub type Direction = SnapDirection;

/// Whether `key` belongs to `scale` rooted at pitch class `root`.
pub fn contains(key: u8, root: u8, scale: Scale) -> bool {
    let pc = i32::from(key.rem_euclid(12));
    let relative = (pc - i32::from(root % 12)).rem_euclid(12);
    scale.intervals().contains(&(relative as u8))
}

/// Convert a signed, 1-based scale degree and octave to a MIDI key.
/// `root` is a pitch class; MIDI octave 4 starts at 60 for C. Degree 0 is the
/// last degree of the previous octave and negative degrees continue downward.
/// Returns `None` when the result falls outside 0..=127.
pub fn degree_to_key(root: u8, scale: Scale, degree: i32, octave: i32) -> Option<u8> {
    let intervals = scale.intervals();
    let steps = i64::from(intervals.len() as u8);
    let index = i64::from(degree) - 1;
    let wrap = index.div_euclid(steps);
    let position = index.rem_euclid(steps) as usize;
    let midi =
        12 * (i64::from(octave) + 1 + wrap) + i64::from(root % 12) + i64::from(intervals[position]);
    if (0..=127).contains(&midi) {
        u8::try_from(midi).ok()
    } else {
        None
    }
}

/// Snap `key` to the nearest scale tone in `direction`. Keys already in the
/// scale are unchanged. At a MIDI bound with no tone further in the requested
/// direction, the key is returned unchanged.
pub fn snap(key: u8, root: u8, scale: Scale, direction: SnapDirection) -> u8 {
    if contains(key, root, scale) {
        return key;
    }
    let down = |distance: i32| {
        let candidate = i32::from(key) - distance;
        (candidate >= 0 && contains(candidate as u8, root, scale)).then_some(candidate as u8)
    };
    let up = |distance: i32| {
        let candidate = i32::from(key) + distance;
        (candidate <= 127 && contains(candidate as u8, root, scale)).then_some(candidate as u8)
    };
    match direction {
        SnapDirection::Down => (1..=12).find_map(down),
        SnapDirection::Up => (1..=12).find_map(up),
        SnapDirection::Nearest => (1..=12).find_map(|d| down(d).or_else(|| up(d))),
    }
    .unwrap_or(key)
}

/// Krumhansl-Kessler probe-tone key profiles, rooted on C (index 0).
///
/// C. L. Krumhansl & E. J. Kessler (1982), "Tracing the dynamic changes in
/// perceived tonal organization in a spatial representation of musical keys",
/// *Psychological Review* 89(4), 334-368; also Krumhansl, *Cognitive
/// Foundations of Musical Pitch* (1990).
pub const MAJOR_PROFILE: [f64; 12] = [
    6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
];
pub const MINOR_PROFILE: [f64; 12] = [
    6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
];

/// Accumulate finite positive note durations by pitch class.
pub fn duration_weighted_histogram(notes: impl IntoIterator<Item = (u8, f64)>) -> [f64; 12] {
    let mut histogram = [0.0; 12];
    for (key, duration) in notes {
        if duration.is_finite() && duration > 0.0 {
            histogram[usize::from(key.rem_euclid(12))] += duration;
        }
    }
    histogram
}

/// Alias for [`duration_weighted_histogram`].
pub fn histogram(notes: impl IntoIterator<Item = (u8, f64)>) -> [f64; 12] {
    duration_weighted_histogram(notes)
}

/// One ranked major or minor key candidate from [`detect_key`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeyCandidate {
    pub root: u8,
    pub scale: Scale,
    pub score: f64,
}

/// Correlate a duration-weighted pitch-class histogram with rotated
/// Krumhansl-Kessler major and minor profiles and return the top 3.
/// Ties sort by ascending root from C, then major before minor. A flat or
/// empty histogram, or one with non-finite values, returns an empty list.
pub fn detect_key(histogram: &[f64; 12]) -> Vec<KeyCandidate> {
    if !histogram.iter().all(|value| value.is_finite()) {
        return Vec::new();
    }
    let max_magnitude = histogram.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    if max_magnitude == 0.0 {
        return Vec::new();
    }
    let mut normalized = [0.0; 12];
    for (value, raw) in normalized.iter_mut().zip(histogram) {
        *value = *raw / max_magnitude;
    }
    let mean = normalized.iter().sum::<f64>() / 12.0;
    let chroma_energy: f64 = normalized.iter().map(|v| (v - mean).powi(2)).sum();
    if chroma_energy == 0.0 {
        return Vec::new();
    }
    let mut candidates = Vec::with_capacity(24);
    for root in 0..12_u8 {
        for (scale, profile) in [
            (Scale::Major, &MAJOR_PROFILE),
            (Scale::NaturalMinor, &MINOR_PROFILE),
        ] {
            let profile_mean = profile.iter().sum::<f64>() / 12.0;
            let profile_energy: f64 = profile.iter().map(|v| (v - profile_mean).powi(2)).sum();
            let covariance: f64 = (0..12)
                .map(|pc| {
                    let rotated = profile[(pc + 12 - usize::from(root)) % 12];
                    (normalized[pc] - mean) * (rotated - profile_mean)
                })
                .sum();
            candidates.push(KeyCandidate {
                root,
                scale,
                score: covariance / (chroma_energy * profile_energy).sqrt(),
            });
        }
    }
    candidates.sort_by(|a, b| {
        let rank = |scale| u8::from(scale != Scale::Major);
        b.score
            .total_cmp(&a.score)
            .then(a.root.cmp(&b.root))
            .then(rank(a.scale).cmp(&rank(b.scale)))
    });
    candidates.truncate(3);
    candidates
}

/// Typed `org.rizzdaw.key` v1 project extension: a root pitch class and scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectKey {
    pub version: u8,
    pub root: u8,
    pub scale: Scale,
}

impl ProjectKey {
    pub const KEY: &'static str = "org.rizzdaw.key";
    pub const VERSION: u8 = 1;

    /// Construct a v1 key, rejecting roots outside 0..=11.
    pub fn new(root: u8, scale: Scale) -> Result<Self, String> {
        let key = Self {
            version: Self::VERSION,
            root,
            scale,
        };
        key.validate()?;
        Ok(key)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.version != Self::VERSION {
            return Err("Unsupported project key version".into());
        }
        if self.root >= 12 {
            return Err("Project key root must be a pitch class from 0 to 11".into());
        }
        Ok(())
    }

    pub fn to_value(&self) -> Result<Value, String> {
        self.validate()?;
        serde_json::to_value(self).map_err(|error| error.to_string())
    }

    pub fn from_value(value: Value) -> Result<Self, String> {
        let key: Self = serde_json::from_value(value).map_err(|error| error.to_string())?;
        key.validate()?;
        Ok(key)
    }

    fn envelope(doc: &Document) -> Result<Map<String, Value>, String> {
        let empty = Map::new();
        match doc.passthrough().as_json() {
            None => Ok(empty),
            Some(text) => serde_json::from_str(text).map_err(|_| "Invalid project data".into()),
        }
    }

    /// Read the project extension, or `None` when the project has no key.
    /// Other extensions and unknown envelope fields are ignored.
    pub fn read(doc: &Document) -> Result<Option<Self>, String> {
        let mut envelope = Self::envelope(doc)?;
        let Some(extensions) = envelope.remove("extensions") else {
            return Ok(None);
        };
        let Value::Object(mut extensions) = extensions else {
            return Err("Invalid project extensions".into());
        };
        let Some(raw) = extensions.remove(Self::KEY) else {
            return Ok(None);
        };
        Self::from_value(raw).map(Some)
    }

    /// Return a copy of `doc` with this key installed in `project.extensions`,
    /// preserving all other fields and extensions. Refuses to overwrite an
    /// existing key that is not a valid v1 object.
    pub fn apply(&self, doc: &Document) -> Result<Document, String> {
        let value = self.to_value()?;
        let mut envelope = Self::envelope(doc)?;
        let extensions = envelope
            .entry("extensions")
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .ok_or("Invalid project extensions")?;
        if let Some(existing) = extensions.get(Self::KEY) {
            Self::from_value(existing.clone())?;
        }
        extensions.insert(Self::KEY.into(), value);
        let mut envelope = Value::Object(envelope);
        envelope.sort_all_objects();
        Ok(doc
            .clone()
            .with_passthrough(Passthrough::from_json(envelope.to_string())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::{ProjectId, ProjectMeta};
    use serde_json::json;

    fn doc() -> Document {
        Document::new(ProjectMeta::new(
            ProjectId::from_u128(1),
            "Scale test",
            "2026-01-01T00:00:00Z",
            "1",
        ))
    }

    #[test]
    fn every_scale_has_its_interval_table() {
        let expected: [(Scale, &[u8]); 16] = [
            (Scale::Major, &[0, 2, 4, 5, 7, 9, 11]),
            (Scale::NaturalMinor, &[0, 2, 3, 5, 7, 8, 10]),
            (Scale::HarmonicMinor, &[0, 2, 3, 5, 7, 8, 11]),
            (Scale::MelodicMinor, &[0, 2, 3, 5, 7, 9, 11]),
            (Scale::Dorian, &[0, 2, 3, 5, 7, 9, 10]),
            (Scale::Phrygian, &[0, 1, 3, 5, 7, 8, 10]),
            (Scale::Lydian, &[0, 2, 4, 6, 7, 9, 11]),
            (Scale::Mixolydian, &[0, 2, 4, 5, 7, 9, 10]),
            (Scale::Locrian, &[0, 1, 3, 5, 6, 8, 10]),
            (Scale::MajorPentatonic, &[0, 2, 4, 7, 9]),
            (Scale::MinorPentatonic, &[0, 3, 5, 7, 10]),
            (Scale::Blues, &[0, 3, 5, 6, 7, 10]),
            (Scale::WholeTone, &[0, 2, 4, 6, 8, 10]),
            (Scale::Chromatic, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
            (Scale::PhrygianDominant, &[0, 1, 4, 5, 7, 8, 10]),
            (Scale::HungarianMinor, &[0, 2, 3, 6, 7, 8, 11]),
        ];
        assert_eq!(Scale::ALL.len(), expected.len());
        for (scale, intervals) in expected {
            assert_eq!(scale.intervals(), intervals, "{scale:?}");
            assert!(Scale::ALL.contains(&scale));
        }
    }

    #[test]
    fn degrees_wrap_signed_edges_and_respect_midi_bounds() {
        let major = (1..=8)
            .map(|degree| degree_to_key(0, Scale::Major, degree, 4).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(major, [60, 62, 64, 65, 67, 69, 71, 72]);
        assert_eq!(degree_to_key(0, Scale::Major, 0, 4), Some(59));
        assert_eq!(degree_to_key(0, Scale::Major, -1, 4), Some(57));
        assert_eq!(degree_to_key(0, Scale::Major, -6, 4), Some(48));
        assert_eq!(degree_to_key(9, Scale::HarmonicMinor, 1, 4), Some(69));
        assert_eq!(degree_to_key(9, Scale::HarmonicMinor, 7, 4), Some(80));
        assert_eq!(degree_to_key(9, Scale::HarmonicMinor, 8, 4), Some(81));
        assert_eq!(degree_to_key(0, Scale::Major, i32::MIN, 4), None);
        assert_eq!(degree_to_key(0, Scale::Major, 1, -2), None);
        assert_eq!(degree_to_key(0, Scale::Major, 1, 9), Some(120));
        assert_eq!(degree_to_key(0, Scale::Major, 8, 9), None);
    }

    #[test]
    fn contains_checks_pitch_classes_for_any_octave() {
        for key in [60, 62, 64, 65, 67, 69, 71, 72, 79, 84] {
            assert!(contains(key, 0, Scale::Major), "{key}");
        }
        for key in [58, 61, 63, 66, 68, 70, 73] {
            assert!(!contains(key, 0, Scale::Major), "{key}");
        }
        assert!(contains(68, 9, Scale::HarmonicMinor));
        assert!(!contains(67, 9, Scale::HarmonicMinor));
        assert!(contains(72, 9, Scale::HarmonicMinor));
        assert!(contains(61, 0, Scale::Chromatic));
    }

    #[test]
    fn snapping_handles_in_scale_boundaries_and_ties() {
        let up = SnapDirection::Up;
        let down = SnapDirection::Down;
        let nearest = SnapDirection::Nearest;
        for key in [60, 62, 64, 65, 67, 69, 71, 72, 79] {
            for direction in [up, down, nearest] {
                assert_eq!(snap(key, 0, Scale::Major, direction), key);
            }
        }
        assert_eq!(snap(61, 0, Scale::Major, up), 62);
        assert_eq!(snap(61, 0, Scale::Major, down), 60);
        assert_eq!(snap(61, 0, Scale::Major, nearest), 60);
        assert_eq!(snap(63, 0, Scale::Major, up), 64);
        assert_eq!(snap(63, 0, Scale::Major, down), 62);
        assert_eq!(snap(70, 0, Scale::Major, up), 71);
        assert_eq!(snap(70, 0, Scale::Major, down), 69);
        assert_eq!(snap(73, 0, Scale::Major, up), 74);
        assert_eq!(snap(73, 0, Scale::Major, down), 72);
        assert_eq!(snap(66, 0, Scale::Major, up), 67);
        assert_eq!(snap(66, 0, Scale::Major, down), 65);
        assert_eq!(snap(66, 0, Scale::Major, nearest), 65);
        assert_eq!(snap(67, 9, Scale::HarmonicMinor, up), 68);
        assert_eq!(snap(67, 9, Scale::HarmonicMinor, down), 65);
        assert_eq!(snap(70, 0, Scale::MajorPentatonic, up), 72);
        assert_eq!(snap(70, 0, Scale::MajorPentatonic, down), 69);
        assert_eq!(snap(0, 2, Scale::Major, down), 0);
        assert_eq!(snap(0, 2, Scale::Major, up), 1);
        assert_eq!(snap(127, 1, Scale::Major, up), 127);
        assert_eq!(snap(127, 1, Scale::Major, down), 126);
    }

    #[test]
    fn duration_weighted_detection_finds_c_major_and_a_harmonic_minor() {
        let c_run = duration_weighted_histogram(
            (1..=8).map(|degree| (degree_to_key(0, Scale::Major, degree, 4).unwrap(), 1.0)),
        );
        let ranked = detect_key(&c_run);
        assert_eq!(ranked.len(), 3);
        assert_eq!((ranked[0].root, ranked[0].scale), (0, Scale::Major));
        assert!(ranked[0].score > ranked[1].score);
        assert_ne!((ranked[0].root, ranked[0].scale), (9, Scale::NaturalMinor));

        // Harmonic minor raises G to G#: G# is present and G is absent, yet
        // the run must still be detected as A minor.
        let a_harmonic = histogram((1..=8).map(|degree| {
            (
                degree_to_key(9, Scale::HarmonicMinor, degree, 4).unwrap(),
                0.25,
            )
        }));
        assert!(a_harmonic[8] > 0.0);
        assert_eq!(a_harmonic[7], 0.0);
        let ranked = detect_key(&a_harmonic);
        assert_eq!(ranked.len(), 3);
        assert_eq!((ranked[0].root, ranked[0].scale), (9, Scale::NaturalMinor));
        assert!(ranked[0].score > ranked[1].score);

        let weighted = histogram([(60, 4.0), (64, 2.0), (67, 1.0), (60, 1.0)]);
        assert_eq!(weighted[0], 5.0);
        assert_eq!(weighted[4], 2.0);
        assert_eq!(weighted[7], 1.0);
        assert_eq!(weighted.iter().sum::<f64>(), 8.0);
    }

    #[test]
    fn profiles_correlate_perfectly_and_flat_histograms_are_empty() {
        for (root, scale, profile) in [
            (0_u8, Scale::Major, &MAJOR_PROFILE),
            (9, Scale::NaturalMinor, &MINOR_PROFILE),
        ] {
            let mut chroma = [0.0; 12];
            for (pc, value) in chroma.iter_mut().enumerate() {
                *value = profile[(pc + 12 - usize::from(root)) % 12];
            }
            let ranked = detect_key(&chroma);
            assert_eq!((ranked[0].root, ranked[0].scale), (root, scale));
            assert!((ranked[0].score - 1.0).abs() < 1e-12);
            assert_eq!(ranked, detect_key(&chroma));
        }
        assert!(detect_key(&[0.0; 12]).is_empty());
        assert!(detect_key(&[3.0; 12]).is_empty());
        let mut bad = [0.0; 12];
        bad[0] = f64::NAN;
        assert!(detect_key(&bad).is_empty());
    }

    #[test]
    fn detection_is_scale_invariant_and_guards_extremes() {
        let c_run = duration_weighted_histogram(
            (1..=8).map(|degree| (degree_to_key(0, Scale::Major, degree, 4).unwrap(), 1.0)),
        );
        let d_run = duration_weighted_histogram(
            (1..=8).map(|degree| (degree_to_key(2, Scale::Major, degree, 4).unwrap(), 1.0)),
        );
        let base_c = detect_key(&c_run);
        let base_d = detect_key(&d_run);
        assert_eq!((base_d[0].root, base_d[0].scale), (2, Scale::Major));
        for factor in [1e-250, 1e250] {
            for (source, base, expected) in [
                (&c_run, &base_c, (0, Scale::Major)),
                (&d_run, &base_d, (2, Scale::Major)),
            ] {
                let scaled = (*source).map(|weight| weight * factor);
                let ranked = detect_key(&scaled);
                assert_eq!(ranked.len(), base.len());
                assert_eq!(
                    (ranked[0].root, ranked[0].scale),
                    expected,
                    "factor {factor}"
                );
                for (got, want) in ranked.iter().zip(base) {
                    assert_eq!((got.root, got.scale), (want.root, want.scale));
                    assert!((got.score - want.score).abs() < 1e-12);
                }
            }
        }
        let huge = histogram([
            (60, f64::MAX),
            (62, f64::MAX),
            (64, f64::MAX),
            (65, f64::MAX),
            (67, f64::MAX),
            (69, f64::MAX),
            (71, f64::MAX),
        ]);
        let ranked = detect_key(&huge);
        assert_eq!((ranked[0].root, ranked[0].scale), (0, Scale::Major));
        assert!(ranked.iter().all(|candidate| candidate.score.is_finite()));
        let unit = histogram([
            (60, 1.0),
            (62, 1.0),
            (64, 1.0),
            (65, 1.0),
            (67, 1.0),
            (69, 1.0),
            (71, 1.0),
        ]);
        assert_eq!(ranked, detect_key(&unit));
        assert!(detect_key(&[f64::MAX; 12]).is_empty());
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            for mut histogram in [[0.0; 12], [1.0; 12]] {
                histogram[5] = bad;
                assert!(detect_key(&histogram).is_empty());
            }
        }
    }

    #[test]
    fn project_key_codec_round_trips_and_preserves_unknown_data() {
        let key = ProjectKey::new(9, Scale::NaturalMinor).unwrap();
        assert_eq!(
            key.to_value().unwrap(),
            json!({"version": 1, "root": 9, "scale": "natural-minor"})
        );
        assert_eq!(ProjectKey::read(&doc()).unwrap(), None);
        let fresh = key.apply(&doc()).unwrap();
        assert_eq!(ProjectKey::read(&fresh).unwrap(), Some(key));

        let original = doc().with_passthrough(Passthrough::from_json(
            json!({
                "root": {"future": 1},
                "extensions": {"com.example.other": {"keep": true}}
            })
            .to_string(),
        ));
        let updated = key.apply(&original).unwrap();
        assert_eq!(ProjectKey::read(&updated).unwrap(), Some(key));
        let saved: Value = serde_json::from_str(updated.passthrough().as_json().unwrap()).unwrap();
        assert_eq!(saved["root"], json!({"future": 1}));
        assert_eq!(
            saved["extensions"]["com.example.other"],
            json!({"keep": true})
        );
        assert_eq!(
            saved["extensions"]["org.rizzdaw.key"],
            json!({"version": 1, "root": 9, "scale": "natural-minor"})
        );

        let replacement = ProjectKey::new(0, Scale::Major).unwrap();
        let replaced = replacement.apply(&updated).unwrap();
        assert_eq!(ProjectKey::read(&replaced).unwrap(), Some(replacement));
        let saved: Value = serde_json::from_str(replaced.passthrough().as_json().unwrap()).unwrap();
        assert_eq!(saved["root"], json!({"future": 1}));
        assert_eq!(
            saved["extensions"]["com.example.other"],
            json!({"keep": true})
        );
        assert_eq!(
            saved["extensions"]["org.rizzdaw.key"],
            json!({"version": 1, "root": 0, "scale": "major"})
        );

        assert!(ProjectKey::new(12, Scale::Major).is_err());
        for bad in [
            json!({"version": 2, "root": 0, "scale": "major"}),
            json!({"version": 1, "root": 12, "scale": "major"}),
            json!({"version": 1, "root": 0, "scale": "not-a-scale"}),
            json!({"version": 1, "root": 0, "scale": "major", "extra": 1}),
            json!({"version": 1, "root": 0}),
            Value::Null,
            json!([]),
        ] {
            let corrupt = doc().with_passthrough(Passthrough::from_json(
                json!({
                    "root": {"custom": 1},
                    "extensions": {
                        "com.example.other": {"keep": true},
                        "org.rizzdaw.key": bad.clone()
                    }
                })
                .to_string(),
            ));
            let before = corrupt.passthrough().as_json().unwrap().to_owned();
            assert!(ProjectKey::from_value(bad.clone()).is_err());
            assert!(ProjectKey::read(&corrupt).is_err());
            assert!(key.apply(&corrupt).is_err());
            assert_eq!(corrupt.passthrough().as_json().unwrap(), before);
            assert_eq!(
                before,
                json!({
                    "root": {"custom": 1},
                    "extensions": {
                        "com.example.other": {"keep": true},
                        "org.rizzdaw.key": bad
                    }
                })
                .to_string()
            );
        }
        let malformed = doc().with_passthrough(Passthrough::from_json(
            json!({"extensions": []}).to_string(),
        ));
        assert!(key.apply(&malformed).is_err());
    }
}
