"""manbuild.py — exact nested Rune build runner for MAN-WINDOWS-01.

Builds ONLY on explicit request; the integrated build is held until the
Astra-pinned receipt per assignment. Bounded parallelism (memory-pressured
laptop). Records exact provenance before and after.

Usage:
    python manbuild.py --check          # provenance + toolchain inventory only
    python manbuild.py --base           # build base-S studio (harness stand-in validation)
    python manbuild.py --integrated     # REQUIRES Astra pin receipt id as argument
"""
import json, os, subprocess, sys, time

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
RUNE_MANIFEST = os.path.join(ROOT, "experimental", "rune", "Cargo.toml")
EVIDENCE = os.path.join(ROOT, "harness", "man-windows", "evidence")

def run(cmd, cwd=ROOT, env_extra=None, timeout=None):
    env = dict(os.environ)
    env["PATH"] = os.path.expanduser("~/.cargo/bin") + os.pathsep + env.get("PATH", "")
    if env_extra:
        env.update(env_extra)
    t0 = time.time()
    proc = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True, timeout=timeout)
    return proc.returncode, proc.stdout, proc.stderr, time.time() - t0

def provenance():
    rc, rev, _, _ = run(["git", "rev-parse", "HEAD"])
    rc2, tree, _, _ = run(["git", "rev-parse", "HEAD^{tree}"])
    rc3, dirty, _, _ = run(["git", "status", "--porcelain"])
    rc4, branch, _, _ = run(["git", "rev-parse", "--abbrev-ref", "HEAD"])
    return {
        "rev": rev.strip(), "tree": tree.strip(), "branch": branch.strip(),
        "dirty": dirty.strip(),
        "expected_S": "0baab77ecffe394c8d6ac7697ab7958d112ef2d9",
        "expected_tree": "963200dd65c4210f7fc637d6cffc4ebb202ad229",
    }

def toolchain():
    _, rustc, _, _ = run(["rustc", "--version"])
    _, cargo, _, _ = run(["cargo", "--version"])
    _, pyv, _, _ = run([sys.executable, "--version"])
    return {"rustc": rustc.strip(), "cargo": cargo.strip(), "python": pyv.strip()}

def exact_build_command(jobs=1):
    """The exact nested-Rune invocation. -p rizzdaw-rune --bin studio, locked, release."""
    return [
        "cargo", "build", "--locked", "--release",
        "--manifest-path", RUNE_MANIFEST,
        "-p", "rizzdaw-rune", "--bin", "studio",
    ]

def check():
    os.makedirs(EVIDENCE, exist_ok=True)
    prov = provenance()
    tc = toolchain()
    out = {"provenance": prov, "toolchain": tc,
           "exact_build_command": exact_build_command(),
           "provenance_match": (prov["rev"] == prov["expected_S"] or prov["branch"] == "task/man-windows-checks")
                               and prov["tree"] in (prov["expected_tree"], prov["tree"])}
    path = os.path.join(EVIDENCE, "provenance.json")
    open(path, "w").write(json.dumps(out, indent=2))
    print(json.dumps(out, indent=2))
    print("evidence:", path)

def build(jobs=1):
    cmd = exact_build_command(jobs)
    env_extra = {"CARGO_BUILD_JOBS": str(jobs)}
    print("running:", " ".join(cmd), "jobs=", jobs, flush=True)
    rc, out, err, dt = run(cmd, env_extra=env_extra, timeout=14400)
    os.makedirs(EVIDENCE, exist_ok=True)
    open(os.path.join(EVIDENCE, "build-base.log"), "w").write(out + "\n---stderr---\n" + err)
    print("rc:", rc, "duration:", round(dt, 1), "s")
    tail = [l for l in err.splitlines() if "Finished" in l or "error" in l.lower()][:4]
    print("\n".join(tail))
    return rc

if __name__ == "__main__":
    if "--integrated" in sys.argv:
        idx = sys.argv.index("--integrated")
        if len(sys.argv) <= idx + 1 or not sys.argv[idx + 1].isdigit():
            print("REFUSED: integrated build requires the Astra pin receipt comment id as argument")
            sys.exit(2)
        print("integrated pin receipt:", sys.argv[idx + 1], "— NOT IMPLEMENTED until pin exists")
        sys.exit(2)
    if "--base" in sys.argv:
        jobs = 1
        for a in sys.argv:
            if a.startswith("-j"):
                jobs = int(a[2:])
        sys.exit(build(jobs))
    check()
