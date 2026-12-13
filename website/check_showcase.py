"""Check the downloadable mixes in isolation, including their editable instruments."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parent
WEB = ROOT/'dist/media/audio'


def verify(cli, song, tmp):
    slug, title = song['slug'], song['name']
    with zipfile.ZipFile(WEB/f'{slug}.zip') as z:
        z.extractall(tmp)
    project = tmp/slug/f'{title}.rizz.json'
    subprocess.run([cli, 'validate', project], check=True)
    state = json.loads(subprocess.check_output([cli, 'inspect', project]))
    if state['warnings'] or state['track_count'] != song['tracks'] or state['tempo_bpm'] != song['bpm']:
        raise ValueError(f'{title}: unexpected metadata or warnings: {state["warnings"]}')
    for item in state['media']:
        source = project.parent/item['path_relative']
        if not source.resolve().is_relative_to(project.parent) or not source.is_file():
            raise ValueError(f'{title}: media not bundled: {source}')
    data = json.loads(project.read_text(encoding='utf8'))['project']
    voices = []
    for track in data['tracks']:
        for clip in track['clips']:
            midi = clip.get('org.rizzdaw.pattern', {}).get('midi')
            if midi:
                tone = midi['tone']
                voices.append(tone if isinstance(tone, str) else tone['preset'])
    if not voices or set(voices).intersection({'Silk', 'Prism', 'Hollow'}):
        raise ValueError(f'{title}: expected editable Inspire voices, got {set(voices)}')
    devices = [slot['type'] for track in [*data['tracks'], data['master']]
               for slot in track['devices'] if slot.get('enabled', True)]
    if not set(devices).difference({'builtin.filter', 'builtin.compressor', 'builtin.gain_pan'}):
        raise ValueError(f'{title}: no Sound effects in session')
    print(f'{title}: {len(voices)} MIDI clips, {len(devices)} enabled effects, {sorted(set(voices))}', flush=True)
    hashes = set()
    for block in (512, 4096):
        wav = tmp/f'{block}.wav'
        subprocess.run([cli, 'render', project, wav, '--pcm24', '--rate', '48000', '--block', str(block)], check=True)
        hashes.add(hashlib.sha256(wav.read_bytes()).hexdigest())
    if len(hashes) != 1:
        raise ValueError(f'{title}: mix changes with render block size')
    stats = json.loads(subprocess.check_output([cli, 'analyze', wav]))
    if stats['clipped_samples'] or stats['integrated_lufs'] is None or abs(stats['duration_seconds']-song['seconds']) > 0.01:
        raise ValueError(f'{title}: unexpected levels or duration: {stats}')
    # Compare the actual decoded player audio with the extracted session.
    # Downsample both to 2 kHz for a small, encoder-delay-aware comparison.
    from array import array
    import math
    import sys
    def decode(path):
        samples = array('f', subprocess.check_output(['ffmpeg', '-v', 'error', '-xerror', '-i', path,
                                                    '-ac', '1', '-ar', '2000', '-f', 'f32le', '-']))
        if sys.byteorder != 'little':
            samples.byteswap()
        return samples
    original, published = decode(wav), decode(WEB/f'{slug}.mp3')
    energy = sum(x*x for x in original)
    error = sum((x-y)**2 for x,y in zip(original, published))
    if abs(len(original)-len(published)) > 2 or not energy or math.sqrt(error/energy) > 0.1:
        raise ValueError(f'{title}: playback does not match the bundled project')
    print(f'{stats["duration_seconds"]:.2f}s, {stats["integrated_lufs"]:.2f} LUFS, '
          f'{stats["sample_peak_dbfs"]:.2f} dBFS, SHA256 {hashes.pop()}', flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--cli', default='rizzdaw-cli')
    options = parser.parse_args()
    for master in json.loads((ROOT/'content/masters.json').read_text(encoding='utf8')):
        with tempfile.TemporaryDirectory(prefix='RizzDAW session ') as directory:
            verify(options.cli, master, Path(directory).resolve())
