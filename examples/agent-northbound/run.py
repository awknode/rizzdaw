#!/usr/bin/env python3
"""Rebuild Kyle Durepos's Northbound Static and make a separate Lead variation."""

import argparse
import copy
import json
import math
import os
from pathlib import Path
import struct
import subprocess


RECIPES = Path(__file__).resolve().parent / "recipes"
BAR = 3840
SECTIONS = ("Intro", "Verse", "Chorus A", "Breakdown", "Chorus B", "Outro")
EDGES = (0, 2, 8, 16, 20, 28, 32)  # bars elapsed
COUNTS = {
    "Bass": (0, 42, 64, 6, 64, 8),
    "Drums": (5, 76, 169, 24, 185, 10),
    "Pad": (3, 24, 64, 8, 64, 16),
    "Lead": (9, 15, 32, 6, 42, 9),
}


def check(ok, message):
    if not ok:
        raise SystemExit(message)


def actions(*names):
    result = []
    for name in names:
        recipe = json.loads((RECIPES / (name + ".json")).read_bytes())
        check(recipe["version"] == 1, f"Unsupported recipe: {name}")
        result.extend(recipe["actions"])
    return result


def tracks(song):
    return {t["name"]: t for t in song["tracks"]}


def check_sections(song, expected):
    parts = tracks(song)
    check(song["tempo_bpm"] == 124 and song["clip_count"] == song["media_count"] == 24
          and song["overview"]["bars"] == 32 and song["overview"]["note_count"] == 945,
          "Expected 124 BPM and 24 clips with separate backings")
    ids, media = set(), set()
    for name, counts in COUNTS.items():
        track = parts[name]
        check(track["forge"]["enabled"] and len(track["clips"]) == 6, name)
        for i, clip in enumerate(track["clips"]):
            label = f"{name} {SECTIONS[i]}" if i else name
            start, end = EDGES[i] * BAR, EDGES[i + 1] * BAR
            midi = clip["midi"]
            check(clip["name"] == label and clip["start_ticks"] == start and clip["end_ticks"] == end
                  and midi["bars"] * BAR == end - start and len(midi["notes"]) == counts[i]
                  and midi["notes"] == expected[label], f"Changed section: {label}")
            ids.add(clip["id"])
            media.add(clip["media"])
    check(len(ids) == len(media) == 24 and media == {m["id"] for m in song["media"]},
          "Missing or shared clip/media identity")
    check(sum(m["length_frames"] for m in song["media"]) == 11_891_612, "Backing length")
    # The contributor moved these five pickups forward two ticks to fit hard cuts.
    for clip, duration in zip(parts["Drums"]["clips"][1:], (180, 175, 190, 175, 190)):
        check(any(n["start"] == 0 and n["key"] == 36 and n["duration"] == duration
                  for n in clip["midi"]["notes"]), f"Missing downbeat: {clip['name']}")


def check_mix(song, finish):
    parts = tracks(song)
    check(len(parts) == song["track_count"] == 6 and song["master"]["volume_db"] == -3, "Mix")
    for action in finish:
        op = action["op"]
        if op == "master":
            continue
        track = parts[action.get("track", action.get("name"))]
        name = track["name"]
        if op == "forge":
            patch = track["forge"]["patch"]
            check(patch == {"version": 1, "set": action["set"], "route": action["route"]}, name)
        elif op == "automate":
            key = action["target"].replace(":", ".")
            bank = track["forge_lanes"]
            lanes = {lane["target"]: lane["points"] for lane in bank["lanes"]}
            check(lanes[key] == [dict(shape="linear", **p) for p in action["points"]], f"{name}: {key}")
            if key.startswith("forge.matrix."):
                slot = int(key.split(".")[2])
                forge = track["forge"]
                route = next(r for r in forge["patch"]["route"] if r["slot"] == slot)
                binding = dict(instrument=forge["id"], slot=slot, source=route["source"],
                               via=route.get("via"), dest=route["dest"])
                check(binding in bank["bindings"], f"{name}: unbound {key}")
        elif op == "mix":
            check(track["volume_db"] == action["volume_db"] and
                  math.isclose(track["pan"], action["pan"], abs_tol=1e-6), name)
        elif op == "add_return":
            device = track["devices"][0]
            check(track["mix"]["role"] == "Return" and device["enabled"]
                  and device["type"] == "builtin." + action["effect"], name)
        elif op == "route":
            mix = track["mix"]
            sends = mix["sends"] if "sends" in mix else [
                dict(target=mix["send"], db=mix["send_db"], tap="PostFader")]
            check(sends == [dict(target=parts[s["to"]]["id"], db=s["db"], tap="PostFader")
                            for s in action["sends"]], f"{name}: sends")


def check_answer(original, edited):
    # Reconstruct the expected result from the reopened source, including
    # clip metadata. Only eight attacks in the new clip should change.
    source = tracks(original)["Lead"]["clips"][2]
    expected = copy.deepcopy(source)
    altered = 0
    for note in expected["midi"]["notes"]:
        if note["start"] < BAR:
            note["key"] -= 12
            note["velocity"] -= 12
            altered += 1
    after = tracks(edited)
    answer = after["Lead"]["clips"][-1]
    check(altered == 8 and answer["name"] == "Lead Answer" and answer["start_ticks"] == 32 * BAR
          and answer["end_ticks"] == 40 * BAR and answer["midi"] == expected["midi"], "Lead Answer")
    check(answer["id"] not in {c["id"] for t in original["tracks"] for c in t["clips"]}
          and edited["media_count"] == 25 and answer["media"] not in {m["id"] for m in original["media"]}
          and [m for m in edited["media"] if m["id"] != answer["media"]] == original["media"],
          "Expected a fresh answer backing")
    # Inspect also updates the per-track overview when a clip is appended.
    before = tracks(original)
    before["Lead"] = dict(before["Lead"], clips=before["Lead"]["clips"] + [answer],
                          overview=dict(before["Lead"]["overview"], end_ticks=40 * BAR,
                                        clip_count=7, midi_clips=7))
    check(after == before and edited["overview"]["note_count"] == 977 and edited["overview"]["bars"] == 40,
          "Variation changed an original clip, patch or mix setting")


def measure(path):
    # The CLI writes float32 RIFF. Walk chunks instead of assuming a 44-byte
    # header or requiring Python wave support for extensible float files.
    with path.open("rb") as wav:
        header = wav.read(12)
        check(header[:4] == b"RIFF" and header[8:] == b"WAVE", "Expected RIFF/WAVE")
        fmt = None
        while True:
            tag, size = struct.unpack("<4sI", wav.read(8))
            if tag == b"data":
                break
            if tag == b"fmt ":
                fmt = wav.read(size)
            else:
                wav.seek(size, 1)
            wav.seek(size % 2, 1)
        code, channels, rate, _, stride, bits = struct.unpack_from("<HHIIHH", fmt)
        if code == 65534:
            code = struct.unpack_from("<I", fmt, 24)[0]
        check((code, channels, rate, stride, bits) == (3, 2, 48000, 8, 32)
              and size == 2_972_903 * 8, "Expected 32 bars of stereo 48 kHz float audio")
        start = 0
        for name, bar in zip(SECTIONS, EDGES[1:]):
            end = round(bar * 240 * rate / 124)
            count = (end - start) * 2
            data = wav.read(count * 4)
            check(len(data) == count * 4, "Truncated render")
            peak = energy = 0.0
            for (sample,) in struct.iter_unpack("<f", data):
                energy += sample * sample
                peak = max(peak, abs(sample))
            rms = math.sqrt(energy / count)
            check(0.0001 < rms <= peak < 1, f"{name}: silent, nonfinite or clipping")
            print(f"{name:10} {start / rate:6.3f}s  peak {peak:.6f}  RMS {rms:.6f}")
            start = end


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new directory for projects and media")
    parser.add_argument("--render", action="store_true", help="render and measure the 32-bar master")
    args = parser.parse_args()
    cli = os.environ.get("RIZZDAW_CLI", "rizzdaw-cli")
    out = args.output.resolve()
    out.mkdir()

    def call(*command, payload=None):
        return json.loads(subprocess.check_output([cli, *command], input=payload))

    def stage(source, name, edits):
        path, state = source
        target = out / (name + ".rizz")
        payload = json.dumps(dict(version=1, revision=state["revision"], actions=edits)).encode()
        call("plan", path, "-", payload=payload)
        saved = call("apply", path, "-", target, payload=payload)
        reopened = call("inspect", target)
        check(reopened["revision"] == saved["revision"] and reopened["tracks"] == saved["state"]["tracks"]
              and not reopened["warnings"], f"{name}: reopen mismatch or warnings: {reopened['warnings']}")
        print(f"{name}: {reopened['clip_count']} clips")
        return target, reopened

    blank = out / "Blank.rizz"
    seed = call("blank", blank)
    # Each backing batch stays below the CLI's 64 MiB per-recipe cap.
    start = stage((blank, seed), "Foundation", actions(
        "fw157-foundation-sectional-recipe", "fw158-lead-section-clips-recipe",
        "fw158-pad-section-clips-recipe"))
    notes = actions("fw158-160-sectional-notes-recipe")
    score = stage(start, "Sections", actions(
        "fw159-bass-section-clips-recipe", "fw159-drums-section-clips-recipe") + notes)
    expected = {a["clip"]: a["notes"] for a in notes}
    check_sections(score[1], expected)
    revision = actions("fw161-second-chorus-only-recipe")
    reprise = stage(score, "Reprise", revision)
    before = {c["id"]: c for t in score[1]["tracks"] for c in t["clips"]}
    changed = [c["name"] for t in reprise[1]["tracks"] for c in t["clips"] if c != before[c["id"]]]
    check(changed == ["Lead Chorus B"], f"FW161 changed {changed}")
    expected["Lead Chorus B"] = revision[0]["notes"]
    finish = actions("fw162-163-signed-matrix-patches-recipe", "fw162-163-matrix-depth-automation-recipe",
                     "fw150-automation-recipe", "fw151-mix-fx-recipe")
    master = stage(reprise, "Northbound Static", finish)
    check_sections(master[1], expected)
    check_mix(master[1], finish)
    subprocess.run([cli, "validate", master[0]], check=True)
    answer = stage(master, "Answer", actions("lead-answer"))
    check_answer(master[1], answer[1])
    print("Verified 945 original sectional notes and an independent 32-note answer.")
    if args.render:
        wav = out / "Northbound Static.wav"
        subprocess.run([cli, "render", master[0], wav, "--rate", "48000", "--range", "32"], check=True)
        measure(wav)


if __name__ == "__main__":
    main()
