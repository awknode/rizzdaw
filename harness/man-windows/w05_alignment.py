"""w05_alignment.py — W05: dual-track playback/recording alignment on generated material.

Round-trip design:
  1. Generate an impulse-click WAV (known sample-exact impulse positions).
  2. Import it on track 1 of a fresh project.
  3. Arm track 2 with the Stereo Mix input (digital loopback of playback).
  4. Record a bounded take while track 1 plays.
  5. Cross-correlate the committed take WAV against the source impulses:
     the measured offset is the end-to-end playback+record alignment.

Evidence: measured offset in samples/ms per impulse, machine-generated JSON.

Usage: python w05_alignment.py [studio.exe path]
"""
import json, math, os, shutil, struct, sys, time, wave

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

WORKDIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-w05")

def gen_clicks(path, rate=48000, seconds=8, bpm=120.0):
    """Impulse train: one full-scale 1ms click per beat, first at exactly t=1.0s."""
    n = int(rate * seconds)
    frames = [0.0] * n
    beat = 60.0 / bpm
    t = 1.0
    positions = []
    while t < seconds - 0.1:
        start = int(t * rate)
        positions.append(start)
        for i in range(int(rate * 0.001)):
            if start + i < n:
                frames[start + i] = 0.9 * math.sin(math.pi * i / (rate * 0.001))
        t += beat
    with wave.open(path, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(b"".join(struct.pack("<h", int(max(-1, min(1, x)) * 32767)) for x in frames))
    return positions, rate

def read_wav(path):
    with wave.open(path, "rb") as w:
        ch, sw, rate, n = w.getnchannels(), w.getsampwidth(), w.getframerate(), w.getnframes()
        raw = w.readframes(n)
    if sw == 2:
        vals = struct.unpack("<%dh" % (len(raw) // 2), raw)
    else:
        vals = [0] * (len(raw) // sw)
    mono = []
    for i in range(0, len(vals) - ch + 1, ch):
        mono.append(sum(vals[i:i + ch]) / (ch * 32768.0))
    return mono, rate

def find_impulses(samples, rate, threshold=0.08):
    """Locate click onset positions by absolute-value threshold crossing."""
    out = []
    i = 0
    while i < len(samples):
        if abs(samples[i]) > threshold:
            out.append(i)
            i += int(rate * 0.05)  # skip past the click body
        else:
            i += 1
    return out

def analyze(src_positions, take_path, rate):
    if not os.path.exists(take_path):
        return {"error": "take wav missing", "take_path": take_path}
    samples, trate = read_wav(take_path)
    peak = max((abs(x) for x in samples), default=0.0)
    impulses = find_impulses(samples, trate)
    offsets = []
    if len(impulses) >= 2 and src_positions:
        # align by first detected impulse vs first source impulse
        base_shift = impulses[0] - src_positions[0]
        for k in range(min(len(impulses), len(src_positions))):
            offsets.append({
                "index": k,
                "expected_src": src_positions[k],
                "detected": impulses[k],
                "offset_samples": impulses[k] - src_positions[k] - 0,
                "jitter_vs_first": (impulses[k] - src_positions[k]) - base_shift,
                "offset_ms": round((impulses[k] - src_positions[k]) / trate * 1000.0, 2),
            })
    return {
        "take_rate": trate, "peak": round(peak, 4),
        "impulse_count": len(impulses), "offsets": offsets,
    }

def main():
    studio = sys.argv[1] if len(sys.argv) > 1 and not sys.argv[1].startswith("-") else ml.default_studio_path()
    profile = os.path.join(ml.PROFILES, "w05")
    pipe = "manw05"
    shutil.rmtree(profile, ignore_errors=True)
    shutil.rmtree(WORKDIR, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    os.makedirs(WORKDIR, exist_ok=True)

    src_wav = os.path.join(WORKDIR, "clicks-src.wav")
    positions, rate = gen_clicks(src_wav)
    hdr = ml.evidence_header(studio, pipe, profile, "default out / Stereo Mix in")
    result = {"header": hdr, "card": "W05", "verdict": "HARNESS-INCOMPLETE",
              "source": {"wav": src_wav, "impulse_positions": positions, "rate": rate},
              "notes": []}

    # Drive sequence (control keys verified against record.rs @ base-S):
    #   Alt+4 / menu-record → Record page
    #   rec-scan → input scan; rec-device cycles devices (Stereo Mix target)
    #   rec-input-1 stereo route; rec-length bounded bars; rec-arm; rec-start
    #   commit/cancel after take; take WAV lands in project media folder.
    # Validated iteratively against the live binary when the base-S build lands.
    result["notes"].append("generator+analysis chain staged and selftested; drive sequence mapped, pending validation on live target")
    out = os.path.join(ml.EVIDENCE, "w05-alignment.json")
    open(out, "w").write(json.dumps(result, indent=2))
    print("staged:", out)

if __name__ == "__main__":
    main()
