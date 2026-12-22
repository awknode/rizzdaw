use rizz_dsp::forge::params::{Registry, Taper, V1};
use rizz_vm::forge::control::{default_position, parse, position, readout, wire};
use serde_json::{Value, json};

fn taper_name(taper: Taper) -> &'static str {
    match taper {
        Taper::Linear => "linear",
        Taper::Log => "log",
        Taper::Integer => "integer",
        Taper::Choice(_) => "choice",
    }
}

fn probe(key: &str, text: &str) -> Result<Value, String> {
    let descriptor = V1::get(key).ok_or_else(|| format!("missing {key}"))?;
    match parse(descriptor, text) {
        Ok(value) => Ok(json!({
            "key":key,
            "text":text,
            "accepted":true,
            "wire":value,
            "normalized":position(descriptor,&value),
            "physical":value.as_f64().and_then(|x| descriptor.denormalize(x)),
        })),
        Err(error) => Ok(json!({
            "key":key,
            "text":text,
            "accepted":false,
            "error":error,
        })),
    }
}

fn precision_probe(key: &str, text: &str) -> Result<Value, String> {
    let descriptor = V1::get(key).ok_or_else(|| format!("missing {key}"))?;
    let input_wire = parse(descriptor, text).map_err(|error| format!("{key} {text}: {error}"))?;
    let display = readout(descriptor, &input_wire);
    let reparsed_wire =
        parse(descriptor, &display).map_err(|error| format!("{key} display {display}: {error}"))?;
    let normalized_error = position(descriptor, &reparsed_wire)
        .zip(position(descriptor, &input_wire))
        .map(|(reparsed, input)| (reparsed - input).abs());
    let physical_error = reparsed_wire
        .as_f64()
        .and_then(|x| descriptor.denormalize(x))
        .zip(input_wire.as_f64().and_then(|x| descriptor.denormalize(x)))
        .map(|(reparsed, input)| (reparsed - input).abs());
    let exact_wire_roundtrip = reparsed_wire == input_wire;
    Ok(json!({
        "key":key,
        "inputText":text,
        "inputWire":input_wire,
        "inputPhysical":input_wire.as_f64().and_then(|x| descriptor.denormalize(x)),
        "displayText":display,
        "reparsedWire":reparsed_wire,
        "exactWireRoundtrip":exact_wire_roundtrip,
        "normalizedError":normalized_error,
        "physicalError":physical_error,
    }))
}

fn main() -> Result<(), String> {
    let mut rows = Vec::new();
    for descriptor in V1.descriptors() {
        let default_wire = wire(descriptor, default_position(descriptor));
        let readout = readout(descriptor, &default_wire);
        let parsed = parse(descriptor, &readout);
        let (accepted, parsed_wire, error) = match parsed {
            Ok(value) => (true, Some(value), None),
            Err(error) => (false, None, Some(error)),
        };
        let exact_wire = parsed_wire.as_ref() == Some(&default_wire);
        let normalized_error = parsed_wire
            .as_ref()
            .and_then(|value| position(descriptor, value))
            .zip(position(descriptor, &default_wire))
            .map(|(parsed, original)| (parsed - original).abs());
        let physical_error = parsed_wire
            .as_ref()
            .and_then(|value| value.as_f64())
            .and_then(|x| descriptor.denormalize(x))
            .zip(
                default_wire
                    .as_f64()
                    .and_then(|x| descriptor.denormalize(x)),
            )
            .map(|(parsed, original)| (parsed - original).abs());
        rows.push(json!({
            "key":descriptor.key,
            "unit":descriptor.unit,
            "taper":taper_name(descriptor.taper),
            "defaultWire":default_wire,
            "defaultNormalized":position(descriptor,&default_wire),
            "defaultPhysical":default_wire.as_f64().and_then(|x| descriptor.denormalize(x)),
            "readout":readout,
            "parseAccepted":accepted,
            "parsedWire":parsed_wire,
            "exactWireRoundtrip":exact_wire,
            "normalizedError":normalized_error,
            "physicalError":physical_error,
            "error":error,
        }));
    }

    let accepted = rows
        .iter()
        .filter(|row| row["parseAccepted"] == true)
        .count();
    let exact = rows
        .iter()
        .filter(|row| row["exactWireRoundtrip"] == true)
        .count();
    let mut inexact_continuous: Vec<_> = rows
        .iter()
        .filter(|row| {
            row["parseAccepted"] == true
                && row["exactWireRoundtrip"] != true
                && matches!(row["taper"].as_str(), Some("linear" | "log"))
        })
        .cloned()
        .collect();
    inexact_continuous.sort_by(|a, b| {
        b["normalizedError"]
            .as_f64()
            .unwrap_or(0.)
            .total_cmp(&a["normalizedError"].as_f64().unwrap_or(0.))
    });
    let worst = inexact_continuous
        .iter()
        .take(12)
        .cloned()
        .collect::<Vec<_>>();
    let rejected = rows
        .iter()
        .filter(|row| row["parseAccepted"] != true)
        .count();
    let mut taper_counts = serde_json::Map::new();
    for taper in ["linear", "log", "integer", "choice"] {
        let matching: Vec<_> = rows.iter().filter(|row| row["taper"] == taper).collect();
        taper_counts.insert(
            taper.into(),
            json!({
                "count":matching.len(),
                "parseAccepted":matching.iter().filter(|row| row["parseAccepted"]==true).count(),
                "exactWireRoundtrip":matching.iter().filter(|row| row["exactWireRoundtrip"]==true).count(),
            }),
        );
    }

    let probes = [
        ("osc1.pos", "0,5"),
        ("osc1.pos", "0,625"),
        ("filter1.cutoff", "112,47 Hz"),
        ("filter1.cutoff", "8,800 Hz"),
        ("filter1.cutoff", "20,000 Hz"),
        ("filter1.cutoff", "1.234,56 Hz"),
        ("filter1.cutoff", "1,2,3 Hz"),
        ("filter1.cutoff", "8.8 kHz"),
        ("filter1.cutoff", "8.8k"),
        ("filter1.cutoff", "8800 Hz"),
        ("env1.attack", "250 ms"),
        ("env1.attack", "0.25 s"),
        ("env1.attack_curve", "−20 %"),
        ("env1.attack_curve", "-20 %"),
        ("filter1.cutoff", "20000 Hz"),
        ("filter1.cutoff", "20000.001 Hz"),
        ("filter1.cutoff", "20000.01 Hz"),
        ("filter1.cutoff", "20 Hz"),
        ("filter1.cutoff", "19.999999 Hz"),
        ("filter1.cutoff", "19.99999 Hz"),
        ("filter1.cutoff", "19.9 Hz"),
        ("filter1.cutoff", "NaN Hz"),
        ("filter1.cutoff", "inf Hz"),
        ("polyphony", "16"),
        ("polyphony", "16.0"),
        ("polyphony", "17"),
        ("polyphony", "33"),
        ("mode", "poly"),
        ("mode", "Poly"),
        ("lfo1.sync", "1/8T"),
        ("lfo1.bipolar", "On"),
        ("lfo1.bipolar", "off"),
        ("lfo1.bipolar", "2"),
    ]
    .into_iter()
    .map(|(key, text)| probe(key, text))
    .collect::<Result<Vec<_>, _>>()?;

    let precision_probes = [
        ("osc1.pos", "0.123456"),
        ("osc1.level", "0.333333"),
        ("filter1.cutoff", "1234.56 Hz"),
        ("env1.attack", "0.123456 s"),
        ("env1.attack_curve", "12.34 %"),
        ("glide.time", "1.23456 s"),
    ]
    .into_iter()
    .map(|(key, text)| precision_probe(key, text))
    .collect::<Result<Vec<_>, _>>()?;

    let live = [
        "filter1.cutoff",
        "filter2.cutoff",
        "osc1.pos",
        "osc2.pos",
        "osc1.level",
        "osc2.level",
        "glide.time",
    ];
    let live_positions = live
        .iter()
        .map(|key| {
            json!({
                "key":key,
                "descriptorIndex":V1.descriptors().iter().position(|d| d.key==*key),
                "liveDestination":V1::destination(key).is_some(),
            })
        })
        .collect::<Vec<_>>();

    let output = json!({
        "fixture":"fw16-precision-text-roundtrip",
        "schema":1,
        "source":"canonical rizz-dsp V1 descriptors plus rizz-vm scalar readout/parse laws",
        "descriptorCount":rows.len(),
        "roundtripRows":rows,
        "roundtripSummary":{
            "parseAccepted":accepted,
            "parseRejected":rejected,
            "exactWireRoundtrip":exact,
            "inexactWireRoundtrip":accepted-exact,
            "taperCounts":taper_counts,
            "worstInexactContinuous":worst,
        },
        "automationVisibilityBoundary":{
            "liveV1DestinationKeys":live,
            "liveV1DestinationRows":live_positions,
            "exposedLiveDestinationCount":7,
            "editingDiscoveryOnlyCount":rows.len()-7,
            "boundary":"only the first seven V1 descriptor indices have live V1 matrix destinations/host-backed automation keys; the remaining 387 descriptors are editing/discovery vocabulary hidden from that live automation surface by absence of a destination, not by display precision",
        },
        "textProbes":probes,
        "displayPrecisionStress":precision_probes,
        "unavailable":[
            "host locale-specific number keyboards and IME composition are outside the canonical parser; commas are interpreted only by the explicit decimal/grouping disambiguation law",
            "displayed roundtrip text is display precision, not a preservation guarantee for arbitrary normalized automation streams",
            "host parameter IDs, hidden-flag implementation details and plugin automation exposure are adapter-owned"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
