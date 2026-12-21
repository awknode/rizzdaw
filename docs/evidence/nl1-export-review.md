# Trusted export and local motion — independent static review

Reviewed `d9bc148`, `647f40c` and `7ae832a` against `660ad92`. No blocking
finding for the trusted local scope. Execution belongs to lead.

- Only the exact inherited `RIZZ_FORGE_EXPORT=1` selects ProjectForge for
  both loading and compilation in the isolated worker. The default codec
  keeps the print. A recipe cannot opt in. This is process-wide trust, not
  a sandbox: verified media resolution permits absolute paths. Launchers
  handling untrusted projects should clear the variable.
- Verification checks owner, single print, media bounds, binding and file
  identity. Rejected lifts stay opaque; the stale-tempo fixture compares
  fallback PCM against legacy export. Do not treat that as coverage of
  every future opaque slot version or missing backing media.
- Every restart pass receives the same processor factory and banks. Patch
  lookup verifies again; changes on disk can still fail verification. The
  export fixture compares against a different block partition without media;
  it does not force a plugin restart with Forge active.
- Local modulation enters through the bound source. The motion fixture
  compares a decoded legacy print to live at 64/71/480/4096 samples, checks
  stale depth and pattern edits fail without overwriting, and rejects rack
  targets and followers. The save closure correction does not broaden the
  accepted graph. These checks cover local motion, not arbitrary routing.

No contract change requested. I did not access forbidden sources (§0.2).
