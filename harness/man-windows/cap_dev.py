"""cap_dev.py — loopback capture on a NAMED device with start synchronization.
Usage: python cap_dev.py <out.wav> <seconds> <ready-flag> [device-substring]
Defaults to the ASUS HDMI loopback (current system default output).
"""
import sys
import numpy as np
import soundcard as sc

want = sys.argv[4] if len(sys.argv) > 4 else "ASUS VP28U"
mic = None
for m in sc.all_microphones(include_loopback=True):
    if want in m.name and m.isloopback:
        mic = m
        break
if mic is None:
    for m in sc.all_microphones(include_loopback=True):
        if want in m.name:
            mic = m
            break
if mic is None:
    raise SystemExit("no capture endpoint matching %r" % want)

sr = 48000
seconds = float(sys.argv[2])
ready = sys.argv[3] if len(sys.argv) > 3 else None

with mic.recorder(samplerate=sr) as rec:
    if ready:
        open(ready, "w").write("ready")
    data = rec.record(numframes=int(seconds * sr))
import wave
arr = np.asarray(data)
mono = np.mean(arr, axis=1) if arr.ndim > 1 else arr
mono = np.clip(mono, -1.0, 1.0)
pcm = (mono * 32767).astype(np.int16)
w = wave.open(sys.argv[1], "wb")
w.setnchannels(1)
w.setsampwidth(2)
w.setframerate(sr)
w.writeframes(pcm.tobytes())
w.close()
print("captured %d frames from %s" % (len(pcm), mic.name))
