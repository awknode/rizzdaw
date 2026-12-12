# Player audio and project download

Each preview plays one complete **four-bar loop in A minor, 120 BPM, 4/4**.
All three decode to **8.000 s** (384,000 stereo frames at 48 kHz).
`ffprobe` reports **8.040 s** including MP3 encoder delay and padding.

| Track | File in `media/audio/` | RizzDAW source |
|---|---|---|
| Afterglow Mix | `afterglow.mp3` | [Afterglow-Mix.rizz.json](../examples/afterglow/Afterglow-Mix.rizz.json), including its group, returns and automation |
| Radio Walk | `radio-walk.mp3` | [New song with the Breaks drum print](../docs/link.md) and `radio-walk.recipe.json` |
| Moonrise | `moonrise.mp3` | Afterglow Mix with the [swung Prism lead and filter sweep](../docs/agent-guide.md#five-minute-example-moonrise) from `moonrise.recipe.json` |

To play the download, extract **all** of `afterglow.zip`, open
`afterglow/Afterglow-Mix.rizz.json` in RizzDAW and press **Space**.
Keep the WAVs beside the projects. The [example guide](../examples/afterglow/README.md)
also covers the original mix and the editable Live version.

## Rebuild from the repository root

Use a clean checkout (sources: `ad3d509`), Bash, Python 3 and FFmpeg with
libmp3lame (7.1.6 here). Build with `cargo build --locked -p rizzdaw-cli`
or set `CLI` to the absolute path of an existing build. Run the blocks in
order in one shell. Only the web assets are replaced; intermediate files
stay in a fresh temporary directory.

```bash
set -eu
cli=${CLI:-"$PWD/target/debug/rizzdaw-cli"}
out="$PWD/website/media/audio"
work=$(mktemp -d)
mkdir -p "$out"
cp -R examples/afterglow "$work/"
(
  cd "$work"
  mix=afterglow/Afterglow-Mix.rizz.json
  "$cli" new-song Radio --bpm 120 --bars 4 --root 57 --scale minor
  "$cli" beat breaks Radio/Breaks.wav --bpm 120
  "$cli" apply Radio/Song.rizz afterglow/radio-walk.recipe.json Radio/Mix.rizz
  "$cli" apply "$mix" afterglow/moonrise.recipe.json afterglow/Moonrise.rizz
  "$cli" render "$mix" afterglow.wav --rate 48000 --block 512
  "$cli" render Radio/Mix.rizz radio-walk.wav --rate 48000 --block 512
  "$cli" render afterglow/Moonrise.rizz moonrise.wav --rate 48000 --block 512
)
```

`rizzdaw-cli analyze` measured −15.58, −14.45 and −15.55 LUFS respectively
on the float WAVs. Trim Radio Walk by 1.1 dB to match and taper the last
20 ms of each clip to avoid clicks when playback stops.

```bash
encode() {
  ffmpeg -v error -y -i "$work/$1.wav" -map_metadata -1 \
    -af "volume=${3}dB,afade=t=out:st=7.98:d=0.02" \
    -c:a libmp3lame -b:a 192k -metadata title="$2" -metadata artist=RizzDAW \
    "$out/$1.mp3"
}
encode afterglow 'Afterglow Mix' 0
encode radio-walk 'Radio Walk' -1.1
encode moonrise Moonrise 0
```

Each JSON file is a plain array of 152 peaks from the **decoded MP3**.
Take the largest absolute sample across both channels in each equal-time
bin and divide by the largest peak in the track.

```bash
python3 - "$out" <<'PY'
import json, struct, subprocess, sys
from pathlib import Path

for name in ('afterglow', 'radio-walk', 'moonrise'):
    mp3 = Path(sys.argv[1], name + '.mp3')
    pcm = subprocess.check_output(['ffmpeg', '-v', 'error', '-xerror', '-i', mp3,
                                   '-f', 'f32le', '-'])
    frames = [max(abs(l), abs(r)) for l, r in struct.iter_unpack('<ff', pcm)]
    n = len(frames)
    assert n == 384000 and 0 < max(frames) < 1
    peaks = [max(frames[i*n//152:(i+1)*n//152]) for i in range(152)]
    peak = max(peaks)
    data = [round(p / peak, 4) for p in peaks]
    mp3.with_suffix('.json').write_text(json.dumps(data, separators=(',', ':')) + '\n')
PY
```

Package only the original example files and both licenses. Adapt the
README links for use outside a checkout. The example commands in that
guide are for running from a source checkout.

```bash
python3 - "$out" <<'PY'
import sys, zipfile
from pathlib import Path

src = Path('examples/afterglow')
files = '''Afterglow.rizz.json Afterglow-Live.rizz.json Afterglow-Mix.rizz.json
break.wav sub.wav chords.wav glass.wav glass.mid moonrise.recipe.json
radio-walk.recipe.json side-street.rack.json README.md'''.split()
base = 'https://github.com/mojomast/rizzdaw/blob/ad3d50952920bf43d9cf83cb679e5102daaeda80/'
intro = ('Extract the whole folder. Open `Afterglow-Mix.rizz.json` in RizzDAW '
         'and press **Space**. Keep the WAVs beside the projects. The shell '
         'commands below are for a RizzDAW source checkout.\n\n')
with zipfile.ZipFile(Path(sys.argv[1], 'afterglow.zip'), 'w') as z:
    for path in [src / f for f in files] + [Path('LICENSE-MIT'), Path('LICENSE-APACHE')]:
        data = path.read_bytes()
        if path.name == 'README.md':
            text = path.read_text(encoding='utf-8').replace('](../../', '](' + base)
            data = text.replace('\n\n', '\n\n' + intro, 1).encode()
        entry = zipfile.ZipInfo('afterglow/' + path.name)
        entry.external_attr = 0o100644 << 16
        z.writestr(entry, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
PY
unzip -t "$out/afterglow.zip"
```
