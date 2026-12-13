"""Check complete editable sessions against the 907ba411 Linux PCM24 references."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile


SONGS = {
    'Gravity': '93e029c363475802a369b23d022549441f8c8fdfb9773355b44ddba0874bfb27',
    'Neon Cathedral': '0740e2755f8a11ffe2888d5453b1c6f7cc5d4d69ef5c299cf8b1b00e115d2156',
    'Paper Lanterns': '1704522f2a1b34092c3eea9660d5b086475d224cf98fd6741ee0fc0bf5892344',
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cli', type=Path)
    args = parser.parse_args()
    errors = []
    for title, expected in SONGS.items():
        project, = Path('examples/showcase').glob(f'*/{title}.rizz.json')
        with tempfile.TemporaryDirectory() as folder:
            for block in (512, 4096):
                out = Path(folder) / f'{block}.wav'
                subprocess.run([args.cli, 'render', project, out, '--pcm24', '--rate', '48000',
                                '--block', str(block)], check=True)
                digest = hashlib.sha256(out.read_bytes()).hexdigest()
                stats = json.loads(subprocess.check_output([args.cli, 'analyze', out]))
                print(title, block, digest, stats['integrated_lufs'], stats['sample_peak_dbfs'], flush=True)
                if digest != expected or stats['clipped_samples']:
                    errors.append(f'{title}/{block}')
    if errors:
        raise SystemExit('Changed PCM or clipping: ' + ', '.join(errors))


if __name__ == '__main__':
    main()
