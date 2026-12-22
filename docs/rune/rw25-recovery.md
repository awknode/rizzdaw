# RW25 · Welcome and checkpoint regression investigation

**Check whether the project reached Recents before diagnosing the chooser.**
On both pins a checkout below the process temp directory reproduces missing
scan inputs. Separately, an invalid checkpoint fixture fails Open **before**
testing overwrite permission. Neither observation warrants relaxing the
history exclusion, checkpoint identity check or save guard. For the musician's
recovery and Save As steps see [Rune Studio checkpoints](recovery.md).

## What failed

Issue 9 receipts are external machine results, not runs of this document's probe.

| Pin (commit / tree) | Evidence |
| --- | --- |
| RW23 `44d70c0514092133c04913683cf70446d73d1bab` / `006ac021b60cb30afc0a967078e36435984f5db5` | 7956482274 + 7956482736: Studio `welcome` 16 passed / 15 failed; lib `::save` 12 / 1 and `recovery` 17 / 1, all exit 101. The two lib failures are the same test. The stale `a38d56ec` heading conflicts with the actual checkout guards; see 7957026428 and 7957039381. |
| RW23 retained executables | 7957042557: isolated repeats of the card, modal isolation, rapid-close and template cases each passed. The exact lib test still failed with `Checkpoint identity changed`. These reruns changed both isolation and filtering; they do not isolate a shared-state bug. |
| RW24 `9bb29827bb2b7a2d4c12ccca34335113688cd566` / `07fcb62414a73f256cf60f94f54f111e9b906faf` | 7957023009 and 7957066738: isolated Studio `welcome` 33 / 0, `recovery` 26 / 0, **`save` 32 / 1**. Lib `::save` 13 / 1, `recovery` 17 / 1 and exact identity case 0 / 1 per summary. Lib `welcome` has no matches. The raw Studio save panic below is different from the lib error, despite the summary. |

All 15 RW23 `welcome::tests::` failures in 7956482736, by first failing
`studio/welcome.rs` line. Thirteen require automatic offers. The two marked
**history** need no scan at all.

| Test | Line | First failed observation |
| --- | ---: | --- |
| `columns_never_move_for_recovery` | 2485 | No modal in the offer run |
| `pin_and_remove_update_recents` | 3045 | **history**: no `welcome-pin-0` |
| `recovered_session_saves_as_sibling_and_survives_rapid_close` | 2289 | No live `welcome-recover-open` to click; Save As not reached |
| `recovery_card_appears_for_crashed_recent_project` | 1871 | No recovery card |
| `recovery_chooser_rows_are_keyboard_reachable_in_scan_order` | 2120 | No chooser before Tab |
| `recovery_controls_activate_from_the_keyboard` | 2684 | Tab reached Find recovery, not Recover row 1 |
| `recovery_modal_isolates_input_and_preserves_checkpoints` | 2882 | No modal |
| `recovery_modal_long_project_title_never_crowds_the_dismiss` | 2801 | No title |
| `recovery_modal_operable_at_the_hardest_matrix_cell` | 2552 | No modal |
| `recovery_modal_scrolls_rows_into_reach_when_clamped` | 2838 | No modal |
| `recovery_modal_single_offer_never_needs_scrolling` | 2613 | No modal |
| `recovery_prefers_newest_generation_within_one_project` | 2014 | No chooser |
| `recovery_selects_newest_project_first_in_either_recent_order` | 1947 | No chooser in order check |
| `recovery_within_project_follows_generation_not_mtime` | 2194 | No chooser |
| `template_flow_creates_configured_project` | 3004 | **history**: template reopened correctly, missing from recents |

### Separating the causes

1. **Fixture location.** RW23 compiled under `/tmp` (7956482274).
   `iso_root` builds below `CARGO_MANIFEST_DIR/target`, irrespective of the
   build target override. On Unix the pin test's `C:\Songs\Test Song.rizz`
   is relative to the test cwd. `studio/recents.rs::record_open` makes paths
   absolute and `is_internal_path` rejects descendants of `env::temp_dir()`.
   With an empty profile and the checkout inside that tree, `welcome::poll`
   passes zero paths to `State::start_scan`; it marks started but spawns no
   worker. `recovery_rows` then has nothing to display. Waiting longer cannot
   repair this. The original process temp value and entries were not logged;
   this is a sufficient cause, not proof of the environment of every failure.
   The passing isolated tests use a sibling temp directory. A real temporary
   project is intentionally excluded; explicit Find recovery still works.
2. **Completion.** Six or eight synthetic frames do not synchronize with a
   worker. `collect_scan` requires `is_finished()`. The probe forces a legal
   delayed result; it does not measure the receipt's worker latency. Check
   recorded paths first, poll through `scan_started && idle()` with a wall
   deadline, check errors and exact offers, then assert the rendered controls.
   `genuine_checkpoint` also observes a filename before necessarily harvesting
   the writer. A visible name alone does not establish successful completion.
3. **Independent lib failure.** In `controller/save.rs:485–499`,
   `reopened_recovery_and_backup_inputs_are_never_save_targets` copies a new
   song into `song.rizz.rune_<unrelated UUID>_172800_<same unrelated UUID>.rizz`.
   `open_preserving` → `load` → `recovery/identity.rs::verify` compares the
   decoded project ID with the filename ID even for legacy v4 tokens. `?`
   returns the identity error at Open, before `SaveTarget::adopt` or the backup,
   stage and autosave cases. Explicit Open does not apply discovery's age
   filter. Use a matching document ID and independent v4 token or real writer
   output for the positive Open case; keep mismatch as a separate refusal.
4. **Separate Studio journey.** 7957023009 shows `journey.rs:429` in
   `new_import_save_and_reopen_through_rune_dialogs`: `FileDialogError("no file dialog is open")`.
   Linux `session::import_dialog` opens the in-app Browser. Only the System…
   (`import-native`) action requests a native picker there. Other platforms
   request it directly. This failure precedes Save As and needs its own rerun.

**RW24 comparison.** `recents.rs`, `controller/{save,recovery}.rs` and
`controller/recovery/identity.rs` are unchanged. The same old Welcome fixtures
and waits remain. Workspace Review now captures optional per-offer pins on
the scan worker, bounds preview reads, checks for changed or superseding
inputs and carries the reviewed generation through the dirty prompt into
Open/Relink. Direct Recover still uses the ordinary guarded Open. The batch
pass does not identify a production recovery fix.

**Negative controls can pass for the wrong reason.** In RW23
`recovery_ignores_invalid_stale_and_reverted_checkpoints` also uses `iso_root`
and six frames. After rewriting the source it reuses the old v8 token and
capture time plus 10–13 **nanoseconds**, following a 30 ms sleep. On a clock
where the rewrite advanced beyond those times, `captured_since_save` rejects
them before decoding. Changing time or bytes also invalidates the v8 checksum.
Test each exclusion with a known-good sibling and a completed scan. Prove a
valid reverted generation suppresses an older edit, rather than merely finding
no rows. The lib `recent_offer_is_the_newest_verified_edit_not_the_first_directory_entry`
contains a separate legacy-token control.

## Recovery acceptance matrix

These are checks to require on a candidate, not a claim of coverage or a new
pass. Use generated inputs in disposable profiles, compare actual paths,
decoded edits and retained bytes, and record worker errors and time to settle.

| Case | Setup and required outcome |
| --- | --- |
| First dirty edit / restart | Open a normal project through Studio; verify persisted recent. Commit with transport stopped, wait for publication, interrupt without shutdown, reopen cold. Offer the changed take with generated media. In-place Save before exit suppresses that same take; a delayed pre-save write cannot resurrect it. |
| Writer lifecycle | A clean session writes nothing; gestures and pending plug-in changes defer capture until commit. Check coalescing under continuing edits, visible write failure and retry, undo after save, new session at same path, and Save As while an earlier worker finishes. No worker marks a different session saved. |
| Empty, one and many | Assert admitted inputs before scanning. A clean source gives no offer; one edited project gives one. Two folders with identical names and copies sharing an ID stay separate. Reverse recents and directory order. Rank across projects by checkpoint mtime, generation then stable source path; within each family choose highest valid embedded generation even with inverted mtimes. Select the non-first edit by content. |
| Stale / invalid / reverted | Vary owner, ID, token, torn bytes, future capture, pre-save capture, older file mtime, symlink and directory individually. Skip invalid newest and retain earlier valid edit. A valid newest equal to disk suppresses older takes. Missing original is not an automatic offer. |
| History / Find | Template and pin/remove persist for eligible paths. Temp, checkpoint, backup and stage inputs stay out. Select only the requested temporary original by chooser and absolute path, including after Cancel; clean neighbor gives no result. Dismiss and explicitly re-find without populating history. |
| Modal / keyboard | At compact and large sizes check fixed columns, notice, long title, reachable dismiss, single and four offers, clamped scrolling, backdrop input isolation and focus trap. Check initial Recover, Tab row order, Enter/Space and Escape, focus restoration and session-only dismissal with unchanged checkpoint bytes. |
| Failure / dirty decision | Inject spawn failure and worker panic. Keep warning visible alongside existing notice; Welcome remains usable. Remove a selected file after scan; preserve live session and original. Discovery does not discard edits. Cancel keeps the dirty session, explicit confirmation opens only the selected valid take. |
| Review / relink | Check same-time replacement, newer generation during review, interruption, changed bytes across a dirty prompt, missing or changed audio and wrong replacement. Refuse stale reviewed input. Repair with verified media into a fresh copy; retain both inputs. Check media and edits after reopen. |
| Save protection / continuity | Reject wrong-ID Open; positively open genuine v8 and matching legacy v4 inputs, backups, stages and autosaves, then deny in-place adoption. Keep prior checkpoints through repeated recovery. Save As to a new sibling, immediately close, reload history and reopen the edited sibling. Collision, busy writer and cancelled save preserve dirty state and existing files. Verify ordinary guarded save and independent exact backup separately. |

## Independent probe (Linux, no Cargo)

From the repo root with both commits available, run the following block. It
reads pinned blobs, compiles in scratch and runs a synthetic checkout twice
per revision. Only the process temp boundary changes. `record_open`,
`is_internal_path`, `iso_root`, scan startup/collection, `checkpoint_parts`,
`captured_since_save` and `verify` are extracted verbatim. `reserved` below
wraps just the name guard from `adopt_snapshot`.

```bash
python3 - <<'PY'
import os, subprocess as sp, tempfile
from pathlib import Path

for rev in ('44d70c051', '9bb29827b'):
    def blob(name):
        return sp.check_output(['git', 'show', f'{rev}:experimental/rune/src/{name}.rs'], text=True)
    def span(s, start, end):
        a = s.index(start)
        return s[a:s.index(end, a)]
    w, r = blob('studio/welcome'), blob('studio/recents')
    c, i, s = blob('controller/recovery'), blob('controller/recovery/identity'), blob('controller/save')
    code = r'''
use std::{collections::{BTreeMap, VecDeque}, thread::JoinHandle, time::{SystemTime, UNIX_EPOCH}};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
type Peek = ();
type RecentOffer = PathBuf;
static RELEASE: AtomicBool = AtomicBool::new(false);
fn recent_offers(paths: &[PathBuf]) -> Vec<RecentOffer> {
    while !RELEASE.load(SeqCst) { std::thread::yield_now() }
    paths.to_vec()
}
fn now_stamp() -> String { String::new() }
struct RecentEntry { path: PathBuf, last_used_utc: String, pinned: bool }
#[derive(Default)] struct Recents { entries: Vec<RecentEntry> }
''' + span(r, 'use std::path', '#[derive') + span(r, 'pub fn is_internal_path', 'fn now_stamp')
    code += span(r, 'impl Recents', '    pub fn remove') + '}\n'
    code += span(w, 'struct Scan {' if 'struct Scan {' in w else 'type ScanWorker', 'impl State')
    code += 'impl State {\n' + span(w, '    pub fn idle', '    /// One decode')
    code += span(w, '    pub fn start_scan', '    pub(crate) fn can_find')
    code += span(w, '    pub fn collect_scan', '\n}\n') + '\n}\n'
    code += span(w, '    fn iso_root', '    fn assert_build_label')
    code += r'''
type Studio = ();
type Tx = bool;
mod browser { pub mod import {
    pub fn open(_: &mut (), native: &mut bool) { *native = false; }
    pub fn native(_: &mut (), native: &mut bool) { *native = true; }
} }
mod session {
use super::*;
''' + span(blob('studio/session'), 'pub fn import_dialog', '/// Where a file dialog') + '}\n'
    code += r'''
mod controller {
use super::*;
type Result<T> = std::result::Result<T, &'static str>;
macro_rules! ensure { ($ok:expr,$e:expr $(,)?) => { if !$ok { return Err($e) } } }
#[derive(PartialEq)] struct ProjectId(u128);
impl std::str::FromStr for ProjectId {
    type Err = std::num::ParseIntError;
    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        u128::from_str_radix(&s.replace("-", ""), 16).map(Self)
    }
}
impl ProjectId {
    fn as_uuid(&self) -> &Self { self }
    fn get_version_num(&self) -> u128 { (self.0 >> 76) & 15 }
}
fn tag(_: &Path, _: u128, _: &str) -> ProjectId { unreachable!() }
''' + span(c, 'fn checkpoint_parts', 'fn generation(') + span(c, 'fn captured_since_save', 'fn tagged_path')
    code += span(i, 'pub(in crate::controller) fn verify', 'pub(super) fn publish')
    code += 'fn reserved(path: &Path) -> Result<()> { let name = path.file_name().unwrap().to_str().unwrap(); let STALE = "reserved";\n'
    code += span(s, 'let name = name.to_ascii_lowercase();', '            ensure!(\n                path.extension()')
    code += r'''Ok(()) }
pub fn check() {
    let a = "00000000-0000-4000-8000-000000000001";
    let b = "00000000-0000-4000-8000-000000000002";
    let cp = PathBuf::from(format!("song.rizz.rune_{b}_172800_{b}.rizz"));
    assert!(verify(&cp, a.parse().unwrap(), None).unwrap_err().starts_with("Checkpoint identity changed"));
    assert!(verify(&cp, b.parse().unwrap(), None).is_ok());
    assert!(reserved(&cp).is_err());
    assert!(reserved(Path::new("Song.rizz")).is_ok());
    let save = UNIX_EPOCH + std::time::Duration::from_nanos(1_000_000);
    assert!(!captured_since_save(100 + 13, save) && captured_since_save(1_000_000, save));
}}
fn main() {
    controller::check();
    let mut native = true;
    session::import_dialog(&mut (), &mut native);
    assert!(!native);
    let mut r = Recents::default();
    for p in [iso_root("recovery").join("Song.rizz"), iso_root("template").join("My Tune.rizz"),
              PathBuf::from(r"C:\Songs\Test Song.rizz"), std::env::temp_dir().join("Temp.rizz")] {
        r.record(&p);
    }
    let paths: Vec<_> = r.entries.into_iter().map(|e| e.path).collect();
    let n = std::env::args().nth(1).unwrap().parse::<usize>().unwrap();
    assert_eq!(paths.len(), n);
    let mut w = State::default();
    w.start_scan(&paths);
    assert!(w.scan_started && w.scan.is_some() == (n > 0));
    for _ in 0..8 { assert!(!w.collect_scan()); }
    assert!(w.offers().is_empty() && w.idle() == (n == 0));
    RELEASE.store(true, SeqCst);
    while !w.idle() { w.collect_scan(); std::thread::yield_now(); }
    assert_eq!(w.offers(), paths);
    println!("recents={n} after8=0 settled={} identity+name+time=ok", w.offers().len());
}
'''
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp).resolve()
        cwd, alt, exe = base/'checkout'/'experimental'/'rune', base/'tmp', base/'probe'
        cwd.mkdir(parents=True)
        alt.mkdir()
        print(rev, flush=True)
        sp.run(['rustc', '--edition=2024', '-Awarnings', '-', '-o', exe], input=code,
               text=True, check=True, env=dict(os.environ, CARGO_MANIFEST_DIR=str(cwd)))
        for temp, expected in [(base, '0'), (alt, '3')]:
            sp.run([exe, expected], cwd=cwd, env=dict(os.environ, TMPDIR=str(temp)),
                   check=True, timeout=10)
PY
```

**Observed on Linux with rustc 1.100.1**, for each pin:

```text
recents=0 after8=0 settled=0 identity+name+time=ok
recents=3 after8=0 settled=3 identity+name+time=ok
```

The worker echoes admitted paths after a barrier; these counts measure
inputs and collection, **not** real offers. The explicit temp path stays
excluded. The probe substitutes a clock stamp for Recents, parses only the
two well-formed v4 examples, uses synthetic capture/save times and checks
Linux `import_dialog` dispatch with stub destinations. No v8 computation,
container decoding, save transaction, actual picker, audio, workspace pins or
mounted frame is exercised.

## Candidate suite rerun (separate build lane)

Run in a clean full checkout with the pinned toolchain, dependencies and
examples available. From the repository root, use Bash on Linux. Set `PIN`
to the intended full SHA before running. Use a separate target per pin.
These are rerun instructions; the investigation above ran only the probe.

```bash
set -euo pipefail
cd experimental/rune
guard() {
  git rev-parse HEAD 'HEAD^{tree}'
  test "$(git rev-parse HEAD)" = "${PIN:?set PIN to the intended commit}"
  test -z "$(git status --porcelain)"
}
guard
scratch=$(mktemp -d)
export CARGO_TARGET_DIR="$scratch/target"
cargo test --locked --features workspace-experimental,manifold-experimental \
  --lib --bin studio --no-run --message-format=json > "$scratch/build.json"
python3 - "$scratch/build.json" <<'PY'
import json, os, subprocess as sp, sys, tempfile
from pathlib import Path
bins = {}
for line in open(sys.argv[1]):
    event = json.loads(line)
    if event.get('executable') and event['profile']['test']:
        bins[event['target']['name']] = event['executable']
lib, studio = bins['rizzdaw_rune'], bins['studio']
failed = False
for exe, filters in [(lib, ['::save', 'save', 'recovery', 'welcome', 'checkpoint',
                             '--exact controller::save::tests::reopened_recovery_and_backup_inputs_are_never_save_targets']),
                     (studio, ['welcome', 'save', 'recovery', 'checkpoint', 'recents', 'relink',
                               '--exact journey::new_import_save_and_reopen_through_rune_dialogs'])]:
    for query in filters:
        with tempfile.TemporaryDirectory() as sandbox:
            root = Path(sandbox).resolve()
            tmp = root/'tmp'
            tmp.mkdir()
            env = os.environ.copy()
            for key in 'HOME USERPROFILE LOCALAPPDATA APPDATA XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME'.split():
                env[key] = str(root)
            for key in ['TMPDIR', 'TMP', 'TEMP']:
                env[key] = str(tmp)
            cmd = [exe, *query.split()]
            print(Path(exe).name, query, flush=True)
            listing = sp.check_output([*cmd, '--list'], env=env, text=True)
            print(listing, flush=True)
            if ': test' not in listing:
                print('NO MATCH — no pass claimed', flush=True)
                failed |= not (exe == lib and query == 'welcome')
                continue
            status = sp.run([*cmd, '--test-threads=1', '--nocapture'], env=env).returncode
            print('exit', status, flush=True)
            failed |= status != 0
sys.exit(int(failed))
PY
guard
```

Keep the raw output, target hashes, pin/tree and exit codes together. Check
the guard again on failure. Compare full filters with `--exact` repeats in
fresh roots. For a temp-boundary control, use a disposable checkout beneath a
dedicated scratch parent and point the child temp variables at that parent
instead. Preserve profile isolation and all selectors. Compare recorded input
counts before comparing UI results. Overlapping selectors are not independent
passes. Remove the disposable target after preserving the evidence.
