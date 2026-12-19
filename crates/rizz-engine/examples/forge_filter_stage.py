"""Run in build_slot.py --quick on an exact archived consumer; supply fresh private OUTPUT_DIR."""
import csv
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile

from forge_clock_match import loudness

SOURCE = '6196e56ed10f8f8e0c94943e51b98c876b12ab3f'


def main(out):
    os.umask(0o077)
    out.mkdir()
    src = Path(os.environ['CARGO_TARGET_DIR']).resolve() / 'stage'
    src.mkdir()
    os.environ['TMPDIR'] = str(src)
    archive = subprocess.check_output(['git', 'archive', SOURCE])
    with tarfile.open(fileobj=io.BytesIO(archive)) as tree:
        tree.extractall(src, filter='data')
    del archive
    probe = Path('crates/rizz-engine/examples/forge_filter_stage.rs')
    (src / probe).parent.mkdir(exist_ok=True)
    shutil.copyfile(probe, src / probe)
    shutil.copyfile(probe, out / probe.name)
    cmd = ['cargo', 'run', '--locked', '--offline', '-p', 'rizz-engine',
           '--example', probe.stem, '--', out / 'raw']
    data = subprocess.check_output(cmd, cwd=src)
    (out / 'stage.csv').write_bytes(data)
    rows = list(csv.DictReader(io.StringIO(data.decode())))
    expected = {(str(hz), mode, q, str(notes)) for hz in [44100, 48000, 88200, 96000]
                for mode in ['low', 'cascade', 'ladder'] for q in ['0.35', '0.85', '1']
                for notes in [1, 3]}
    cells = {(r['hz'], r['mode'], r['resonance'], r['voices']) for r in rows}
    if cells != expected or len(rows) != len(expected):
        raise ValueError('Invalid filter matrix')
    files = sorted((out / 'raw').glob('*.wav'))
    if len(files) != 9:
        raise ValueError('Missing chord')
    levels = {p.name: loudness(p) for p in files}
    target = min(-23., *(i - peak - 3.2 for i, peak in levels.values()))
    (out / 'matched').mkdir()
    report = dict(source=SOURCE, target=target, raw_lufs_dbtp=levels, matched={})
    for path in files:
        dest = out / 'matched' / path.name
        gain = target - levels[path.name][0]
        subprocess.run(['ffmpeg', '-nostdin', '-v', 'error', '-n', '-threads', '1', '-i', path,
                        '-af', f'volume={gain:.9f}dB:precision=double', '-c:a', 'pcm_s24le', dest],
                       check=True)
        measured, peak = loudness(dest)
        if abs(measured - target) > 0.1 or peak > -3.:
            raise ValueError(f'Invalid matched audio {dest}')
        report['matched'][path.name] = dict(gain=gain, lufs=measured, dbtp=peak)
    (out / 'levels.json').write_text(json.dumps(report, indent=2))
    print('Validated', len(cells), 'cases and', len(files), 'fixed-gain copies at', target, 'LUFS')


if __name__ == '__main__':
    main(Path(sys.argv[1]).resolve())
