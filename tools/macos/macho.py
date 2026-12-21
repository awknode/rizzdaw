"""Structural checks for our macOS release inputs, without invoking a loader."""

import hashlib
from pathlib import Path
import struct
import subprocess


CPUS = {(0x0100000C, 0): "arm64", (0x01000007, 3): "x86_64"}
TYPES = {2: "MH_EXECUTE", 6: "MH_DYLIB", 8: "MH_BUNDLE"}
VST3_SYMBOLS = {b"_GetPluginFactory", b"_bundleEntry", b"_bundleExit"}


def check_symbols(data, table, commands_end):
    if table is None:
        raise ValueError("missing Mach-O symbol table")
    offset, count, strings, size = table
    if not (commands_end <= offset <= offset + 16 * count <= strings <= strings + size <= len(data)):
        raise ValueError("invalid Mach-O symbol table range")
    missing = VST3_SYMBOLS.copy()
    for pos in range(offset, offset + 16 * count, 16):
        index, flags, section = struct.unpack_from("<IBB", data, pos)
        # Only external, defined N_SECT symbols, never private externs or imports.
        if flags != 0x0F or section == 0:
            continue
        end = data.find(b"\0", strings + index, strings + size)
        if end < 0:
            raise ValueError("invalid Mach-O string table index")
        missing.discard(data[strings + index:end])
    if missing:
        raise ValueError(f"missing Mach-O VST3 exports {sorted(missing)}")


def thin(data, plugin, expected=None):
    if len(data) < 32 or data[:4] != b"\xcf\xfa\xed\xfe":
        raise ValueError("expected little-endian 64-bit Mach-O")
    cpu, subtype, kind, count, size = struct.unpack_from("<5I", data, 4)
    arch = CPUS.get((cpu, subtype & 0xFFFFFF))
    if not arch or (expected and expected != (cpu, subtype)):
        raise ValueError("unsupported or inconsistent Mach-O architecture")
    if kind not in ((6, 8) if plugin else (2,)):
        raise ValueError(f"wrong Mach-O file type: {kind}")
    pos, end = 32, 32 + size
    table = None
    macos = False
    for _ in range(count):
        if end > len(data) or pos + 8 > end:
            raise ValueError("truncated Mach-O load commands")
        cmd, length = struct.unpack_from("<II", data, pos)
        if length < 8 or length % 8 or pos + length > end:
            raise ValueError("invalid Mach-O load command size")
        if cmd == 2:  # LC_SYMTAB
            if length != 24 or table is not None:
                raise ValueError("invalid Mach-O LC_SYMTAB")
            table = struct.unpack_from("<4I", data, pos + 8)
        elif cmd == 0x32:  # LC_BUILD_VERSION
            if length < 24 or struct.unpack_from("<I", data, pos + 8)[0] != 1:
                raise ValueError("expected macOS build platform")
            macos = True
        elif cmd == 0x24 and length == 16:  # LC_VERSION_MIN_MACOSX
            macos = True
        pos += length
    if pos != end or not macos:
        raise ValueError("invalid or missing macOS load commands")
    if plugin:
        check_symbols(data, table, end)
    return arch, TYPES[kind]


def inspect(path: Path, *, plugin: bool) -> dict:
    data = path.read_bytes()
    fat = {b"\xca\xfe\xba\xbe": ">5I", b"\xca\xfe\xba\xbf": ">IIQQII"}.get(data[:4])
    slices = []
    if fat:
        width = struct.calcsize(fat)
        end = 8 + 2 * width
        if len(data) < end or struct.unpack_from(">I", data, 4)[0] != 2:
            raise ValueError("expected two universal Mach-O slices")
        for pos in (8, 8 + width):
            cpu, subtype, offset, size, align, *reserved = struct.unpack_from(fat, data, pos)
            if (offset < end or offset + size > len(data) or align > 31
                    or offset % (1 << align) or any(reserved)):
                raise ValueError("invalid universal Mach-O slice range or alignment")
            slices.append((offset, offset + size, (cpu, subtype)))
        slices.sort()
        if slices[0][1] > slices[1][0]:
            raise ValueError("overlapping universal Mach-O slices")
    else:
        slices.append((0, len(data), None))

    hashes = {}
    types = set()
    for start, end, expected in slices:
        payload = data[start:end]
        arch, kind = thin(payload, plugin, expected)
        types.add(kind)
        hashes[arch] = hashlib.sha256(payload).hexdigest()
    if len(hashes) != len(slices) or len(types) != 1:
        raise ValueError("duplicate CPUs or inconsistent Mach-O file types")
    return {"architecture": "universal2" if fat else arch, "file_type": kind,
            "slice_sha256": dict(sorted(hashes.items()))}


def universal(arm64: Path, x86_64: Path, destination: Path, *, plugin: bool) -> dict:
    expected = {}
    for path, arch in ((arm64, "arm64"), (x86_64, "x86_64")):
        info = inspect(path, plugin=plugin)
        if info["architecture"] != arch:
            raise ValueError(f"expected thin {arch} input: {path}")
        expected.update(info["slice_sha256"])
    subprocess.run(["/usr/bin/lipo", "-create", arm64, x86_64, "-output", destination], check=True)
    result = inspect(destination, plugin=plugin)
    if result["slice_sha256"] != expected:
        raise ValueError("lipo did not preserve input slices")
    return result
