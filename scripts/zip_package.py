"""Create a portable release ZIP: POSIX separators, sorted entries, fixed
timestamps. Compress-Archive on Windows writes 0x5C backslash entry names,
which are not portable relative paths outside Windows. Usage:

    python scripts/zip_package.py <payload-dir> <output.zip>

Byte-reproducible for identical payload trees on a given Python/zlib.
"""
import os
import sys
import zipfile

FIXED_DATE = (2026, 1, 1, 0, 0, 0)


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__)
        return 2
    payload, out = sys.argv[1], sys.argv[2]
    if not os.path.isdir(payload):
        print(f"error: payload dir missing: {payload}")
        return 2
    entries = []
    for root, dirs, files in os.walk(payload):
        dirs.sort()
        # Empty directories carry no files; emit explicit directory entries or
        # they vanish from the archive (some payload layouts depend on them).
        if not files and not dirs and root != payload:
            rel = os.path.relpath(root, payload).replace(os.sep, "/") + "/"
            entries.append((None, rel))
        for name in sorted(files):
            full = os.path.join(root, name)
            rel = os.path.relpath(full, payload).replace(os.sep, "/")
            entries.append((full, rel))
    if not entries:
        print("error: payload is empty")
        return 2
    if os.path.exists(out):
        os.remove(out)
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as zf:
        for full, rel in entries:
            info = zipfile.ZipInfo(rel, date_time=FIXED_DATE)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = (0o755 if full is None else 0o644) << 16
            if full is None:
                zf.writestr(info, b"")
            else:
                with open(full, "rb") as fh:
                    zf.writestr(info, fh.read())
    backslashes = 0
    with zipfile.ZipFile(out) as zf:
        names = zf.namelist()
        backslashes = sum(1 for n in names if "\\" in n)
    print(f"wrote {out}: {len(entries)} entries, {backslashes} backslash separators")
    return 1 if backslashes else 0


if __name__ == "__main__":
    sys.exit(main())
