//! `intents apply` binds a template to the inspected bytes and returns a plan.
use super::{
    EXIT_INVALID_PROJECT, EXIT_USAGE, Failure, OsString, Path, Result, Value, batch, json, load,
    state,
};

fn usage() -> Failure {
    Failure::new(
        "usage",
        "expected intents apply <id> <project> [--revision HASH] [--param NAME=VALUE]...",
        EXIT_USAGE,
    )
}

pub(super) fn plan(args: &[OsString]) -> Result<Value> {
    let [verb, id, path, options @ ..] = args else {
        return Err(usage());
    };
    let (pairs, remainder) = options.as_chunks::<2>();
    if verb != "apply" || !remainder.is_empty() {
        return Err(usage());
    }
    let id = id.to_str().ok_or_else(usage)?;
    let mut params = Vec::new();
    let mut expected = None;
    for [option, value] in pairs {
        let token = value.to_str().ok_or_else(usage)?;
        match option.to_str() {
            Some("--param") if token.contains('=') => params.push(token.to_owned()),
            Some("--revision") if expected.is_none() => expected = Some(token),
            _ => return Err(usage()),
        }
    }
    let source = Path::new(path);
    let (revision, loaded) = load(source)?;
    if expected.is_some_and(|pin| pin != revision) {
        return Err(Failure::new(
            "stale_revision",
            "source revision differs; inspect again",
            EXIT_INVALID_PROJECT,
        ));
    }
    if loaded.read_only || !loaded.warnings.is_empty() {
        return Err(Failure::project(
            "resolve project warnings or read-only status before planning intents",
        ));
    }
    let view = state(&loaded.document, &loaded.extensions)?;
    let proposal = crate::intents::bind(id, &params, &revision, &loaded.document, &view)
        .map_err(|e| Failure::new("invalid_intent", e, EXIT_USAGE))?;
    match proposal {
        Some(recipe) => batch::plan_intent(source, recipe),
        None => Ok(json!({"dry_run":true, "changed":false, "actions":0,
            "source_revision":revision, "recipe":null, "warnings":[], "state":view})),
    }
}
