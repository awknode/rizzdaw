"""Private offline Forge Lab. Run from repository root; see --help."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import platform
import subprocess as sp
import sys
import tempfile
import time

from forge_lab_build import BASE, HERE, build, digest, worker

FIXTURES = 'survey hold arp legato pedal bend automation sync arrangement dense silence'.split()


def encode(value):
    return json.dumps(value, allow_nan=False, sort_keys=True, separators=(',', ':')).encode()


def stamp(value):
    return sha256(encode(value)).hexdigest()


def cpu():
    if os.name != 'posix':
        return None
    import resource
    r = resource.getrusage(resource.RUSAGE_CHILDREN)
    return r.ru_utime + r.ru_stime


def analyze_one(exe, request, out, keep):
    from forge_lab_metrics import analyze
    i, fixture, hz, block, loudness = request
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        wav = Path(tmp) / 'render.wav'
        before = cpu()
        row = json.loads(sp.check_output([exe, str(i), fixture, str(hz), str(block), wav]))
        if before is not None:
            row['timing']['process_cpu_s'] = cpu() - before
        score = row['schedule']
        release = max([n['off'] for n in score['notes']] + [t for t, down in score['sustain']
                                                             if not down], default=None)
        metrics = analyze(wav, release, loudness=loudness and fixture != 'silence')
        if [row['program'], score['fixture'], metrics['hz'], row['block']] != list(request[:4]) \
                or score['frames'] != metrics['frames'] or score['hz'] != hz:
            raise ValueError('Mismatched worker response')
        if fixture == 'silence' and metrics['peak']:
            raise ValueError('Cold instrument produced output with no events')
        if keep:
            wav.rename(out / f'{i:03}-{fixture}.wav')
        return dict(row, **metrics)


def selection(text):
    if text == 'all':
        return list(range(128))
    indexes = list(dict.fromkeys(int(x) for x in text.split(',')))
    if not indexes or not all(0 <= i < 128 for i in indexes):
        raise ValueError('Expected zero-based program numbers 0..127')
    return indexes


def render(args):
    start = time.monotonic()
    os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
    import numpy
    import scipy
    exe, trace = worker(args.worker)
    programs = selection(args.programs)
    requests = [[i, f, args.hz, args.block, not args.fast] for f in dict.fromkeys(args.fixture)
                for i in programs]
    if args.keep and len(requests) > 12:
        raise ValueError('Select at most 12 examples to keep audio')
    identity = dict(build={k: v for k, v in trace.items() if k != 'build_seconds'},
                    tools={f: digest(HERE / f) for f in ['forge_lab.py', 'forge_lab_metrics.py',
                                                         'forge_clock_match.py']},
                    python=sys.version, platform=platform.platform(), numpy=numpy.__version__,
                    scipy=scipy.__version__, meter=None if args.fast else
                    sha256(sp.check_output(['ffmpeg', '-version'])).hexdigest())
    out = args.out
    out.mkdir(mode=0o700)
    cache = args.cache
    if cache:
        cache.mkdir(mode=0o700, exist_ok=True)
    rows, scores, reused = [], {}, 0
    for req in requests:
        key = stamp([identity, req])
        entry = cache / (key + '.json') if cache else None
        if entry and entry.exists() and not (args.fresh or args.keep):
            record = json.loads(entry.read_bytes())
            row = record['row']
            if stamp([key, row]) != record['digest']:
                raise ValueError(f'Corrupt cache entry: {entry}')
            reused += 1
            cached = True
        else:
            row = analyze_one(exe, req, out, args.keep)
            cached = False
            if entry:
                data = encode(dict(row=row, digest=stamp([key, row])))
                with tempfile.NamedTemporaryFile(dir=cache, delete=False) as tmp:
                    tmp.write(data)
                os.replace(tmp.name, entry)
        score = row.pop('schedule')
        if scores.setdefault(req[1], score) != score:
            raise ValueError('Schedule differs across factory programs')
        rows.append(dict(row, fixture=req[1], schedule_id=stamp(score), reused=cached))
    summary = dict(count=len(rows), reused=reused, wall_seconds=time.monotonic()-start,
                   above_fs=sum(bool(r['above_fs']) for r in rows),
                   pending=sum(r['pending_tail'] for r in rows),
                   peak=max(r['peak'] for r in rows),
                   pcm_set=stamp([(r['fixture'], r['program'], r['pcm_sha256']) for r in rows]))
    (out / 'report.json').write_bytes(encode(dict(identity=identity, summary=summary,
                                                  schedules=scores, rows=rows)))
    lines = ['Forge Lab • ' + trace['source'], json.dumps(summary),
             'Callback wall times are diagnostic; reused observations retain original timings.',
             'Peak   RMS   centroid  tail?  program / fixture (loudest first)']
    for r in sorted(rows, key=lambda r: -r['peak']):
        lines.append(f"{r['peak']:.3f}  {r['rms']:.3f}  {r['centroid_hz']:6.0f} Hz  "
                     f"{str(r['pending_tail']):5}  {r['program']:03} {r['name']} / {r['fixture']}")
    (out / 'summary.txt').write_text('\n'.join(lines)+'\n', encoding='utf-8')
    print('\n'.join(lines[:9]))


def compare(left, right):
    def load(directory):
        report = json.loads((directory / 'report.json').read_bytes())
        rows = report['rows']
        by_key = {(r['fixture'], r['program']): r for r in rows}
        if not rows or len(rows) != len(by_key) or report['summary']['count'] != len(rows):
            raise ValueError('Missing or duplicate report entries')
        return by_key
    a, b = load(left), load(right)
    if a.keys() != b.keys():
        raise ValueError(f'Unpaired cases: {a.keys() ^ b.keys()}')
    failed = 0
    for k, r in a.items():
        s = b[k]
        cause = next((field for field in ['name', 'recipe_blake3', 'hz', 'frames', 'schedule_id',
                                          'pcm_sha256', 'pending_tail'] if r[field] != s[field]), None)
        if cause:
            if cause == 'pcm_sha256':
                block = next(i for i, pair in enumerate(zip(r['blocks'], s['blocks']))
                             if pair[0] != pair[1])
                cause = f"PCM at frames {1024*block}..{min(1024*(block+1),r['frames'])-1}"
            print(k, r['name'], cause)
            failed += 1
    print(f'{len(a)-failed}/{len(a)} matched')
    return int(bool(failed))


def main():
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='cmd', required=True)
    b = sub.add_parser('build', help='Build in a private CARGO_TARGET_DIR via build_slot.py')
    b.add_argument('worker', type=Path)
    b.add_argument('--source', default=BASE)
    r = sub.add_parser('render', help='Render selected factory programs; keep measurements by default')
    r.add_argument('worker', type=Path)
    r.add_argument('out', type=Path)
    r.add_argument('--programs', default='0', help='Comma-separated 0-based indices or all')
    r.add_argument('--fixture', nargs='+', choices=FIXTURES, default=['survey'])
    r.add_argument('--hz', type=int, default=48000, choices=[44100,48000,88200,96000])
    r.add_argument('--block', type=int, default=127, choices=[32,64,127,256,511,512,1024,2048])
    r.add_argument('--fast', action='store_true', help='Skip loudness and true peak')
    r.add_argument('--cache', type=Path)
    r.add_argument('--fresh', action='store_true', help='Force fresh timings and PCM')
    r.add_argument('--keep', action='store_true', help='Keep private stereo float WAVs; up to 12')
    c = sub.add_parser('compare', help='Compare paired schedule, patch and PCM fingerprints')
    c.add_argument('left', type=Path)
    c.add_argument('right', type=Path)
    w = sub.add_parser('listen', help='Build a private offline A/B listening page')
    w.add_argument('manifest', type=Path)
    w.add_argument('out', type=Path)
    args = parser.parse_args()
    if args.cmd == 'build':
        build(args.worker, args.source)
    elif args.cmd == 'render':
        render(args)
    elif args.cmd == 'compare':
        return compare(args.left, args.right)
    else:
        sp.run([sys.executable, '-B', HERE / 'forge_lab_listen.py', args.manifest, args.out], check=True)


if __name__ == '__main__':
    sys.exit(main())
