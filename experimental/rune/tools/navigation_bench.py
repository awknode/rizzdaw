"""Compare two trusted Studio builds on the fixed 10k-clip navigation replay."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import statistics
import subprocess

SCRIPT = Path(__file__).with_name('navigate.json').resolve()
# Taps emit a pointer down then a release. Multiple events can share a frame.
INPUTS = [3, 9, 14, 15, 20, 21, 27]


def sha(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def run(exe, project, folder, submit):
    # Frame 27 is the pan input itself. Keep the original replay's trailing
    # second when comparing pixels; --settle alone won't extend --frames.
    count = 28 if submit else 88
    args = [exe, '--scale', '1', '--size', '1280x720', '--fps', '60',
            '--frames', str(count), '--script', SCRIPT]
    if not submit:
        # Save the settled state in a separate final raster. Intermediate ticks
        # measure UI work and can skip GPU encoding in this mode.
        args += ['--settle', '--snap', folder / 'end.png', '--tree', folder / 'end.json']
    env = dict(os.environ, RIZZ_AUDIO='0', RIZZ_PROJECT=str(project),
               RUNE_MOTION_GATE=str(folder / 'motion'), MOTION_GATE_REC='1')
    with (folder / 'run.log').open('xb') as log:
        subprocess.run(args, env=env, check=True, timeout=600, stdout=log, stderr=log)
    recording = folder / 'motion.rec.json'
    data = json.loads(recording.read_bytes())
    frames = data['frame_cpu_ms']
    indices = sorted({i for i, _ in data['inputs']})
    if (indices != INPUTS or len(frames) != count or data['hz'] != 60
            or data['size'] != [1280, 720] or not all(math.isfinite(t) and t >= 0 for t in frames)):
        raise ValueError(f'unexpected recording in {folder}: {indices}, {len(frames)} frames')
    sample = {k: data[k] for k in ('size', 'hz', 'inputs', 'frame_cpu_ms')}
    sample['input_ms'] = [frames[i] for i in indices]
    if not submit:
        tree = json.loads((folder / 'end.json').read_bytes())
        labels = [e['text'] for e in tree['elements'] if e.get('text')]
        clips = sum(e.get('key', '').startswith('clip-') for e in tree['elements'])
        if (tree['animating'] or 'TRACKS   119–127 / 128' not in labels
                or '79 bars   /   2x' not in labels or clips != 369):
            raise ValueError(f'replay did not settle at the expected viewport in {folder}')
        sample['end'] = [sha(folder / f'end.{ext}') for ext in ('png', 'json')]
    (folder / 'sample.json').write_text(json.dumps(sample, indent=2), encoding='utf-8')
    # Discard only this run's bulky motion/luminance grids after saving timings.
    recording.unlink()
    return sample


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('before', type=Path)
    parser.add_argument('after', type=Path)
    parser.add_argument('project', type=Path)
    parser.add_argument('output', type=Path, help='new directory for raw frame timings and logs')
    parser.add_argument('--pairs', type=int, default=6)
    parser.add_argument('--submit', action='store_true', help='force raster and submission on every tick')
    args = parser.parse_args()
    if args.pairs < 1:
        parser.error('need at least one pair')
    binaries = [args.before.resolve(strict=True), args.after.resolve(strict=True)]
    project = args.project.resolve(strict=True)
    args.output.mkdir()
    meta = dict(builds=[sha(p) for p in binaries], project=sha(project), script=sha(SCRIPT),
                submit=args.submit, pairs=args.pairs)
    (args.output / 'meta.json').write_text(json.dumps(meta, indent=2), encoding='utf-8')
    reference = None
    samples = [[], []]
    for pair in range(args.pairs):
        for i in (pair % 2, 1 - pair % 2):
            folder = args.output / f'{pair+1:02}-{"after" if i else "before"}'
            folder.mkdir()
            sample = run(binaries[i], project, folder, args.submit)
            if not args.submit:
                reference = reference or sample['end']
                if sample['end'] != reference:
                    raise ValueError(f'final image or semantic tree differs in {folder}')
            samples[i].append(sample['input_ms'])
            print(folder.name, [round(x, 2) for x in sample['input_ms']], flush=True)
    for tag, runs in zip(['before', 'after'], samples):
        flat = [t for row in runs for t in row]
        print(tag, 'median ms by frame', dict(zip(INPUTS, map(statistics.median, zip(*runs)))))
        print(tag, 'median ms', statistics.median(flat), 'max ms', max(flat),
              'over budget', sum(t > 1000 / 60 for t in flat), '/', len(flat))
    print('paired change in median input ms', statistics.median(
        statistics.median(b) - statistics.median(a) for a, b in zip(*samples)))


if __name__ == '__main__':
    main()
