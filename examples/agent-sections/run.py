#!/usr/bin/env python3
"""Lantern Current — six bars of editable Forge MIDI in D Dorian."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import struct


# Each row is two bars: (local eighth, MIDI key, length in eighths, velocity).
PARTS = {
    "Keel": [
        [(0, 38, 5, 76), (6, 45, 1, 55), (8, 36, 5, 70), (15, 40, 1, 54)],
        [(0, 43, 2, 104), (3, 50, 1, 79), (5, 43, 2, 95), (7, 47, 1, 72),
         (8, 45, 2, 108), (11, 52, 1, 82), (13, 45, 2, 96), (15, 43, 1, 78)],
        [(0, 41, 6, 73), (7, 40, 1, 53), (8, 38, 7, 65)],
    ],
    "Beacon": [
        [(1, 69, 2, 64), (4, 72, 1, 52), (5, 74, 2, 72), (10, 67, 3, 58), (14, 64, 1, 46)],
        [(0, 71, 1, 109), (2, 74, 1, 85), (3, 76, 2, 114), (6, 74, 1, 87), (7, 71, 1, 77),
         (8, 72, 2, 112), (11, 76, 1, 94), (12, 79, 2, 118), (14, 76, 1, 88), (15, 72, 1, 76)],
        [(1, 69, 3, 69), (5, 65, 2, 55), (8, 64, 2, 58), (10, 62, 4, 48)],
    ],
}
PATCHES = {
    "Keel": {"version": 1, "set": {"osc1.table": "Basic", "osc1.pos": 0.2,
             "osc1.level": 0.48, "filter1.mode": "low", "filter1.cutoff": 0.43}, "route": []},
    "Beacon": {"version": 1, "set": {"osc1.table": "Basic", "osc1.pos": 0.5,
               "osc1.level": 0.35, "filter1.mode": "low", "env1.sustain": 0.45},
               "route": [{"slot": 3, "source": "velocity", "dest": "osc1.pos", "depth": -0.25}]},
}
# Project ticks, not clip ticks. Reverse the response to accents in the middle.
CURVES = {
    "matrix.3.depth": [(0, -0.25), (6720, -0.25), (7680, 0.375), (14400, 0.375), (15360, -0.125)],
    "filter1.cutoff": [(0, 950), (7680, 3700), (13440, 6200), (15360, 1400), (22080, 700)],
    "osc1.level": [(0, 0.25), (7680, 0.5), (14400, 0.5), (15360, 0.25), (22080, 0.125)],
}


def notes(row):
    return [dict(start=t * 480, key=k, duration=n * 480 - 60, velocity=v) for t, k, n, v in row]


def score():
    actions = [dict(op="tempo", bpm=120)]
    for track, rows in PARTS.items():
        actions.append(dict(op="live_forge", name=track, bars=2, patch=PATCHES[track]))
        for bar, clip, row in zip((1, 3, 5), (track, "Flare", "Embers"), rows, strict=True):
            if bar > 1:
                actions.append(dict(op="midi_clip", track=track, name=clip, at_bar=bar, bars=2))
            actions.append(dict(op="notes", track=track, clip=clip, notes=notes(row)))
    for key, curve in CURVES.items():
        actions.append(dict(op="automate", track="Beacon", target="forge:" + key,
                            points=[dict(tick=t, value=v) for t, v in curve]))
    actions.extend([
        dict(op="mix", track="Keel", volume_db=-6),
        dict(op="mix", track="Beacon", volume_db=-8, pan=0.125),
        dict(op="add_return", name="Cove", effect="reverb"),
        dict(op="route", track="Beacon", sends=[dict(to="Cove", db=-14, tap="post")]),
    ])
    return {"version": 1, "actions": actions}


def check(ok, message):
    if not ok:
        raise SystemExit(message)


def verify(song):
    tracks = {t["name"]: t for t in song["tracks"]}
    check(song["tempo_bpm"] == 120 and song["track_count"] == 3 and not song["warnings"],
          f"Unexpected project state; warnings: {song['warnings']}")
    clips = [c for t in tracks.values() for c in t["clips"]]
    check(len(clips) == len({c["id"] for c in clips}) == len({c["media"] for c in clips}) == 6,
          "Expected six independent clips and backings")
    for name, rows in PARTS.items():
        track = tracks[name]
        check(track["forge"]["enabled"] and track["forge"]["patch"] == PATCHES[name], name)
        for i, (clip, row) in enumerate(zip(track["clips"], rows, strict=True)):
            label = (name, "Flare", "Embers")[i]
            check(clip["name"] == label and clip["start_ticks"] == 7680 * i
                  and clip["length_ticks"] == 7680 and clip["midi"]["bars"] == 2
                  and clip["midi"]["notes"] == notes(row), f"Changed section: {name}/{label}")
    lead, room = tracks["Beacon"], tracks["Cove"]
    bank = lead["forge_lanes"]
    check(bank["bindings"] == [dict(instrument=lead["forge"]["id"], slot=3, source="velocity",
                                    via=None, dest="osc1.pos")], "Wrong Matrix binding")
    lanes = {lane["target"]: lane["points"] for lane in bank["lanes"]}
    for key, curve in CURVES.items():
        check(lanes["forge." + key] == [dict(tick=t, value=v, shape="linear") for t, v in curve], key)
    # A solitary post-fader send may round-trip through the legacy wire form.
    mix = lead["mix"]
    if "sends" in mix:
        sends = mix["sends"]
    else:
        check(mix["version"] == 1, "Unknown send representation")
        sends = [dict(target=mix["send"], db=mix["send_db"], tap="PostFader")]
    check(room["mix"]["role"] == "Return" and room["devices"][0]["type"] == "builtin.reverb"
          and sends == [dict(target=room["id"], db=-14, tap="PostFader")], "Cove send")


def check_render(path):
    # Python <3.12's wave module rejects WAVE_FORMAT_EXTENSIBLE. Verify
    # the CLI's PCM subtype, frame layout and declared length directly.
    with path.open("rb") as wav:
        header = wav.read(12)
        check(header[:4] == b"RIFF" and header[8:] == b"WAVE", "Expected RIFF/WAVE")
        fmt = None
        while True:
            chunk = wav.read(8)
            check(len(chunk) == 8, "Missing audio data")
            tag, size = struct.unpack("<4sI", chunk)
            if tag == b"data":
                break
            if tag == b"fmt ":
                check(16 <= size <= 64, "Invalid format size")
                fmt = wav.read(size)
                check(len(fmt) == size, "Truncated format")
            else:
                wav.seek(size, 1)
            wav.seek(size % 2, 1)
        check(fmt is not None, "Missing format")
        code, channels, rate, _, stride, bits = struct.unpack_from("<HHIIHH", fmt)
        if code == 0xFFFE:
            check(len(fmt) >= 40 and struct.unpack_from("<HH", fmt, 16) == (22, 24)
                  and fmt[24:40] == bytes.fromhex("0100000000001000800000aa00389b71"),
                  "Expected extensible PCM24")
            code = 1
        check((code, channels, rate, stride, bits, size) == (1, 2, 48000, 6, 24, 768000 * 6),
              "Expected 16 s of stereo PCM24")
        for section in ("Opening", "Flare", "Embers"):
            data = wav.read(192000 * 6)
            check(len(data) == 192000 * 6, f"Truncated {section}")
            peak = max(abs(int.from_bytes(data[i:i + 3], "little", signed=True))
                       for i in range(0, len(data), 3)) / 8388608
            check(0.0001 < peak < 0.99999, f"Check {section} peak: {peak}")
            print(f"{section}: mix peak {peak:.5f}")
        check(len(wav.read(192000 * 6)) == 192000 * 6, "Truncated tail")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new directory for project and media")
    parser.add_argument("--render", action="store_true")
    args = parser.parse_args()
    cli = os.environ.get("RIZZDAW_CLI", "rizzdaw-cli")
    out = args.output
    out.mkdir()

    def call(*command, payload=None):
        return json.loads(subprocess.check_output([cli, *command], input=payload))

    blank, recipe, song = out / "Blank.rizz", out / "score.json", out / "Lantern.rizz"
    seed = call("blank", blank)
    music = score()
    recipe.write_text(json.dumps(music, indent=2), encoding="utf-8")
    # Keep the recipe portable; pin both operations to this particular blank.
    guarded = json.dumps(dict(music, revision=seed["revision"])).encode()
    call("plan", blank, "-", payload=guarded)
    saved = call("apply", blank, "-", song, payload=guarded)
    reopened = call("inspect", song)
    check(reopened["revision"] == saved["revision"] and reopened["tracks"] == saved["state"]["tracks"],
          "Saved project differs from apply")
    verify(reopened)
    print(f"Verified six MIDI clips and three automation lanes in {song}")
    if args.render:
        wav = out / "Lantern.wav"
        subprocess.run([cli, "render", song, wav, "--rate", "48000", "--range", "8", "--pcm24"], check=True)
        check_render(wav)


if __name__ == "__main__":
    main()
