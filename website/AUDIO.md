# Player audio and project download

The player opens with [Gravity](../examples/showcase/gravity/README.md).
The first three entries have individual session ZIPs. Select
[Night Market](../examples/night-market/README.md) for the guided tutorial.
To render the session again, run `python3 website/encode_session.py --cli
target/debug/rizzdaw-cli` from the repository root with FFmpeg on `PATH`.
This uses the complete native stereo PCM24 export, creates a 224 kb/s MP3
and measures 304 waveform peaks from the decoded file. Match `seconds` in
`content/night-market.json` to the decoded duration. The chapter buttons
seek within that same performance.

The three earlier previews each play one **four-bar loop in A minor, 120 BPM, 4/4**.
These decode to **8.000 s** (384,000 stereo frames at 48 kHz).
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

## Rebuild the shorter loops from the repository root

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

## Factory sessions · Inspire preview

Run `python3 website/encode_session.py --factory --cli target/debug/rizzdaw-cli`
from the repository root. It renders each Songs entry in the factory catalog
to stereo PCM24 at 48 kHz, analyzes the result, then encodes at 224 kb/s
and measures duration and waveform peaks from the MP3. The three new covers
use the waveform bins as contour lines.

| Session | Time | Tempo | Key |
| --- | --- | --- | --- |
| Silt Radio | 1:20 | 84 | D minor |
| Rose Quartz | 0:56 | 120 | A♭ major |
| Signal Hill | 0:40 | 168 | E minor |

The projects, sounds, catalog and MIDI are from the [CC0 factory
collection](../examples/factory/README.md). The web pack excludes generator
scripts. Keep the project media together and open with a preview build.

## Studio sessions · Inspire preview

Gravity, Neon Cathedral and Paper Lanterns are separate compositions in
`examples/showcase`. Each project contains its own media references. No
plug-in folder, factory library or code execution is needed to play them.
The mastering devices are in the project; the website applies no additional
processing beyond MP3 encoding. From the repository root:

```sh
python3 website/encode_session.py --showcase --cli target/debug/rizzdaw-cli
python3 website/build.py
python3 website/check_showcase.py --cli target/debug/rizzdaw-cli
```

The encoder writes the player waveforms and measured durations. Update
`content/showcase.json` when musical cues change. The independent ZIP check
opens each project in a temporary directory, looks for missing media, checks
the MIDI voices and enabled processors, compares PCM24 renders at 512 and
4096 frames and compares the decoded MP3 and render downmixed at 2 kHz.
The original score sources stay in Git; only the project, media, notes and
license files go into each web download.

## Package the downloads

`build.py` generates the archives from the example directories and adds
both licenses. Keep each folder intact when extracting. The example commands
in the guides are intended for a source checkout.

```bash
python3 website/build.py
unzip -t website/dist/media/audio/night-market.zip
unzip -t website/dist/media/audio/afterglow.zip
unzip -t website/dist/media/audio/factory.zip
```
