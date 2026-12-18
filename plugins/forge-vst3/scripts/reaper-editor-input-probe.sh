#!/usr/bin/env bash
set -euo pipefail

: "${REAPER_BIN:?}"
: "${INPUT_EDITOR_SCRIPT:?}"
: "${LUA_LOG:?}"
: "${TARGET_LOG:?}"

rm -f "$LUA_LOG" "$TARGET_LOG" "$TARGET_LOG.tree" "$TARGET_LOG.stdout"
"$REAPER_BIN" -nosplash -ignoreerrors -new "$INPUT_EDITOR_SCRIPT" \
  >"$TARGET_LOG.stdout" 2>&1 &
pid=$!

ready=false
for _ in $(seq 1 240); do
  if [ -f "$LUA_LOG" ] && grep -q '^ready .*open=true' "$LUA_LOG"; then
    ready=true
    break
  fi
  sleep 0.05
done

if [ "$ready" = true ]; then
  ids=$(xdotool search --onlyvisible --name 'VST3i: Forge' 2>/dev/null || true)
  for id in $ids; do
    xwininfo -tree -id "$id" >"$TARGET_LOG.tree" 2>/dev/null || true
    if python3 - "$TARGET_LOG.tree" >"$TARGET_LOG" <<'PY'
import re
import sys
from pathlib import Path

candidates = []
pattern = re.compile(
    r'^(\s*)(0x[0-9a-fA-F]+)\s+.*?(\d+)x(\d+)\+(-?\d+)\+(-?\d+)\s+\+(-?\d+)\+(-?\d+)'
)
for line in Path(sys.argv[1]).read_text().splitlines():
    match = pattern.match(line)
    if not match:
        continue
    indent = len(match.group(1))
    window = match.group(2)
    width = int(match.group(3))
    height = int(match.group(4))
    abs_x = int(match.group(7))
    abs_y = int(match.group(8))
    if width <= 1 or height <= 1:
        continue
    candidates.append((indent, width * height, window, width, height, abs_x, abs_y))
if not candidates:
    raise SystemExit(1)
_, _, window, width, height, abs_x, abs_y = max(candidates)
target_x = abs_x + (width * 3) // 4
target_y = abs_y + height // 2
print(f'child_window={window}')
print(f'child_width={width}')
print(f'child_height={height}')
print(f'child_abs_x={abs_x}')
print(f'child_abs_y={abs_y}')
print(f'target_x={target_x}')
print(f'target_y={target_y}')
PY
    then
      break
    fi
    rm -f "$TARGET_LOG"
  done
fi

[ -f "$TARGET_LOG" ]
target_x=$(sed -n 's/^target_x=//p' "$TARGET_LOG")
target_y=$(sed -n 's/^target_y=//p' "$TARGET_LOG")
[ -n "$target_x" ]
[ -n "$target_y" ]

# The first physical button press gives the Plugin-owned child keyboard focus.
# Then deliver one physical wheel notch and one physical arrow key. The main
# REAPER window overlaps the left side of this floating editor in the Xvfb
# layout, so the target point is deliberately in the child's right half.
xdotool mousemove "$target_x" "$target_y"
xdotool click 1
sleep 0.2
xdotool click 4
xdotool key Up

for _ in $(seq 1 240); do
  if [ -f "$LUA_LOG" ] && grep -q '^done param2=' "$LUA_LOG"; then
    break
  fi
  sleep 0.05
done
kill "$pid" 2>/dev/null || true
wait "$pid" 2>/dev/null || true
grep -q '^done param2=' "$LUA_LOG"
