# Production milestones · T-171–178

**Status: Proposed — needs integrator acceptance.**

## Reason

The production workflow changes follow the Windows 0.7.1 integration. The
milestones need matching workspace versions when cut for testing and release.

## Old behaviour

`61017ba` retains the 0.7.0 root files and proposes 0.7.1 in the T-170 patch.

## New behaviour

After incorporating T-170, set the workspace version and matching local
package entries in the lockfile to the chosen milestone: 0.7.2, 0.8.0,
0.8.1, 0.8.2 or 0.8.3. Regenerate only those entries. Check the complete
diff before accepting a version. No release tags are part of this draft.

## Affected crates and tasks

All workspace packages inherit the version. Do not bump independent fixtures,
external dependencies or vendored sources. Milestone scope is indexed in
`docs/production-series.md`.

## Compatibility impact

Keep the existing project schema and CR-002 passthrough. Added editing
metadata may be opaque to older versions. Keep a project copy and render
audio when exchanging projects with older builds. A version bump alone
does not establish compatibility or native acceptance.

## Checks to rerun

Run `scripts/check.ps1`, persistence fault injection, GUI journeys, native
CLAP and VST3 tests, factory validation, showcase renders and package smoke
checks. Verify About and CLI versions against the chosen milestone.
