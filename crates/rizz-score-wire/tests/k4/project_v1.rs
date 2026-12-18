//! Test-only projection for a standalone, unkeyed recipe. Never rewrite
//! sources in a keyed score: those need an atomic reprint or refusal.
use super::k4::{Status, Tone, outer};
use rizz_score_wire::{Invalid, field};

// Replace only the two version digits, including when keys use escapes.
// Normalizing a runtime Tone can lose a partial or explicitly empty patch.
pub fn unexpressed(
    input: &[u8],
    resolve: impl FnOnce(&str) -> Result<Tone, Invalid>,
) -> Result<Option<String>, Invalid> {
    let Status::Checked {
        token,
        midi,
        downgrade: true,
        ..
    } = outer(input, resolve)?
    else {
        return Ok(None);
    };
    let mut result = token.to_owned();
    for object in [token, midi] {
        let digit = field(object, "version")?.ok_or(Invalid)?;
        let offset = digit.as_ptr().addr() - token.as_ptr().addr();
        if digit != "2" || result.as_bytes().get(offset) != Some(&b'2') {
            return Err(Invalid);
        }
        result.replace_range(offset..offset + 1, "1");
    }
    Ok(Some(result))
}
