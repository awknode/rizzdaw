"""Serialized live-clock compatibility check against a stock consumer."""
import csv
import io
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile

from forge_clock_listen import CLOCK, git

BASE = '6196e56ed10f8f8e0c94943e51b98c876b12ab3f'


def main(out):
    os.umask(0o077)
    out.mkdir()
    src = Path(os.environ['CARGO_TARGET_DIR']).resolve() / 'edge'
    src.mkdir()
    os.environ['TMPDIR'] = str(src)
    with tarfile.open(fileobj=io.BytesIO(git('archive', BASE))) as tree:
        tree.extractall(src, filter='data')
    path = Path('crates/rizz-engine/examples/forge_clock_edges.rs')
    (src / path).parent.mkdir(exist_ok=True)
    shutil.copyfile(path, src / path)
    results = []
    for label in ('legacy', 'anchored'):
        if label == 'anchored':
            subprocess.run(['git', 'apply', '-'], cwd=src, check=True,
                           input=git('diff', CLOCK + '^', CLOCK))
        raw = subprocess.check_output(['cargo', 'run', '--locked', '--offline', '-p',
                                       'rizz-engine', '--example', path.stem], cwd=src)
        (out / (label + '.csv')).write_bytes(raw)
        rows = list(csv.DictReader(io.StringIO(raw.decode())))
        data = {r['case']: r for r in rows}
        if len(rows) != 10 or len(data) != 10:
            raise ValueError('Missing or duplicate case')
        results.append(data)
    a, b = results
    if a['steady'] != b['steady'] or a['tie_zero'] != b['tie_zero']:
        raise ValueError('Unexpected change in timing controls')
    for key in a:
        print(key, a[key]['onset'], b[key]['onset'], 'PCM equal', a[key]['hash'] == b[key]['hash'],
              'cutoff equal', a[key]['cutoff_hash'] == b[key]['cutoff_hash'])


if __name__ == '__main__':
    main(Path(sys.argv[1]).resolve())
