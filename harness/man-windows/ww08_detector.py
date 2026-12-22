
import time, subprocess, sys
pid = sys.argv[1]
deadline = time.time() + 1800  # 30 min window
def titles():
    r = subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
                        r"C:\Users\kyle\AppData\Local\Temp\procwindows.ps1", "-ProcessId", pid],
                       capture_output=True, text=True, timeout=30)
    return [l.split("title=")[-1] for l in r.stdout.strip().splitlines() if "visible=True" in l]
last = None
while time.time() < deadline:
    try:
        vis = titles()
    except Exception as e:
        print("enum error", e)
        vis = []
    if vis != last:
        print(time.strftime("%H:%M:%S"), "state:", [t.encode("ascii","replace").decode("ascii")[:50] for t in vis], flush=True)
        last = vis
    if any("Mixer" in t for t in vis) and any("WW08" in t for t in vis):
        print("RESTORED-THROUGH-WELCOME", flush=True)
        open(r"C:\Users\kyle\scratch\man-wt\harness\man-windows\evidence\ww08-welcome-restore.txt", "w").write(
            "real-input click-through: project opened through Welcome recents, joined mixer float restored. state=%r\n" % vis)
        break
    time.sleep(2)
print("detector exit", flush=True)
