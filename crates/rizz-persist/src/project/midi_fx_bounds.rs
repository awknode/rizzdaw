//! K5 stores its chain in track passthrough. Refuse ambiguous or over-budget
//! tokens before compaction can turn a protected record into an active one.
//! Leave version and effect semantics to the engine, including future fields.
use super::{
    Document, Extensions, ParamCodec, PersistError, ProjectFileV1, Value, score_bounds, to_dto,
};
use rizz_score_wire::{Invalid, elements, field};

const KEY: &str = "org.rizzdaw.midi-fx";
const LIMIT: usize = 16 * 1024;

fn invalid(_: Invalid) -> PersistError {
    PersistError::InvalidValue("Expected an unambiguous MIDI FX record of at most 16 KiB".into())
}

fn visit<'a>(
    text: &'a str,
    mut check: impl FnMut(&'a str) -> Result<(), Invalid>,
) -> Result<(), Invalid> {
    // Shape errors (including a newer schema) belong to project decoding.
    // The MIDI check only applies to extensions on named track objects.
    if !text.trim_start().starts_with('{') {
        return Ok(());
    }
    let Some(project) = field(text, "project")?.filter(|p| p.starts_with('{')) else {
        return Ok(());
    };
    let Some(tracks) = field(project, "tracks")?.filter(|t| t.starts_with('[')) else {
        return Ok(());
    };
    elements(tracks, |track| {
        if track.starts_with('{')
            && let Some(raw) = field(track, KEY)?
        {
            field(track, "id")?.ok_or(Invalid)?;
            check(raw)?;
        }
        Ok(())
    })
}

fn check(raw: &str) -> Result<(), Invalid> {
    if raw.len() > LIMIT || !score_bounds::unique_fields(raw) {
        return Err(Invalid);
    }
    Ok(())
}

// This ASCII name has no short JSON escapes. The actual lookup below always
// compares decoded keys, including equivalent Unicode escape spellings.
fn possible(text: &str) -> bool {
    text.contains(KEY) || text.contains("\\u")
}

pub(super) fn input(bytes: &[u8]) -> Result<(), PersistError> {
    let text = std::str::from_utf8(bytes).map_err(|e| PersistError::Json(e.to_string()))?;
    if possible(text)
        && let Err(err) = visit(text, check)
    {
        // Preserve syntax diagnostics without materializing a rejected record.
        serde_json::from_slice::<serde::de::IgnoredAny>(bytes)
            .map_err(|e| PersistError::Json(e.to_string()))?;
        return Err(invalid(err));
    }
    Ok(())
}

// A parsed supplement has no original byte span. Bound its compact encoding
// without allocating an unbounded second copy of the record.
pub(super) fn compact_size(dto: &ProjectFileV1) -> Result<(), PersistError> {
    for track in &dto.project.tracks {
        if let Some(record) = track.extra.get(KEY) {
            serde_json::to_writer(&mut [0u8; LIMIT][..], record).map_err(|_| invalid(Invalid))?;
        }
    }
    Ok(())
}

pub(super) fn checked_dto(
    doc: &Document,
    ext: &Extensions,
    codec: &dyn ParamCodec,
) -> Result<ProjectFileV1, PersistError> {
    for track in doc.tracks() {
        if let Some(text) = track.passthrough().as_json()
            && possible(text)
            && let Some(raw) = field(text, KEY).map_err(invalid)?
        {
            check(raw).map_err(invalid)?;
        }
    }
    let dto = to_dto(doc, ext, codec)?;
    compact_size(&dto)?;
    Ok(dto)
}

// Both writers have already checked the original passthrough. Pretty printing
// can itself exceed the bound: compact only those newly expanded FX tokens.
pub(super) fn for_save(bytes: Vec<u8>) -> Result<Vec<u8>, PersistError> {
    if bytes.len() <= LIMIT {
        return Ok(bytes);
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| invalid(Invalid))?;
    if !text.contains(KEY) {
        return Ok(bytes);
    }
    let mut output = Vec::new();
    let mut cursor = 0;
    visit(text, |raw| {
        if raw.len() > LIMIT {
            let start = score_bounds::offset(text, raw)?;
            output.extend_from_slice(bytes.get(cursor..start).ok_or(Invalid)?);
            let parsed: Value = serde_json::from_str(raw).map_err(|_| Invalid)?;
            let before = output.len();
            serde_json::to_writer(&mut output, &parsed).map_err(|_| Invalid)?;
            if output.len() - before > LIMIT {
                return Err(Invalid);
            }
            cursor = start + raw.len();
        }
        Ok(())
    })
    .map_err(invalid)?;
    if cursor == 0 {
        return Ok(bytes);
    }
    output.extend_from_slice(&bytes[cursor..]);
    Ok(output)
}
