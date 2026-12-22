"""Recompute the WSP2 published-head ledger from a complete clone (Python 3.9+).

Run from the repository: python3 wsp2-remote-repro.py > snapshot.tsv
Add --snapshot snapshot.tsv for offline replay using recorded refs, not origin.
Git history only; no checkout or fetch. Human dispositions are scoped to the
recorded tips. No code below infers functional equivalence from patch IDs.

base = first best merge base; alt_bases holds any others as SHA:files.
behind/ahead include merges. files = git diff
--name-only -z -M base tip; paths are the complete --no-renames variant for
per-path comparisons. Each entry is status:match:path (repo-relative); = is
the same postimage (mode and object, including absence) at freeze, h the same
at that path only in freeze history, ? neither. For deletion h requires an
actual deletion in freeze history. Counts are net, not path touches in commits.
cherry compares nonmerges on the two sides; stable compares ahead nonmerges
against ALL nonmerges reachable from freeze (git patch-id --stable). No-ID
commits count as unmatched. The last two commit lists partition ahead by
stable match, with a single witness per match, and merges separate. Abbreviated
commit IDs are unique over all reachable objects of type commit in this scan.
tree_in_freeze_history is a witness for tip tree equality, not patch equality.
Branches overlap. Do not add per-head counts to estimate unique work.
Codes per docs/rune/wsp2-deliveries.md at f9ca439d7. The code covers the
review unit named in disposition (usually the remaining branch delta); mixed
branches retain the finer-grained decisions in the delivery ledgers. 2 means
source/history inclusion only; 7 is an explicit deferral in this audit; 8
marks unresolved work and identifies the blocker. No runtime verification.
Historical context: docs/next-level/ledger.md (NL2), docs/rune/integration-status.md
(T-164/202-204), docs/evidence/T-213-linux.md. All paths are Git-relative.
"""

import argparse
from collections import defaultdict
import csv
import functools
import os
import re
import subprocess
import sys

FREEZE = 'f2c6dad6647fdaced47970be45059e020ad37bc6'
GIT = ['git', '--no-replace-objects', '-c', 'diff.algorithm=myers', '-c', 'diff.context=3']
os.environ.update(GIT_NO_LAZY_FETCH='1', GIT_OPTIONAL_LOCKS='0')


def git(*args):
    return subprocess.check_output([*GIT, *args]).decode('utf-8')


def stable_ids(revs):
    args = ['log', '--no-merges', '--no-renames', '--no-color', '--no-ext-diff',
            '--no-textconv', '--pretty=format:commit %H', '--full-index', '-p']
    with subprocess.Popen([*GIT, *args, *revs, '--'], stdout=subprocess.PIPE) as log:
        result = subprocess.check_output([*GIT, 'patch-id', '--stable'], stdin=log.stdout)
        if log.wait():
            raise RuntimeError('git log failed')
    return {h: patch for patch, h in map(str.split, result.decode().splitlines())}


def raw(text):
    fields = iter(text.split('\0')[:-1])
    for header in fields:
        if header.strip():
            _, mode, _, oid, status = header.split()
            yield next(fields), status, (mode, oid) if mode != '000000' else None


def audit(heads):
    if git('rev-parse', '--is-shallow-repository').strip() != 'false':
        raise RuntimeError('complete history required')
    revs = sorted(set(heads.values()) | {FREEZE})
    trees = {}
    parents = {}
    for line in git('log', '--format=%H %T %P', *revs, '--').splitlines():
        h, trees_h, *ps = line.split()
        trees[h], parents[h] = trees_h, ps
    if len(set(h[:10] for h in trees)) != len(trees):
        raise RuntimeError('ambiguous prefix')
    frozen = set(git('rev-list', FREEZE).splitlines())
    witnesses = {trees[h]: h for h in sorted(frozen)}
    patches = stable_ids(revs)
    if patches.keys() - trees.keys():
        raise RuntimeError('unexpected patch IDs')
    by_patch = {patches[h]: h for h in sorted(frozen) if h in patches}
    current = {}
    for entry in git('ls-tree', '-rz', FREEZE).split('\0')[:-1]:
        meta, path = entry.split('\t', 1)
        mode, _, oid = meta.split()
        current[path] = mode, oid
    history = defaultdict(set)
    for path, _, post in raw(git('log', '--root', '-m', '--format=', '--no-abbrev',
                                 '--raw', '-z', '--no-renames', FREEZE, '--')):
        history[path].add(post)

    @functools.lru_cache(None)
    def scan(tip):
        behind, ahead = map(int, git('rev-list', '--left-right', '--count',
                                     FREEZE + '...' + tip).split())
        base, *rest = git('merge-base', '--all', FREEZE, tip).splitlines()
        alternatives = [b + ':' + str(git('diff', '-M', '--name-only', '-z', b, tip, '--').count('\0'))
                        for b in rest]
        plus, minus = [], []
        net = {'=': [], 'h': [], '?': []}
        files = 0
        unique = set()
        if ahead:
            unique = set(git('rev-list', FREEZE + '..' + tip).splitlines())
            for line in git('cherry', FREEZE, tip).splitlines():
                sign, commit = line.split()
                (plus if sign == '+' else minus).append(commit)
            files = git('diff', '-M', '--name-only', '-z', base, tip, '--').count('\0')
            for path, status, post in raw(git('diff', '--no-renames', '--raw', '-z',
                                              '--no-abbrev', base, tip, '--')):
                if any(c in path for c in ';\r\n\t'):
                    raise RuntimeError('path requires escaping')
                match = '=' if current.get(path) == post else 'h' if post in history[path] else '?'
                net[match].append(f'{status}:{match}:{path}')
        merges = sorted(h for h in unique if len(parents[h]) > 1)
        if len(unique) != ahead or set(plus + minus) != unique - set(merges):
            raise RuntimeError('cherry accounting failed')
        pairs, unmatched = [], []
        for h in sorted(plus + minus):
            witness = by_patch.get(patches.get(h))
            if witness:
                pairs.append(h[:10] + ':' + witness[:10])
            else:
                unmatched.append(h[:10])
        paths = [entry for group in net.values() for entry in group]
        return [tip, trees[tip], witnesses.get(trees[tip], '-')[:10], base, behind, ahead,
                files, len(paths), *map(len, net.values()), len(minus), len(plus), len(pairs),
                len(unmatched), len(merges), ','.join(pairs) or '-', ','.join(unmatched) or '-',
                ','.join(h[:10] for h in merges) or '-', ','.join(alternatives) or '-', ';'.join(paths) or '-']

    for name, tip in sorted(heads.items()):
        fields = scan(tip)
        code, note = disposition(name, fields)
        behind, ahead = fields[4:6]
        relation = ('diverged' if behind else 'descendant') if ahead else ('ancestor' if behind else 'same')
        yield [code, name, note, *fields, relation, FREEZE]


REVIEWS = {}


def review(code, tips, reason):
    for tip in tips.split():
        if tip in REVIEWS:
            raise ValueError(tip)
        REVIEWS[tip] = code, reason


review(5, 'f7cb5bae9', 'Release engineering: 121 Python paths absent at freeze, including receiver_verify_092, archive checks, transfer and PCM oracles. Keep for requalification; notice helpers partly shared. No artifact acceptance.')
review(5, '23ace27e9', 'Windows verification instructions in docs/handoff only; no run receipt implied.')
review(5, '0d47be0f2', 'Agent evaluation report, archive and successful project/audio examples only.')
review(5, 'a370f8826', 'Isolated manifold-spike compiler, driver, CPU and scheduling probes; not the shipping renderer.')
review(2, 'e43c03693', 'Only HANDOFF and STATUS lack exact historical matches. Flow code postimages accounted for; historical write-up differs.')
review(2, '64bea7c6b', 'All primary-base code postimages accounted for. Only four T-series Linux reports and two Foundation handoffs differ; keep as evidence (5).')
review(5, 'd6e4e12cb 0c6c7079d', 'Website preview-092 pages and release audit, separate from product packaging. No publication credit.')
review(5, 'b6b49a706', 'Only windows-campaign.md lacks a historical match. NL1 campaign evidence, not fresh native checks.')
review(5, '3056b1c0a', 'Segmented LFO clock, rate-pattern and gate/sine oracles with standalone VST3 integration. Keep as comparison; embedded timing parity unresolved.')
review(8, '6e8d00cb9', 'Unresolved paged retry: audio.rs page_failure clears pending_transport; branch SeekIntent retains explicit seeks separately from device seeks. Replay Stop/scrub/re-prime cases before porting.')
review(6, 'bd8689972', 'RC4 composition probe superseded by later Studio and packaging. Save As recents and zoom_set survive; seven merges, five best bases. Stable witness is itself a common base.')
review(5, 'fb9ae4d6b', 'Historical handoff includes overlay checks, V13 audit, receipt tests, K5 delay and key-rebind probes. Keep as references; no replacement of SPEC or current gates.')
review(3, 'dfa23a755 3c8e51e46', 'Delayed automation uses PositionHistory, render.rs history.clocked for both paths and automation.rs tick anchors. Distinct pdc_tempo regressions and budget checks not credited.')
review(5, '61b9dcbd7', 'Tests only: musical_session chase/loop/seek, save/reopen and recipe_catalog name checks absent by path. Candidate regression corpus.')
review(5, '00962daea 8d1489952 c158d2ab2', 'Carrier reuse, oscillator and control_probe comparisons in the 0.9.2 line. No performance or PCM substitution without paired replay.')
review(8, 'a037661ad', 'Unresolved notice gate: check_rune_notices.py also requires four classic dependency rows and restricts Rune checks to the Rune file. Freeze lacks those checks. Release notes separate.')
review(2, '962b810c1 e8d919d29 7793f18df ad39dd1b7', 'Primary-base code postimages in history. Only the named T-series Linux evidence file differs (5); multiple best bases.')
review(8, '5cc775c76', 'Typed project writer, DTO, schema and migration experiment excluded pending CR approval; see docs/handoff/foundation-windows.md.')
review(5, '1e5d447b4', 'Proof-only test_link_recovery.py: lost proposal/receipt, retry and revocation cases. Existing test_link_proposals is not path parity.')
review(5, '5f2159f54', 'Separate proof suite: Python/Rust Link vectors, recovery, report budget, snapshot and timeout tests. See Rune initial intake. No v2 activation credit.')
review(5, '1c3d3800a', 'Core upgrade ledger and Linux evidence referenced in Rune initial intake; valid only for the historical base.')
review(5, '651acc85c', 'Workshop test_report_budget.py: line/cache limits and oversized replies. Separate from test_workshop_review.')
review(5, '9093b4faa', 'Workshop test_review_snapshot.py: private snapshot and unchanged source fixtures. Separate from test_workshop_review.')
review(5, '68e2fa92d', 'Workshop test_review_timeout.py: cancellation, shared budget and overflow fixtures. Separate from test_workshop_review.')
review(7, 'e639d1ba8 a14432081', 'Defer website build.py release_section, content and associated guide work to site owner. See Rune initial intake; not Studio delivery.')
review(5, 'bb4a8f88d', 'Q4 portable DSP math and q4_probe suite isolated; T-213 Linux report records missed cost targets. Keep reference renderer.')
review(7, '5a7d55678', 'Defer NL2 arrangement TimeOp, track edits and partner checks pending timeline review. See next-level ledger T5.')
review(8, '6f311647e', 'NL2 B4 auxiliary buses and plugin key transitions blocked on host verification. Later DeviceKey work does not prove CLAP/VST3 restart parity.')
review(7, '5021ff4ef', 'Defer NL2 BandMeters and wet/mixed dynamics readings pending live host review; see X10 in next-level ledger.')
review(5, '3f1eaaee7', 'V13 Forge oscillator, envelope, voice, shaper and scalar oracle comparisons. Pressure results are revision-specific; retain as comparison.')
review(7, '8021bdcd9', 'Defer NL2 K2 Classic roll scale lock, raw releases, fold and degree movement; Studio highlights alone are insufficient.')
review(7, '90bfdf7e7', 'Defer NL2 K3 chord stamps, progressions and strum. CLI harmony alone does not provide the Classic chord menu.')
review(7, '167700df4', 'Defer NL2 K6 project-bound step drafts, grid and round trip; see next-level ledger for K4 slide dependency.')
review(7, '9af59bff6', 'Defer NL2 K9 Classic variation comparison, alternate audition and atomic apply. No Compare panel parity claimed.')
review(7, '95f6477af', 'Defer NL2 A8 CLI intent catalog and eight dry-run recipes; require review against current revision and publication rules.')
review(7, '54944bd52', 'Defer NL2 G2 drum-and-bass registration, Roller insertion and starter tests. Freeze style JSON set is dubstep/minimal.')
review(7, '3cfc64a93', 'Defer NL2 G3 house, techno and UK garage generators, hook schema and arrangement planning pending content review.')
review(7, 'a65a2d7ce', 'Defer NL2 G4 trap and future bass starters and pitch-step tests pending content review.')
review(7, '69afcba9f', 'Defer NL2 G5 ambient, lofi and synthwave generators, check_g5 and group processing pending content and listening review.')
review(7, 'e41d94d6a 314efdd53', 'Defer K5 linked Forge reprint/freeze, arpeggiation and score checks. NL2 worker tests do not qualify current print paths.')
review(7, 'd768b792e 10b4ccf07', 'Defer K4 legato, slide projection, ownership and legacy writer work. See next-level ledger: production admission and editing need review.')
review(7, '857ad4845 2ceb174cb', 'Defer combined NL2 Classic keyboard, scale, chord and roll work; see K2/K3 and additional K6 step changes where present.')
review(7, 'c25af0a07 d8b9bcc2d', 'Defer combined NL2 MIDI roll, steps, chord and variation preview. Requires project-bound audition and undo review.')
review(7, '24733a96c', 'Defer combined NL2 sequencer, steps, reprint and Classic freeze work; overlaps K-series review units.')
review(7, '76ab60d00', 'Defer NL2 combination of CLI intent catalog, motion, sequencing and Forge reprint; overlaps A8 and K-series.')
review(7, 'e0045cf36', 'Defer NL2 combined intent and sequencer branch with BandMeters. Review wet/mixed readings separately from X10 proof.')
review(7, '0e64de3eb', 'Defer NL2 rack/print guard and inherited Classic sequencer, intent and meter changes pending current print-identity review.')
review(3, 'e748a3e6d 62acff62f 4d5efffb9 e2fd48281 9b73ad78b 2d9c31f46', 'Only transport.rs lacks historical parity. ExportWav menu entry and AppMenu::ExportWav to open_wav_export survive in Classic; other postimages accounted for.')
review(3, 'a61a050ce', 'Engine plan.rs retains departure and PositionHistory storage accounting; render.rs uses delayed positions. No claim on historical fade samples.')
review(4, 'f9ca439d7 814678263', 'Absent at freeze, delivered in this named successor: export stage pinning, grain handoff, plugin key and Notes regressions plus corrective ledger. Verification pending there (2).')
review(2, '378a9897a', 'Notices patch 378a9897a maps to d6f3d442c. about.toml, notices.hbs and package.ps1 remain; inherited postimages all accounted for. Separate Rune gate gap at a037661ad.')
review(5, 'd8bafeb94', 'Standalone Forge alpha source and architecture PCM handoff. Keep as reference alongside embedded Forge; shipping parity unresolved.')
review(5, '528965c67', 'check_forge_consumers.py and historical ownership/verification policy. Review against current consumers before reuse; do not replace current AGENTS.')
review(5, '9fd13ef7a', 'LFO clock, gate oracle and rate-pattern experiments over the DSP lab. Keep comparison fixtures; no embedded clock substitution.')
review(5, 'f4e6da93a', 'Forge color example and bank over lab oscillator/voice work; compare sound before promoting any bank.')
review(5, '51573d658', 'Forge warp, levels, listening, tail and tempo experiments. Lab tooling remains separate from production DSP.')
review(5, '50250b8ee', 'DSP lab pulse, floor and warp examples, measurement scripts and voicings. No inferred production DSP or catalog change.')
review(5, '093cefab0', 'Live runtime plus headless VM control, scalar and audition examples. Compare with embedded editor; no wholesale source parity.')
review(5, '7bd8d9566', 'forge_live and forge_lifetime tests on the alternate runtime. Retain for lifecycle comparison.')
review(5, 'fff58f371 9d08adbae e2ce5f7df', 'Standalone AppKit editor and VST3 host/package line. Keep isolated; attach, resize and PCM gates require native qualification.')
review(5, '583611e56', 'Standalone forge-vst3 tests and runtime. No native MSVC execution credit for Studio.')
review(5, 'ad69f9bad', 'Local cutoff control_probe and cutoff_report experiment; no production DSP switch.')
review(5, '58928671b', 'Standalone Forge VST3 adapter and parameter identities. Installed-plugin qualification outstanding; embedded slot remains separate.')
review(3, 'bbb079b3c', 'Existing PresetBrowser, Draft, focus and Matrix paths cover core actions. Full bank codec isolated, grouped inspection deferred; see Forge ledger.')
review(7, '7c09d69e4', 'Playable editor and journey overlap native Forge. Defer remaining patch/score assets and editor deltas pending provenance and audition review.')
review(8, 'db39b66d5 ff0e4bff0 6bd3fbb11', 'Mac Studio line: hints and demo copy adapted at 1c847cd85. Darwin bundle discovery, VST3 lifecycle and native verification unresolved.')
review(2, 'b5ad40363', 'Bow parity and Grains memory/lifecycle cases adapted at 7155304a and bf4cea32. Alternate granular implementation and probes isolated (5).')
review(2, '12a74571a', 'Manifold panel/state and mounted tests adapted through 543a9ca07; addflow, descriptor, grid and replace exact. Harness execution pending.')
review(6, 'd534af93a', 'Reachable Studio integration predecessor superseded by workspace integration. See WSP2 platform ledger.')
review(5, '89ca6019f', 'Separate man-windows harness and receipts. Historical Windows journeys do not verify this freeze.')
review(5, '04388b101', 'Renderer references, device authoring/layout and differential harnesses. No production scheduler substitution.')
review(2, 'a31698697', 'Grouped Notes and editor workflow adapted at c493fe219 and later. All 56 added declaration names found at freeze; nine differing paths still need behavioral verification.')
review(2, 'abddc07b7 09a3bdf58', 'R7 Notes/navigation and editor postimages accounted for in freeze history. Later changes require fresh journeys.')
review(8, '620765c04', 'Unresolved Beatcut crop/budget/mailbox, selection export player/queue, scheduler and DSP deltas. No full path or patch match; isolate for subsystem review.')
review(5, 'c8a7d8682', 'Linux download, preview inspection, packaging and build-receipt tooling isolated; no distribution qualification.')
review(5, '86c15384d', 'Windows cloud validation report and GUI smoke image only; no current native receipt.')
review(2, 'dc5a5ddd3', '42 exact paths. Shared modules consumed selectively; remaining view/host differences and example WAVs not credited. See WSP2 UI ledger.')
review(5, 'dec530578', 'Visual probes and musical examples kept as references. Selective Ensemble, Low Lantern and Northbound adaptations recorded separately in WSP2 Forge/music ledgers.')
review(2, '7c71e54b3', 'All 47 model paths exact. Model coverage excludes unrestricted native placement and display verification.')


def disposition(name, fields):
    tip, _, witness, _, _, ahead, _, paths, exact, historical, other, _, _, stable, unmatched, merges = fields[:16]
    if tip[:9] in REVIEWS:
        return REVIEWS[tip[:9]]
    if not ahead:
        return 2, 'Reachable in freeze history; later edits and runtime unverified.'
    if witness != '-':
        return 2, 'Whole tip tree in freeze history; current parity limited to = paths.'
    if paths == exact:
        return 2, 'All net path postimages present at freeze.'
    if not unmatched and not merges:
        return 2, 'All ahead patches in freeze history; see h/? for drift.'
    if not other:
        return 2, 'Each net postimage in freeze history; not necessarily together.'
    return 8, 'Review required.'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--snapshot', type=argparse.FileType('r', encoding='utf-8'))
    args = parser.parse_args()
    if args.snapshot:
        csv.field_size_limit(2**24)
        heads = {r['branch']: r['tip'] for r in csv.DictReader(args.snapshot, delimiter='\t')}
    else:
        heads = {ref.removeprefix('refs/heads/'): h for h, ref in
                 map(str.split, git('ls-remote', '--heads', 'origin').splitlines())}
    if not heads or any(not re.fullmatch('[0-9a-f]{40}', oid) for oid in heads.values()):
        raise ValueError('expected complete commit IDs')
    out = csv.writer(sys.stdout, delimiter='\t', lineterminator='\n')
    out.writerow(('code branch disposition tip tree tree_in_freeze_history base behind ahead files '
                  'paths at_freeze history_only other cherry_minus cherry_plus stable_matches '
                  'stable_unmatched merges stable_pairs unmatched_commits merge_commits alt_bases net_paths relation freeze').split())
    out.writerows(audit(heads))


if __name__ == '__main__':
    main()
