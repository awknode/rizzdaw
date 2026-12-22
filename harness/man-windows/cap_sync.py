"""cap_sync.py — Stereo Mix capture with start synchronization.

Writes a ready-file the instant recording actually starts, so the driver can
align its injection timeline to capture t=0. Usage:
    python cap_sync.py <out.wav> <seconds> <ready-flag-path>
"""
import sys
import os
import numpy as np
import wave
import soundcard as sc

mic = None
for m in sc.all_microphones():
    if "Stereo Mix" in m.name:
        mic = m
        break

sr = 48000
seconds = float(sys.argv[2])
ready = sys.argv[3] if len(sys.argv) > 3 else None

with mic.recorder(samplerate=sr) as rec:
    if ready:
        open(ready, "w").write("ready")
    data = rec.record(numframes=int(seconds * sr))
arr = np.asarray(data)
mono = np.mean(arr, axis=1) if arr.ndim > 1 else arr
mono = np.clip(mono, -1.0, 1.0)
pcm = (mono * 32767.0).astype(np.int16)
with wave.open(sys.argv[1], "wb") as w:
    w.setnchannels(1)
    w.setsampwidth(2)
    w.setframerate(sr)
    w.writeframes(pcm.tobytes())
print("captured")
