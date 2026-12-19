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

from forge_lab_build import HERE, build, digest, worker

FIXTURES = 'survey survey-tail portable hold arp legato pedal bend automation sync arrangement dense silence'.split()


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
    if trace['backend'] == 'score' and args.fixture != ['portable']:
        raise ValueError('Native score requires --fixture portable')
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


def divergence(left, right, r, s):
    name = f"{r['program']:03}-{r['fixture']}.wav"
    start = next((1024*i for i, (a, b) in enumerate(zip(r['blocks'], s['blocks'])) if a != b), None)
    if start is None:
        raise ValueError('PCM and block fingerprints disagree')
    if not all((d / name).is_file() for d in (left, right)):
        return f"PCM at frames {start}..{min(start+1024, r['frames'])-1}"
    import numpy as np
    from scipy.io import wavfile
    waves = []
    for root, row in [(left,r),(right,s)]:
        hz, samples = wavfile.read(root/name)
        if (hz != row['hz'] or samples.shape != (row['frames'], 2)
                or samples.dtype != np.dtype('<f4')
                or sha256(samples.tobytes()).hexdigest() != row['pcm_sha256']):
            raise ValueError(f'Unbound audio: {root/name}')
        waves.append(samples)
    a, b = waves
    frame, ch = divmod(int(np.argmax(a.view('<u4') != b.view('<u4'))), 2)
    delta = np.abs(a.astype(float)-b)
    return (f"PCM frame {frame} {'LR'[ch]}: {a[frame,ch]:.8g} vs {b[frame,ch]:.8g}; "
            f"max delta {delta.max():.8g}, RMS {np.sqrt(np.mean(delta**2)):.8g}")


def compare(left, right):
    def load(directory):
        report = json.loads((directory / 'report.json').read_bytes())
        rows = report['rows']
        by_key = {(r['fixture'], r['program']): r for r in rows}
        if not rows or len(rows) != len(by_key) or report['summary']['count'] != len(rows):
            raise ValueError('Missing or duplicate report entries')
        for (fixture, program), row in by_key.items():
            if (fixture not in FIXTURES or type(program) is not int or not 0 <= program < 128
                    or stamp(report['schedules'][fixture]) != row['schedule_id']
                    or len(row['blocks']) != (row['frames']+1023)//1024):
                raise ValueError('Unbound fixture or truncated block list')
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
                cause = divergence(left, right, r, s)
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
    b.add_argument('--source', help='Exact local consumer revision; defaults to the backend pin')
    b.add_argument('--backend', choices=['live','score'], default='live')
    t = sub.add_parser('clock', help='Under build_slot: reproduce, correct and audition grid timing')
    t.add_argument('out', type=Path)
    m = sub.add_parser('motion', help='Study moving pulse width on captured recipe frames')
    m.add_argument('frames', type=Path)
    m.add_argument('out', type=Path)
    i = sub.add_parser('impact', help='Suggest focused development checks from pinned local Cargo inputs')
    i.add_argument('before')
    i.add_argument('after')
    g = sub.add_parser('gallery', help='Make a local 128-patch matched preview browser')
    g.add_argument('worker', type=Path)
    g.add_argument('out', type=Path)
    h = sub.add_parser('host', help='Under build_slot: compare restored VST3 realtime/offline outputs')
    h.add_argument('out', type=Path)
    o = sub.add_parser('osc', help='Under build_slot: measure whole-node oscillator quality options')
    o.add_argument('out', type=Path)
    tone = sub.add_parser('tone', help='Under build_slot: whole-node PW spectra with high-rate controls')
    tone.add_argument('out', type=Path)
    voice = sub.add_parser('voice', help='Under build_slot: compare all factory legato voices')
    voice.add_argument('out', type=Path)
    screen = sub.add_parser('screen', help='Replay pinned whole-node, stress and expression evidence')
    screen.add_argument('root', type=Path)
    screen.add_argument('out', type=Path)
    pb = sub.add_parser('phrase-build', help='Under build_slot: build the stock recipe/score renderer')
    pb.add_argument('out', type=Path)
    prism = sub.add_parser('prism', help='Render the expressive Prism trial and its route controls')
    prism.add_argument('worker', type=Path)
    prism.add_argument('out', type=Path)
    touch = sub.add_parser('touch', help='Articulation, filter, modulation and polyphonic controls')
    touch.add_argument('worker', type=Path)
    touch.add_argument('out', type=Path)
    stress = sub.add_parser('stress', help='Under build_slot: stress the factory, voices and edited patches')
    stress.add_argument('out', type=Path)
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
        build(args.worker, args.source, args.backend)
    elif args.cmd == 'clock':
        from forge_lab_clock import run
        run(args.out)
    elif args.cmd == 'impact':
        from forge_lab_impact import show
        show(args.before, args.after)
    elif args.cmd == 'gallery':
        from forge_lab_gallery import gallery
        gallery(args.worker, args.out)
    elif args.cmd == 'host':
        from forge_lab_host import run
        run(args.out)
    elif args.cmd == 'voice':
        from forge_lab_voice import run
        run(args.out)
    elif args.cmd == 'screen':
        from forge_lab_screen import run
        run(args.root, args.out)
    elif args.cmd == 'phrase-build':
        build(args.out, phrase=True)
    elif args.cmd == 'prism':
        from forge_lab_prism import run
        run(args.worker, args.out)
    elif args.cmd == 'touch':
        from forge_lab_touch import run
        run(args.worker, args.out)
    elif args.cmd in ('osc','stress','tone'):
        from forge_lab_osc import run
        run(args.out, stress=args.cmd=='stress', quality=args.cmd=='tone')
    elif args.cmd == 'motion':
        script = HERE.parents[1] / 'rizz-dsp/examples/forge_pulse_motion.py'
        sp.run([sys.executable,'-B',script,args.frames,args.out], check=True,
               env=dict(os.environ, OPENBLAS_NUM_THREADS='1', OMP_NUM_THREADS='1'))
    elif args.cmd == 'render':
        render(args)
    elif args.cmd == 'compare':
        return compare(args.left, args.right)
    else:
        sp.run([sys.executable, '-B', HERE / 'forge_lab_listen.py', args.manifest, args.out], check=True)


if __name__ == '__main__':
    sys.exit(main())
