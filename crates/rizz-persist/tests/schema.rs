//! Checks the project and preset schemas against what the writer
//! produces, using a small in-test validator for the JSON Schema keywords
//! the schema uses (`pattern`/`format` are not evaluated).

mod common;

use std::path::PathBuf;

use common::{TestCodec, sample_document};
use rizz_persist::{Extensions, Preset, to_json_bytes};
use serde_json::{Value, json};

fn load_schema(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/schema")
        .join(name);
    let mut schema: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
    if name == "rizz-project-v2.schema.json" {
        let reference = &mut schema["properties"]["project"]["$ref"];
        assert_eq!(*reference, "rizz-project-v1.schema.json#/$defs/project");
        *reference = json!("#/$defs/project");
        schema["$defs"] = load_schema("rizz-project-v1.schema.json")["$defs"].take();
    }
    schema
}

fn resolve<'a>(root: &'a Value, r: &str) -> &'a Value {
    let path = r.strip_prefix("#/").expect("local ref");
    path.split('/').fold(root, |v, k| &v[k])
}

fn type_ok(t: &str, v: &Value) -> bool {
    match t {
        "object" => v.is_object(),
        "array" => v.is_array(),
        "string" => v.is_string(),
        "boolean" => v.is_boolean(),
        "number" => v.is_number(),
        "integer" => v.is_i64() || v.is_u64(),
        "null" => v.is_null(),
        other => panic!("unsupported type {other}"),
    }
}

/// Returns error paths (empty = valid).
fn validate(root: &Value, schema: &Value, v: &Value, at: &str, errs: &mut Vec<String>) {
    let s = match schema {
        Value::Bool(true) => return,
        Value::Bool(false) => {
            errs.push(format!("{at}: false schema"));
            return;
        }
        Value::Object(s) => s,
        _ => panic!("bad schema at {at}"),
    };
    validate_rest(root, s, v, at, errs);
}

fn validate_rest(
    root: &Value,
    s: &serde_json::Map<String, Value>,
    v: &Value,
    at: &str,
    errs: &mut Vec<String>,
) {
    for (k, kv) in s {
        match k.as_str() {
            "type" => {
                if !type_ok(kv.as_str().unwrap(), v) {
                    errs.push(format!("{at}: expected {kv}"));
                }
            }
            "const" => {
                if v != kv {
                    errs.push(format!("{at}: expected const {kv}"));
                }
            }
            "enum" => {
                if !kv.as_array().unwrap().contains(v) {
                    errs.push(format!("{at}: not in enum {kv}"));
                }
            }
            "required" => {
                if let Some(o) = v.as_object() {
                    for r in kv.as_array().unwrap() {
                        if !o.contains_key(r.as_str().unwrap()) {
                            errs.push(format!("{at}: missing {r}"));
                        }
                    }
                }
            }
            "properties" => {
                if let Some(o) = v.as_object() {
                    for (pk, ps) in kv.as_object().unwrap() {
                        if let Some(pv) = o.get(pk) {
                            validate(root, ps, pv, &format!("{at}/{pk}"), errs);
                        }
                    }
                }
            }
            "additionalProperties" => {
                if let Some(o) = v.as_object() {
                    let known = s.get("properties").and_then(Value::as_object);
                    for (pk, pv) in o {
                        if known.is_none_or(|k| !k.contains_key(pk)) {
                            validate(root, kv, pv, &format!("{at}/{pk}"), errs);
                        }
                    }
                }
            }
            "items" => {
                if let Some(a) = v.as_array() {
                    for (i, iv) in a.iter().enumerate() {
                        validate(root, kv, iv, &format!("{at}/{i}"), errs);
                    }
                }
            }
            "minimum" => {
                if let Some(n) = v.as_f64()
                    && n < kv.as_f64().unwrap()
                {
                    errs.push(format!("{at}: below minimum {kv}"));
                }
            }
            "maximum" => {
                if let Some(n) = v.as_f64()
                    && n > kv.as_f64().unwrap()
                {
                    errs.push(format!("{at}: above maximum {kv}"));
                }
            }
            "oneOf" | "anyOf" => {
                let n = kv
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|sub| {
                        let mut e = Vec::new();
                        validate(root, sub, v, at, &mut e);
                        e.is_empty()
                    })
                    .count();
                let ok = if k == "oneOf" { n == 1 } else { n >= 1 };
                if !ok {
                    errs.push(format!("{at}: {k} matched {n}"));
                }
            }
            "not" => {
                let mut e = Vec::new();
                validate(root, kv, v, at, &mut e);
                if e.is_empty() {
                    errs.push(format!("{at}: matched 'not'"));
                }
            }
            "if" => {
                let mut e = Vec::new();
                validate(root, kv, v, at, &mut e);
                let branch = if e.is_empty() {
                    s.get("then")
                } else {
                    s.get("else")
                };
                if let Some(b) = branch {
                    validate(root, b, v, at, errs);
                }
            }
            "dependentRequired" => {
                if let Some(o) = v.as_object() {
                    for (dk, deps) in kv.as_object().unwrap() {
                        if o.contains_key(dk) {
                            for d in deps.as_array().unwrap() {
                                if !o.contains_key(d.as_str().unwrap()) {
                                    errs.push(format!("{at}: {dk} requires {d}"));
                                }
                            }
                        }
                    }
                }
            }
            "$ref" => validate(root, resolve(root, kv.as_str().unwrap()), v, at, errs),
            "$schema" | "$id" | "$defs" | "title" | "description" | "default" | "pattern"
            | "then" | "else" => {}
            other => panic!("validator does not support keyword {other}"),
        }
    }
}

fn errors(schema: &Value, v: &Value) -> Vec<String> {
    let mut e = Vec::new();
    validate(schema, schema, v, "", &mut e);
    e
}

fn sample() -> Value {
    serde_json::from_slice(
        &to_json_bytes(
            &sample_document(),
            &Extensions::default(),
            &TestCodec,
            false,
        )
        .unwrap(),
    )
    .unwrap()
}

#[test]
fn writer_output_conforms_to_schema() {
    let schema = load_schema("rizz-project-v2.schema.json");
    assert_eq!(errors(&schema, &sample()), Vec::<String>::new());
    // The migration fixture's expected output conforms too.
    let schema = load_schema("rizz-project-v1.schema.json");
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/projects/v0-synthetic.expected-v1.json");
    if let Ok(bytes) = std::fs::read(p) {
        let v: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(errors(&schema, &v), Vec::<String>::new());
    }
}

#[test]
fn schema_rejects_invalid_documents() {
    let schema = load_schema("rizz-project-v2.schema.json");
    type Mutation = Box<dyn Fn(&mut Value)>;
    let cases: Vec<(&str, Mutation)> = vec![
        ("root tag", Box::new(|v| v["rizz"] = json!("preset"))),
        ("version", Box::new(|v| v["schema_version"] = json!(3))),
        (
            "tempo",
            Box::new(|v| v["project"]["tempo_bpm"] = json!(1000)),
        ),
        (
            "volume",
            Box::new(|v| v["project"]["tracks"][0]["volume_db"] = json!(7.0)),
        ),
        (
            "db string",
            Box::new(|v| v["project"]["tracks"][0]["volume_db"] = json!("inf")),
        ),
        (
            "pan",
            Box::new(|v| v["project"]["tracks"][0]["pan"] = json!(1.5)),
        ),
        (
            "kind",
            Box::new(|v| v["project"]["tracks"][0]["kind"] = json!("midi")),
        ),
        (
            "fade shape",
            Box::new(|v| v["project"]["tracks"][0]["clips"][0]["fade_shape"] = json!("cubic")),
        ),
        (
            "length",
            Box::new(|v| v["project"]["tracks"][0]["clips"][0]["length_ticks"] = json!(0)),
        ),
        (
            "device type",
            Box::new(|v| {
                v["project"]["tracks"][0]["devices"][0]["type"] = json!("builtin.future_effect")
            }),
        ),
        (
            "clap without id",
            Box::new(|v| {
                v["project"]["tracks"][0]["devices"][1]
                    .as_object_mut()
                    .unwrap()
                    .remove("plugin_id");
            }),
        ),
        (
            "plugin field on builtin",
            Box::new(|v| v["project"]["tracks"][0]["devices"][0]["state_b64"] = json!("AA==")),
        ),
        (
            "half loop",
            Box::new(|v| {
                v["project"]["loop"]
                    .as_object_mut()
                    .unwrap()
                    .remove("end_ticks");
            }),
        ),
        (
            "missing media field",
            Box::new(|v| {
                v["project"]["media"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("blake3");
            }),
        ),
        (
            "param object",
            Box::new(|v| v["project"]["tracks"][0]["devices"][0]["params"]["x"] = json!({})),
        ),
    ];
    for (name, mutate) in cases {
        let mut v = sample();
        mutate(&mut v);
        assert!(
            !errors(&schema, &v).is_empty(),
            "schema accepted invalid case: {name}"
        );
    }
    // Unknown fields are allowed (passthrough).
    let mut v = sample();
    v["project"]["future"] = json!(1);
    v["project"]["tracks"][0]["future"] = json!({"a": 1});
    assert!(errors(&schema, &v).is_empty());
}

#[test]
fn preset_schema() {
    let schema = load_schema("rizz-preset-v1.schema.json");
    let slot = rizz_core::DeviceSlot::new(
        rizz_core::DeviceId::from_u128(1),
        rizz_core::DeviceKind::Builtin(rizz_core::BuiltinKind::Filter),
    )
    .with_params(rizz_core::ParamValues::new().with("mode", 1.0));
    let v: Value =
        serde_json::from_slice(&Preset::from_device(&slot, "x").to_json(&TestCodec).unwrap())
            .unwrap();
    assert!(errors(&schema, &v).is_empty());
    assert!(
        !errors(
            &schema,
            &json!({"rizz":"preset","schema_version":1,"device_type":"clap","name":"x"})
        )
        .is_empty()
    );
}
