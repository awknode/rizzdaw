"""Generate deterministic Rune stress projects from the bundled Afterglow WAVs."""

import argparse
import json
import math
from pathlib import Path
import shutil
from uuid import UUID, uuid5


SOURCE = Path(__file__).resolve().parents[3] / "examples" / "afterglow"
WAVS = ("break.wav", "sub.wav", "chords.wav", "glass.wav")
LAYOUTS = ((8, 64), (32, 256), (64, 512), (128, 1024), (128, 10_000))
BAR_TICKS = 3840
BAR_FRAMES = 96_000  # Afterglow: 4 beats at 120 BPM, 48 kHz


def bars(track):
    """Split the four-bar source phrase, respecting the break's clip restart."""
    phrase = []
    for clip in track["clips"]:
        count, partial = divmod(clip["length_ticks"], BAR_TICKS)
        if partial or clip["start_ticks"] != len(phrase) * BAR_TICKS:
            raise ValueError("expected contiguous whole bars in Afterglow")
        for i in range(count):
            offset = clip["source_offset_frames"] + i * BAR_FRAMES
            phrase.append(dict(clip, length_ticks=BAR_TICKS, source_offset_frames=offset))
    if len(phrase) != 4 or track["devices"]:
        raise ValueError("expected four bars of dry audio in Afterglow")
    return phrase


def layout(source, track_count, clip_count):
    project = source["project"]
    phrases = [bars(track) for track in project["tracks"]]
    identity = uuid5(UUID(project["id"]), f"stress/{track_count}/{clip_count}")
    per_track, extra = divmod(clip_count, track_count)
    # Identical layers sum coherently. Keep the mix near its original level.
    trim = 20 * math.log10(track_count / len(phrases))
    tracks = []
    for row in range(track_count):
        index = row % len(phrases)
        original = project["tracks"][index]
        phrase = phrases[index]
        track_id = uuid5(identity, str(row))
        clips = [
            dict(phrase[i % len(phrase)], id=str(uuid5(track_id, str(i))),
                 start_ticks=i * BAR_TICKS)
            for i in range(per_track + (row < extra))
        ]
        tracks.append(dict(
            original, id=str(track_id), name=f"{row + 1:03} {original['name']}",
            volume_db=round(original["volume_db"] - trim, 3), clips=clips,
        ))

    end = len(tracks[0]["clips"]) * BAR_TICKS
    title = f"Afterglow Stress · {track_count} tracks · {clip_count} clips"
    result = dict(project, id=str(identity), title=title, tracks=tracks,
                  loop=dict(project["loop"], end_ticks=end))
    return dict(source, project=result)


def generate(output):
    source = json.loads((SOURCE / "Afterglow.rizz.json").read_bytes())
    project = source["project"]
    if project["tempo_bpm"] != 120 or project["ppq"] != 960 or len(project["tracks"]) != 4:
        raise ValueError("unexpected Afterglow timing or track count")
    pool = {(m["rel_path"], m["abs_path"], m["rate"]) for m in project["media"]}
    if pool != {(name, name, 48_000) for name in WAVS}:
        raise ValueError("unexpected Afterglow media")

    output.mkdir(mode=0o700)  # Require a fresh directory, even on a second run.
    for name in WAVS:
        with (SOURCE / name).open("rb") as src, (output / name).open("xb") as dst:
            shutil.copyfileobj(src, dst)
    paths = []
    for tracks, clips in LAYOUTS:
        path = output / f"stress-{tracks}-{clips}.rizz.json"
        with path.open("x", encoding="utf-8", newline="\n") as dst:
            json.dump(layout(source, tracks, clips), dst, sort_keys=True, separators=(",", ":"))
            dst.write("\n")
        paths.append(path)
    return paths


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new directory under an existing temporary folder")
    args = parser.parse_args()
    try:
        for path in generate(args.output):
            print(path)
    except (OSError, ValueError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
