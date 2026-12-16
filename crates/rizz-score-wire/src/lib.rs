//! CR-014 worker-side byte spans. `serde_json` still parses each token. Its
//! streaming byte offset lets us keep the exact source without enabling the
//! global `raw_value` feature, which reinterprets some opaque vendor keys.

use serde::de::{DeserializeOwned, IgnoredAny};

/// Clip extension containing the editable score.
pub const KEY: &str = "org.rizzdaw.forge-score";
/// Maximum UTF-8 bytes in an encoded source clip.
pub const MAX_ENTRY: usize = 128 * 1024;
/// Maximum UTF-8 bytes in an encoded score.
pub const MAX_BYTES: usize = 1024 * 1024;
/// Maximum source clips per score.
pub const MAX_CLIPS: usize = 256;

/// A malformed or ambiguous wire object. Never use it as a live source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Invalid;

fn trim(text: &str) -> &str {
    text.trim_start_matches([' ', '\n', '\r', '\t'])
}

fn take<'a, T: DeserializeOwned>(rest: &mut &'a str) -> Result<(T, &'a str), Invalid> {
    let text = trim(rest);
    let mut stream = serde_json::Deserializer::from_str(text).into_iter::<T>();
    let item = stream.next().ok_or(Invalid)?.map_err(|_| Invalid)?;
    let (raw, tail) = text.split_at(stream.byte_offset());
    *rest = trim(tail);
    Ok((item, raw))
}

/// Select a single top-level field, preserving the encoded value verbatim.
///
/// # Errors
/// A non-object, malformed input or a repeated requested field.
pub fn field<'a>(text: &'a str, name: &str) -> Result<Option<&'a str>, Invalid> {
    let mut rest = trim(trim(text).strip_prefix('{').ok_or(Invalid)?);
    let mut found = None;
    if !rest.starts_with('}') {
        loop {
            let (key, _) = take::<String>(&mut rest)?;
            rest = rest.strip_prefix(':').ok_or(Invalid)?;
            let (_, value) = take::<IgnoredAny>(&mut rest)?;
            if key == name && found.replace(value).is_some() {
                return Err(Invalid);
            }
            let Some(tail) = rest.strip_prefix(',') else {
                break;
            };
            rest = tail;
        }
    }
    if !trim(rest.strip_prefix('}').ok_or(Invalid)?).is_empty() {
        return Err(Invalid);
    }
    Ok(found)
}

/// Visit array elements as raw JSON. This also works on large project arrays
/// without collecting a second copy of every track or clip.
///
/// # Errors
/// A non-array, malformed input or a visitor refusal.
pub fn elements<'a>(
    text: &'a str,
    mut visit: impl FnMut(&'a str) -> Result<(), Invalid>,
) -> Result<(), Invalid> {
    let mut rest = trim(trim(text).strip_prefix('[').ok_or(Invalid)?);
    if !rest.starts_with(']') {
        loop {
            let (_, value) = take::<IgnoredAny>(&mut rest)?;
            visit(value)?;
            let Some(tail) = rest.strip_prefix(',') else {
                break;
            };
            rest = tail;
        }
    }
    if !trim(rest.strip_prefix(']').ok_or(Invalid)?).is_empty() {
        return Err(Invalid);
    }
    Ok(())
}

/// The same admission check applies to saved bytes and in-memory edits.
///
/// # Errors
/// Missing or oversized source records, or positional tuples instead of objects.
pub fn entries(score: &str) -> Result<Vec<&str>, Invalid> {
    if score.len() > MAX_BYTES {
        return Err(Invalid);
    }
    let mut result = Vec::new();
    elements(field(score, "clips")?.ok_or(Invalid)?, |clip| {
        if !clip.starts_with('{') || clip.len() > MAX_ENTRY || result.len() == MAX_CLIPS {
            return Err(Invalid);
        }
        result.push(clip);
        Ok(())
    })?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_and_escapes_preserve_source_offsets() {
        let text = r#"{"nested":{"clips":null}, "cli\u0070s" : [ { "x":"},]💿" },{} ], "v":1}"#;
        assert_eq!(entries(text).unwrap(), [r#"{ "x":"},]💿" }"#, "{}"]);
        assert!(entries(r#"{"clips":[],"cl\u0069ps":[]}"#).is_err());
        assert!(entries(r#"{"clips":[[1,2]]}"#).is_err());
        assert!(entries(r#"{"clips":[{},]}"#).is_err());
    }

    #[test]
    fn exact_entry_limit_includes_braces() {
        for size in [MAX_ENTRY, MAX_ENTRY + 1] {
            let score = format!("{{\"clips\":[{{{}}}]}}", " ".repeat(size - 2));
            assert_eq!(entries(&score).is_ok(), size == MAX_ENTRY);
        }
    }
}
