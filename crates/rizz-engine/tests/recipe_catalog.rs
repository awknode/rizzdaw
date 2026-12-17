//! Compatibility witness for the portable identity proposal. The fixture is
//! deliberately independent of FFT output, table order, and editorial copy.
use rizz_dsp::forge::{presets, recipes};
use serde_json::Value;
use std::collections::BTreeMap;

// Tuple order: exact case-sensitive name, family, proposed semantic revision.
// Schema and revisions are fixture data only, not a session wire format.
const SCHEMA: u32 = 1;
const CATALOG: &[(&str, &str, u32)] = &[
    ("Basic", "Basic", 1),
    ("Felt Tooth", "Basic", 1),
    ("Side Lit", "Basic", 1),
    ("Glass Pennant", "Basic", 1),
    ("Square Sail", "Basic", 1),
    ("Needle Flag", "Basic", 1),
    ("Underpass Choir", "Vowel", 1),
    ("Velvet Mouth", "Vowel", 1),
    ("Paper Tenor", "Vowel", 1),
    ("Clay Whistle", "Vowel", 1),
    ("Skyline Alto", "Vowel", 1),
    ("Helium Arcade", "Vowel", 1),
    ("Rope Burn", "Growl", 1),
    ("Drain Grate", "Growl", 1),
    ("Coil Jaw", "Growl", 1),
    ("Quarry Call", "Growl", 1),
    ("Split Throat", "Growl", 1),
    ("Zip Line", "Growl", 1),
    ("Cold Rivet", "Metal", 1),
    ("Tin Harbor", "Metal", 1),
    ("Fork Lift", "Metal", 1),
    ("Plate Rain", "Metal", 1),
    ("Wire Chime", "Metal", 1),
    ("Nickel Frost", "Metal", 1),
    ("Two Rungs", "Digital", 1),
    ("Pixel Kite", "Digital", 1),
    ("Byte Pebble", "Digital", 1),
    ("Amber Cursor", "Digital", 1),
    ("Grid Runner", "Digital", 1),
    ("Raster Bloom", "Digital", 1),
    ("Quiet Nave", "Organ", 1),
    ("Portico", "Organ", 1),
    ("Blue Shutters", "Organ", 1),
    ("Sunlit Loft", "Organ", 1),
    ("Gold Keys", "Organ", 1),
    ("Floodlit Hall", "Organ", 1),
    ("Slow Braid", "Reese", 1),
    ("Rubber Rail", "Reese", 1),
    ("Southbound", "Reese", 1),
    ("Storm Cable", "Reese", 1),
    ("Harbor Freight", "Reese", 1),
    ("Low Voltage", "Reese", 1),
    ("Sand Tray", "Noise", 1),
    ("Library Air", "Noise", 1),
    ("Night Gravel", "Noise", 1),
    ("Steam Tunnel", "Noise", 1),
    ("Cloud Break", "Noise", 1),
    ("White Rapids", "Noise", 1),
];

#[test]
fn factory_tables_have_unambiguous_portable_names() {
    let mut identities = BTreeMap::new();
    for &(name, family, revision) in CATALOG {
        assert_ne!(revision, 0);
        assert!(identities.insert(name, (SCHEMA, revision)).is_none());
        let recipe = recipes::find(name).unwrap_or_else(|| panic!("missing recipe {name}"));
        assert_eq!(format!("{:?}", recipe.family), family, "{name}");
        assert!(recipes::find(&name.to_lowercase()).is_none());
    }
    assert_eq!(identities.len(), recipes::ALL.len());
    let mut references = 0;
    for preset in presets::ALL {
        let patch: Value = serde_json::from_str(&preset.patch_json()).unwrap();
        let set = patch["set"].as_object().unwrap();
        for key in ["osc1.table", "osc2.table"] {
            let name = match set.get(key) {
                None => "Basic",
                Some(value) => value.as_str().expect("expected exact recipe name"),
            };
            assert!(
                identities.contains_key(name),
                "{} {key} {name}",
                preset.name
            );
            references += 1;
        }
    }
    assert_eq!(references, 256);
}
