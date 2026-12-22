#!/usr/bin/env python3
"""Render two takes of the FW111 sketch in a fresh temporary folder."""
import filecmp
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

cli = os.environ.get("RIZZDAW_CLI", "rizzdaw-cli")
recipes = Path(__file__).resolve().parent
out = Path(tempfile.mkdtemp(prefix="agent-forge-"))
print(f"Session: {out}", flush=True)


def run(*args):
    result = subprocess.run([cli, *args], stdout=subprocess.PIPE)
    if result.returncode:
        print(f"{args[0]} failed ({result.returncode})", file=sys.stderr)
        sys.exit(result.returncode)
    return result.stdout


def take(source, recipe, name):
    project = out / (name + ".rizz")
    run("plan", source, recipes / recipe)
    run("apply", source, recipes / recipe, project)
    run("validate", project)
    song = json.loads(run("inspect", project))
    if song["warnings"]:
        sys.exit(f"{name}: {song['warnings']}")
    return project, {t["name"]: t for t in song["tracks"]}


def render(project):
    wav = project.with_suffix(".wav")
    run("render", project, wav, "--rate", "48000", "--range", "12")
    audio = json.loads(run("analyze", wav))
    peak = audio["sample_peak"]
    print(f"{wav.name}: {audio['frames']} frames, peak {peak:.6f}")
    if audio["frames"] != 1_152_000 or not 0 < peak < 1:
        sys.exit(f"{wav.name}: check duration, silence or clipping")
    return wav


blank = out / "Blank.rizz"
run("blank", blank)
sketch, tracks = take(blank, "sketch.json", "Sketch")
parts = [t for t in tracks.values() if "forge" in t]
counts = {t["name"]: len(t["clips"][0]["midi"]["notes"]) for t in parts}
returns = [t["name"] for t in tracks.values() if t["mix"]["role"] == "Return"]
if counts != {"Bass": 37, "Chords": 24, "Lead": 20} or returns != ["Verb"]:
    sys.exit(f"Unexpected score: {counts}, returns: {returns}")
print(f"Notes: {counts}, returns: {returns}")

dark, edited = take(sketch, "dark-bass.json", "Dark")
settings = tracks["Bass"]["forge"]["patch"]["set"]
settings.update(json.loads((recipes / "dark-bass.json").read_text())["actions"][0]["set"])
if edited != tracks:
    sys.exit("Unexpected changes outside the three bass controls")
if filecmp.cmp(render(sketch), render(dark), shallow=False):
    sys.exit("Bass edit produced identical renders")
restored, _ = take(dark, "restore-bass.json", "Restored")
if not filecmp.cmp(sketch, restored, shallow=False):
    sys.exit("Reversal did not restore the original project bytes")
print("Restored.rizz matches Sketch.rizz byte for byte.")
