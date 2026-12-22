"""Create a detached, disposable worktree with one extra spike benchmark bin."""

import argparse
from hashlib import sha256
from pathlib import Path
import subprocess


ROOT = Path(__file__).resolve().parents[2]
PIN = "68c49b0f0b27e2c546e30c23b6d909b02917623b"
BIN = Path("experimental/manifold-spike/src/bin")
BENCH = (BIN / "bench.rs").as_posix()
DIGEST = "9d821d89f18456c38b4a8db9988d4f502c045033434918e6242c562073370aab"


def source():
    return subprocess.check_output(["git", "show", f"{PIN}:{BENCH}"], cwd=ROOT)


def generate(bench):
    if sha256(bench).hexdigest() != DIGEST:
        raise ValueError("unexpected pinned bench.rs")
    text = bench.decode("utf-8")
    fixture = text[text.index("use std::collections"):text.index("fn summarize(")]
    # Preserve the upstream function verbatim despite its nonstandard formatting.
    fixture = fixture.replace("fn build_session(", "#[rustfmt::skip]\nfn build_session(")
    driver = Path(__file__).with_suffix(".rs").read_text(encoding="utf-8")
    return f"// Fixture from {PIN}:{BENCH}\n{fixture}{driver}"


def prepare(destination):
    if destination.exists() or destination.is_symlink():
        raise FileExistsError(destination)
    target = destination.resolve()
    if ROOT in target.parents:
        raise ValueError("choose a disposable path outside the source tree")
    body = generate(source())
    subprocess.run(["git", "worktree", "add", "--detach", str(target), PIN],
                   cwd=ROOT, check=True)
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=target)
    if head.decode().strip() != PIN:
        raise ValueError("wrong spike checkout")
    output = target / BIN / "spike_pair.rs"
    with output.open("x", encoding="utf-8", newline="\n") as file:
        file.write(body)
    return output


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="new disposable worktree")
    print(prepare(parser.parse_args().destination))
