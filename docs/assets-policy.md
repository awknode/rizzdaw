# Large assets

The limit is **2,000,000 bytes per Git blob**, including generated and binary
files. Run `python3 tools/check-assets.py --base origin/main` before pushing.
It scans HEAD, the staged tree and each incoming commit (including a file later
deleted). On a shallow clone fetch the base and its history first. The reviewed
baseline at `907ba411` has seven exceptions. Their path **and** blob ID are
pinned in `tools/large-assets.txt`; even replacing one at the same path needs
a new review. Document provenance, license, size and why a smaller fixture
won't suffice when asking the owner to approve an exception.

Proposed: keep editable scores, deterministic generators, small fixtures and
checksums in Git. Publish generated packs, long recordings, MP3s and renders as
versioned release downloads with SHA-256 manifests, license and build instructions.
Make downloads explicit; an offline checkout must still run core tests. Where
large originals actually need source revision history, budget storage/bandwidth
first, then track only the agreed paths via Git LFS before their first add.
Verify the LFS objects are retrievable in a fresh checkout and portable package.
Don't migrate old Git history. Keep the current website self-contained until
an approved asset pipeline can stage and verify its downloads.
