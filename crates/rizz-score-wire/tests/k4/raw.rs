//! Candidate tokens only. No owner lookup or v1 admission.
use rizz_score_wire::{Invalid, MAX_BYTES, elements};
use serde::de::{DeserializeOwned, IgnoredAny};
use std::collections::{BTreeMap, btree_map::Entry};

pub(super) type Fields<'a> = BTreeMap<String, &'a str>;
pub(super) type Check<T> = Result<T, Invalid>;
const SPACE: [char; 4] = [' ', '\t', '\n', '\r'];

// Bound nesting before even IgnoredAny walks a container. Count compact bytes
// by removing only JSON whitespace outside strings. Syntax is checked below.
pub(super) fn token(bytes: &[u8], inner: bool) -> Check<&str> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| Invalid)?
        .trim_matches(SPACE);
    // Count the received token, including interior whitespace and escapes.
    // Separators around the token belong to its enclosing document.
    if text.len() > MAX_BYTES {
        return Err(Invalid);
    }
    let mut compact = if inner {
        r#"{"version":2,"instrument":"synth","midi":}"#.len()
    } else {
        0
    };
    let mut depth = 0_usize;
    let mut quoted = false;
    let mut escaped = false;
    for b in text.bytes() {
        if quoted {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                quoted = false;
            }
        } else {
            match b {
                b' ' | b'\t' | b'\n' | b'\r' => continue,
                b'"' => quoted = true,
                b'[' | b'{' => {
                    depth += 1;
                    if depth + usize::from(inner) > 16 {
                        return Err(Invalid);
                    }
                }
                b']' | b'}' => depth = depth.checked_sub(1).ok_or(Invalid)?,
                _ => (),
            }
        }
        compact += 1;
    }
    if quoted || depth != 0 || compact > MAX_BYTES {
        return Err(Invalid);
    }
    inspect(text)?;
    Ok(text)
}

fn take<'a, T: DeserializeOwned>(rest: &mut &'a str) -> Check<(T, &'a str)> {
    let text = rest.trim_start_matches(SPACE);
    let mut stream = serde_json::Deserializer::from_str(text).into_iter::<T>();
    let parsed = stream.next().ok_or(Invalid)?.map_err(|_| Invalid)?;
    let (span, tail) = text.split_at(stream.byte_offset());
    *rest = tail.trim_start_matches(SPACE);
    Ok((parsed, span))
}

// Like score-wire field(), but check *every* decoded name and borrow all
// values in this scope. Never overwrite an earlier occurrence.
pub(super) fn object(text: &str) -> Check<Fields<'_>> {
    let mut rest = text
        .strip_prefix('{')
        .ok_or(Invalid)?
        .trim_start_matches(SPACE);
    let mut fields = Fields::new();
    if !rest.starts_with('}') {
        loop {
            let (key, _) = take::<String>(&mut rest)?;
            rest = rest.strip_prefix(':').ok_or(Invalid)?;
            let (_, span) = take::<IgnoredAny>(&mut rest)?;
            let Entry::Vacant(slot) = fields.entry(key) else {
                return Err(Invalid);
            };
            slot.insert(span);
            let Some(next) = rest.strip_prefix(',') else {
                break;
            };
            rest = next;
        }
    }
    if rest != "}" {
        return Err(Invalid);
    }
    Ok(fields)
}

fn inspect(text: &str) -> Check<()> {
    if text.starts_with('{') {
        for value in object(text)?.values() {
            inspect(value)?;
        }
    } else if text.starts_with('[') {
        elements(text, inspect)?;
    } else if text.starts_with('"') {
        string(text)?;
    } else {
        serde_json::from_str::<IgnoredAny>(text).map_err(|_| Invalid)?;
    }
    Ok(())
}

pub(super) fn string(text: &str) -> Check<String> {
    serde_json::from_str(text).map_err(|_| Invalid)
}

pub(super) fn get<'a>(fields: &Fields<'a>, key: &str) -> Check<&'a str> {
    fields.get(key).copied().ok_or(Invalid)
}

pub(super) fn version(fields: &Fields<'_>) -> Check<u32> {
    let raw = get(fields, "version")?;
    if raw.len() > 10 || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Invalid);
    }
    raw.parse().map_err(|_| Invalid)
}

// JSON syntax already excludes a leading plus, leading zeroes and whitespace.
pub(super) fn integer(raw: &str, min: i32, max: i32) -> Check<i32> {
    if raw.len() > 6 || raw == "-0" {
        return Err(Invalid);
    }
    let n = raw.parse::<i32>().map_err(|_| Invalid)?;
    (min..=max).contains(&n).then_some(n).ok_or(Invalid)
}
