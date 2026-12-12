"""Linux-only idle/startup proxy while the GUI app is unavailable."""

import os
from pathlib import Path
import select
import subprocess
import sys
import time


def cpu_ticks(pid):
    # comm can contain spaces and parentheses. Fields 14 and 15 count all
    # threads' user and kernel time, excluding children.
    fields = Path(f"/proc/{pid}/stat").read_text().rsplit(") ", 1)[1].split()
    return int(fields[11]) + int(fields[12])


def probe(binary):
    hz = os.sysconf("SC_CLK_TCK")
    cpus = os.sysconf("SC_NPROCESSORS_ONLN")
    start = time.perf_counter()
    with subprocess.Popen([binary, "shell"], stdout=subprocess.PIPE) as app:
        try:
            readable, _, _ = select.select([app.stdout], [], [], 60)
            if not readable or app.stdout.readline().strip() != b"SHELL_READY":
                raise RuntimeError("no shell readiness marker")
            ready = time.perf_counter() - start
            time.sleep(5)
            begin = time.perf_counter()
            ticks = cpu_ticks(app.pid)
            time.sleep(10)
            cpu = (cpu_ticks(app.pid) - ticks) / hz
            elapsed = time.perf_counter() - begin
            if app.poll() is not None:
                raise RuntimeError("shell exited during measurement")
            output, _ = app.communicate(timeout=15)
            if app.returncode != 0:
                raise RuntimeError(f"shell failed: {app.returncode}")
        finally:
            if app.poll() is None:
                app.kill()
    print(f"R-PERF-05 shell_ready_s={ready:.6f}")
    print(f"R-PERF-03 shell idle_s={elapsed:.6f} cpu_s={cpu:.3f} hz={hz} cpus={cpus} "
          f"total_cpu_pct={cpu * 100 / elapsed / cpus:.4f} {output.decode().strip()}")


if __name__ == "__main__":
    probe(sys.argv[1])
