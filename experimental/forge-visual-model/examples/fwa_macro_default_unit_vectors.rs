use rizz_core::{DeviceId, TrackId};
use rizz_dsp::forge::params::{DESCRIPTORS, Taper};
use rizz_vm::forge::Target;
use rizz_vm::forge::vectors::validate_macro_strip_vectors;
use serde_json::json;

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 19,
    }
}

fn taper_json(taper: Taper) -> serde_json::Value {
    match taper {
        Taper::Linear => json!({"kind":"linear"}),
        Taper::Log => json!({"kind":"log"}),
        Taper::Integer => json!({"kind":"integer"}),
        Taper::Choice(choices) => json!({"kind":"choice","choices":choices}),
    }
}

fn main() {
    let macro_report = validate_macro_strip_vectors(target()).expect("macro strip vectors");
    let rows = DESCRIPTORS
        .iter()
        .map(|descriptor| {
            let default_normalized = descriptor.normalize(f64::from(descriptor.default));
            let default_roundtrip = default_normalized.and_then(|x| descriptor.denormalize(x));
            json!({
                "key": descriptor.key,
                "unit": descriptor.unit,
                "minimum": descriptor.min,
                "maximum": descriptor.max,
                "default": descriptor.default,
                "taper": taper_json(descriptor.taper),
                "smoothingMs": descriptor.smoothing_ms,
                "help": descriptor.help,
                "defaultNormalized": default_normalized,
                "defaultRoundtrip": default_roundtrip,
                "continuous": !matches!(descriptor.taper, Taper::Integer | Taper::Choice(_)),
                "boolean": descriptor.is_boolean(),
            })
        })
        .collect::<Vec<_>>();
    let macro_rows = rows
        .iter()
        .filter(|row| {
            row["key"]
                .as_str()
                .is_some_and(|key| key.starts_with("macro") && key.len() == 6)
        })
        .cloned()
        .collect::<Vec<_>>();
    let fixture = json!({
        "fixture":"fwa-macro-default-unit-vectors",
        "schema":1,
        "source":"canonical rizz-vm validate_macro_strip_vectors plus rizz-dsp V1 descriptor catalog; visual crate owns no macro/control implementation",
        "descriptorCatalog":{
            "count":DESCRIPTORS.len(),
            "ordering":"canonical catalog order; never persist array indices",
            "rows":rows,
        },
        "macroGolden":{
            "keys":["macro1","macro2","macro3","macro4","macro5","macro6","macro7","macro8"],
            "rows":macro_rows,
            "strip":macro_report,
        },
        "defaultUnitLaw":"continuous rows expose canonical normalize(default) and denormalize(normalize(default)); integer/choice rows expose null because physical normalized interpolation is not applicable",
        "unavailable":[
            {"case":"array index as persistent automation identity","result":null},
            {"case":"host/preset performance shortcut ownership in macro strip","result":"not applicable: strip is patch-owned macro1..macro8 matrix sources only"},
            {"case":"live modulation playback in static macro route endpoints","result":null}
        ]
    });
    println!("{}", serde_json::to_string(&fixture).expect("fixture json"));
}
