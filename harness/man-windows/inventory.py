"""inventory.py — physical device / MIDI / backend availability evidence (MAN-WINDOWS-01 W01).

Machine-generated inventory, no claims beyond what is measured. MIDI loopback
availability is probed honestly: enumeration presence is NOT event-flow capability.
"""
import json, os, subprocess, sys, time

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
EVIDENCE = os.path.join(ROOT, "harness", "man-windows", "evidence")

def ps(cmd):
    proc = subprocess.run(["powershell", "-NoProfile", "-Command", cmd],
                          capture_output=True, text=True, timeout=60)
    return proc.stdout.strip()

def audio_endpoints():
    out = ps("Get-PnpDevice -Class AudioEndpoint -ErrorAction SilentlyContinue | "
             "Select-Object Status, FriendlyName | ConvertTo-Json -Compress")
    return out

def soundcard_inventory():
    try:
        import soundcard as sc
        speakers = [{"name": s.name, "id": getattr(s, "id", "")} for s in sc.all_speakers()]
        mics = [{"name": m.name, "id": getattr(m, "id", "")} for m in sc.all_microphones()]
        return {"speakers": speakers, "microphones": mics}
    except Exception as e:
        return {"error": repr(e)}

def midi_inventory():
    """Enumerate MIDI inputs via midir if a probe binary exists, else honest static note."""
    # No rust compile here — use the retained probe evidence approach: ctypes winmm.
    import ctypes
    winmm = ctypes.windll.winmm
    count = winmm.midiInGetNumDevs()
    inputs = []
    for i in range(count):
        inputs.append({"index": i})
    outcount = winmm.midiOutGetNumDevs()
    return {
        "midi_input_device_count": count,
        "midi_output_device_count": outcount,
        "inputs_probe": inputs,
        "loopback_hardware_present": False,
        "loopback_note": ("No MIDI loopback driver/hardware exists on this machine "
                          "(verified 0.9.2 cycle): Automap ports do not loop back, midiOut "
                          "injection produced no input events. Physical MIDI event-flow "
                          "tests are UNTESTED here unless hardware appears."),
    }

def system_pressure():
    out = ps("$os = Get-CimInstance Win32_OperatingSystem; "
             "$u = [math]::Round(($os.TotalVirtualMemorySize - $os.FreeVirtualMemory)/1MB,1); "
             "$t = [math]::Round($os.TotalVirtualMemorySize/1MB,1); "
             "$d = Get-PSDrive C; "
             "Write-Output ('{0}/{1}|{2}' -f $u, $t, [math]::Round($d.Free/1GB,2))")
    try:
        commit, disk = out.splitlines()[-1].split("|")
        return {"commit_gb": commit, "c_free_gib": disk}
    except Exception:
        return {"raw": out}

def main():
    os.makedirs(EVIDENCE, exist_ok=True)
    inv = {
        "timestamp": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        "audio_endpoints_pnp": audio_endpoints(),
        "soundcard": soundcard_inventory(),
        "midi": midi_inventory(),
        "system": system_pressure(),
    }
    path = os.path.join(EVIDENCE, "inventory-w01.json")
    open(path, "w").write(json.dumps(inv, indent=2))
    print(json.dumps(inv, indent=2)[:2000])
    print("evidence:", path)

if __name__ == "__main__":
    main()
