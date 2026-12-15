# Browser preview and retained listening review

- **f70f277** routes focused style Space through the existing latest-only
  decoder and the welcome renderer. Click/Enter sends NewSong. The renderer
  receives the cancellation flag. Silent auditions previously requeued on a
  second Space; the correction checks the active path before null-audio mode.
  Tests cover cancellation with a late successful result and capture clean
  Enter at the shell boundary before the creator runs.
- **9d52486** reserves a fresh absolute capture root with `create_dir` before
  writing projects. Reusing a directory fails, including one containing an
  existing C1 project. Retained projects use separate tempo folders; keep
  their media alongside them. The Windows worksheet restores the environment
  variable. Static review only; this batch does not run the release capture
  helper or a native listening session.

I did not access forbidden sources (§0.2).
