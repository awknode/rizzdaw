#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat >&2 <<'EOF'
Usage: reaper-smoke.sh /path/to/reaper /path/to/Forge.vst3 [output-dir]

Runs an optional third-party DAW smoke test with an official REAPER Linux
evaluation/installation. REAPER is not downloaded, distributed, or required by
the normal Forge test suite. The script copies the REAPER directory into the
output directory so validation uses an isolated portable configuration and never
modifies the supplied installation.
EOF
}

if [ "$#" -lt 2 ] || [ "$#" -gt 3 ]; then
  usage
  exit 2
fi

REAPER_INPUT=$1
BUNDLE_INPUT=$2
OUT_INPUT=${3:-reaper-smoke-out}

command -v xvfb-run >/dev/null || { echo "xvfb-run is required" >&2; exit 2; }
command -v python3 >/dev/null || { echo "python3 is required" >&2; exit 2; }
[ -x "$REAPER_INPUT" ] || { echo "REAPER binary is not executable: $REAPER_INPUT" >&2; exit 2; }
[ -d "$BUNDLE_INPUT" ] || { echo "Forge.vst3 bundle not found: $BUNDLE_INPUT" >&2; exit 2; }

SCRIPT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
LUA_SCRIPT=$SCRIPT_DIR/reaper-build-project.lua
OUTDIR=$(mkdir -p "$OUT_INPUT" && cd "$OUT_INPUT" && pwd)
RUNDIR=$OUTDIR/.forge-reaper-smoke
if [ -e "$RUNDIR" ] && [ ! -f "$RUNDIR/.forge-reaper-smoke-owned" ]; then
  echo "refusing to remove unowned workspace: $RUNDIR" >&2
  exit 2
fi
rm -rf "$RUNDIR"
mkdir -p "$RUNDIR"
touch "$RUNDIR/.forge-reaper-smoke-owned"
WORK=$RUNDIR/work
HOME_DIR=$WORK/home
RENDER_DIR=$RUNDIR/render
PROJECT_DIR=$RUNDIR/projects
LOG_DIR=$RUNDIR/logs

mkdir -p "$HOME_DIR/.vst3" "$RENDER_DIR" "$PROJECT_DIR" "$LOG_DIR"
cp -a "$BUNDLE_INPUT" "$HOME_DIR/.vst3/Forge.vst3"

REAPER_INPUT_ABS=$(readlink -f "$REAPER_INPUT")
REAPER_DIR=$(dirname "$REAPER_INPUT_ABS")
REAPER_BASE=$(basename "$REAPER_INPUT_ABS")
cp -a "$REAPER_DIR" "$WORK/reaper-portable"
REAPER_BIN=$WORK/reaper-portable/$REAPER_BASE
INI=$WORK/reaper-portable/reaper.ini
if [ ! -s "$INI" ]; then
  printf '[reaper]\nrenderclosewhendone=4\n' >"$INI"
fi

run_reaper() {
  local logname=$1
  shift
  timeout 60 xvfb-run -a env \
    HOME="$HOME_DIR" \
    XDG_CONFIG_HOME="$HOME_DIR/.config" \
    "$@" >"$LOG_DIR/$logname" 2>&1
}

build_project() {
  local name=$1
  local cutoff=$2
  local project=$PROJECT_DIR/$name.RPP
  local buildlog=$LOG_DIR/$name-build.lua.log
  rm -f "$buildlog" "$project"
  timeout 60 xvfb-run -a env \
    HOME="$HOME_DIR" \
    XDG_CONFIG_HOME="$HOME_DIR/.config" \
    FORGE_BUILD_LOG="$buildlog" \
    FORGE_PROJECT="$project" \
    FORGE_RENDER_DIR="$RENDER_DIR" \
    FORGE_RENDER_PATTERN="$name" \
    FORGE_CUTOFF="$cutoff" \
    "$REAPER_BIN" -nosplash -ignoreerrors -new "$LUA_SCRIPT" \
    >"$LOG_DIR/$name-build.stdout.log" 2>&1
  grep -q '^saved$' "$buildlog"
  grep -q '^fxname=VST3i: Forge (RizzDAW)' "$buildlog"
}

build_project default ''
build_project altered '0.9'

rm -f "$RENDER_DIR/default.wav" "$RENDER_DIR/altered.wav" "$RENDER_DIR/altered-first.wav"
run_reaper default-render.stdout.log "$REAPER_BIN" -nosplash -ignoreerrors -renderproject "$PROJECT_DIR/default.RPP"
run_reaper altered-render-1.stdout.log "$REAPER_BIN" -nosplash -ignoreerrors -renderproject "$PROJECT_DIR/altered.RPP"
cp "$RENDER_DIR/altered.wav" "$RENDER_DIR/altered-first.wav"
run_reaper altered-render-2.stdout.log "$REAPER_BIN" -nosplash -ignoreerrors -renderproject "$PROJECT_DIR/altered.RPP"

python3 - "$RUNDIR" <<'PY'
import base64
import hashlib
import json
import math
import re
import sys
import wave
from pathlib import Path

outdir = Path(sys.argv[1])
render = outdir / 'render'
projects = outdir / 'projects'


def pcm(path):
    with wave.open(str(path), 'rb') as wav:
        params = wav.getparams()
        data = wav.readframes(wav.getnframes())
    return params, data


def pcm24_stats(data):
    peak = 0
    nonzero = 0
    total = 0
    for i in range(0, len(data), 3):
        value = data[i] | (data[i + 1] << 8) | (data[i + 2] << 16)
        if value & 0x800000:
            value -= 1 << 24
        total += 1
        nonzero += bool(value)
        peak = max(peak, abs(value))
    return {
        'peak24': peak,
        'peak_fs': peak / float(1 << 23),
        'peak_dbfs': 20.0 * math.log10(max(peak, 1) / float(1 << 23)),
        'nonzero_fraction': nonzero / total if total else 0.0,
    }


def state_summary(path):
    with open(path, newline='') as handle:
        lines = handle.read().splitlines()
    in_vst = False
    chunks = []
    for line in lines:
        if '<VST "VST3i: Forge' in line:
            in_vst = True
            continue
        if in_vst:
            token = line.strip()
            if line.startswith('        ') and re.fullmatch(r'[A-Za-z0-9+/=]+', token):
                chunks.append(token)
            elif chunks:
                break
    raw = b''.join(base64.b64decode(chunk) for chunk in chunks)
    text = raw.decode('utf-8', 'ignore')
    params_match = re.search(r'"params"\s*:\s*\[([^\]]*)\]', text)
    params = []
    if params_match:
        params = [float(value) for value in params_match.group(1).split(',')[:7]]
    return {
        'state_byte_len': len(raw),
        'state_sha256': hashlib.sha256(raw).hexdigest(),
        'first_param': params[0] if params else None,
        'stable_scalar_values': params,
        'contains_recipe_identity': '"recipes"' in text and '"name":"Basic"' in text and '"revision":1' in text,
    }

try:
    default_params, default_pcm = pcm(render / 'default.wav')
    altered_params, altered_pcm = pcm(render / 'altered.wav')
    repeat_params, repeat_pcm = pcm(render / 'altered-first.wav')
except Exception as exc:
    print(f'missing or invalid render output: {exc}', file=sys.stderr)
    sys.exit(1)

expected = (2, 3, 48000, 96000)
actual = tuple(default_params[:4])
if actual != expected or tuple(altered_params[:4]) != expected or tuple(repeat_params[:4]) != expected:
    print(f'unexpected WAV shape: {actual}, expected {expected}', file=sys.stderr)
    sys.exit(1)

def_state = state_summary(projects / 'default.RPP')
alt_state = state_summary(projects / 'altered.RPP')
diff_count = sum(a != b for a, b in zip(altered_pcm, repeat_pcm))
changed_pcm_bytes = sum(a != b for a, b in zip(default_pcm, altered_pcm))
expected_scalars = [0.9, 0.75, 0.62, 0.58, 0.77, 0.66, 0.44]
recalled_scalars = alt_state['stable_scalar_values']
stable_scalar_recall = len(recalled_scalars) == len(expected_scalars) and all(
    abs(actual - expected) < 0.000001
    for actual, expected in zip(recalled_scalars, expected_scalars)
)

checks = {
    'default_nonzero': pcm24_stats(default_pcm)['nonzero_fraction'] > 0.05 and pcm24_stats(default_pcm)['peak_fs'] > 0.001,
    'altered_nonzero': pcm24_stats(altered_pcm)['nonzero_fraction'] > 0.05 and pcm24_stats(altered_pcm)['peak_fs'] > 0.001,
    'repeat_pcm_identical': altered_pcm == repeat_pcm and diff_count == 0,
    'restored_states_differ_in_render': default_pcm != altered_pcm and changed_pcm_bytes > 1000,
    'default_state_param': def_state['first_param'] is not None and abs(def_state['first_param'] - 0.534) < 0.0001,
    'altered_state_param': alt_state['first_param'] is not None and abs(alt_state['first_param'] - 0.8999999761581421) < 0.0001,
    'recipe_identity_serialized': def_state['contains_recipe_identity'] and alt_state['contains_recipe_identity'],
    'stable_scalar_recall': stable_scalar_recall,
}

result = {
    'status': 'passed' if all(checks.values()) else 'failed',
    'host': 'REAPER Linux evaluation/installation, external unmodified executable',
    'workflow': 'instantiate VST3i, save/reopen projects, restore serialized state, offline-render MIDI note',
    'checks': checks,
    'default': {
        'pcm_sha256': hashlib.sha256(default_pcm).hexdigest(),
        **pcm24_stats(default_pcm),
        'project_state': def_state,
    },
    'altered': {
        'pcm_sha256': hashlib.sha256(altered_pcm).hexdigest(),
        **pcm24_stats(altered_pcm),
        'project_state': alt_state,
    },
    'repeat': {
        'pcm_sha256': hashlib.sha256(repeat_pcm).hexdigest(),
        'pcm_byte_differences_vs_altered': diff_count,
    },
    'default_vs_altered_pcm_byte_differences': changed_pcm_bytes,
    'files': {
        'default_project': str(projects / 'default.RPP'),
        'altered_project': str(projects / 'altered.RPP'),
        'default_render': str(render / 'default.wav'),
        'altered_render': str(render / 'altered.wav'),
    },
}

report = outdir / 'reaper-smoke.json'
report.write_text(json.dumps(result, indent=2) + '\n')
print(json.dumps(result, indent=2))
if result['status'] != 'passed':
    sys.exit(1)
PY

cp "$RUNDIR/reaper-smoke.json" "$OUTDIR/reaper-smoke.json"
echo "REAPER smoke passed: $OUTDIR/reaper-smoke.json"
