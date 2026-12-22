"""wa_pe.py — W-A fallback: inspect PE dependencies of retained candidate executables.

Static offline inspection: DLL import table per executable, machine-parsed.
No execution, no modification of the candidate.
"""
import json, os, struct, sys, time

CANDIDATE = r"C:\Users\kyle\scratch\rc1-final\Clean extraction"
EVIDENCE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "evidence")

def pe_imports(path):
    """Parse DLL import names from a PE32+ binary (import directory walk)."""
    data = open(path, "rb").read()
    if data[:2] != b"MZ":
        return {"error": "not PE"}
    peoff = struct.unpack_from("<I", data, 0x3C)[0]
    if data[peoff:peoff+4] != b"PE\0\0":
        return {"error": "bad PE sig"}
    nsec = struct.unpack_from("<H", data, peoff + 6)[0]
    optsize = struct.unpack_from("<H", data, peoff + 20)[0]
    optoff = peoff + 24
    magic = struct.unpack_from("<H", data, optoff)[0]
    if magic == 0x20B:
        ddoff = optoff + 112
    else:
        ddoff = optoff + 96
    # import directory = data directory entry 1
    imp_rva, imp_size = struct.unpack_from("<II", data, ddoff + 8)
    # sections
    secoff = optoff + optsize
    secs = []
    for i in range(nsec):
        base = secoff + i * 40
        name = data[base:base+8].split(b"\0")[0].decode(errors="replace")
        vsize, vaddr, rawsize, rawptr = struct.unpack_from("<IIII", data, base + 8)
        secs.append((name, vaddr, vsize, rawptr, rawsize))
    def rva2off(rva):
        for name, vaddr, vsize, rawptr, rawsize in secs:
            if vaddr <= rva < vaddr + max(vsize, rawsize):
                return rawptr + (rva - vaddr)
        return None
    dlls = []
    if imp_rva:
        off = rva2off(imp_rva)
        idx = 0
        while off is not None:
            ent = off + idx * 20
            if ent + 20 > len(data):
                break
            ilt, tstamp, fwd, name_rva, iat = struct.unpack_from("<IIIII", data, ent)
            if ilt == 0 and name_rva == 0:
                break
            noff = rva2off(name_rva)
            if noff is not None:
                end = data.index(b"\0", noff)
                dlls.append(data[noff:end].decode(errors="replace"))
            idx += 1
            if idx > 64:
                break
    machine = struct.unpack_from("<H", data, peoff + 4)[0]
    return {
        "machine": hex(machine),
        "pe32plus": magic == 0x20B,
        "imported_dlls": sorted(set(dlls)),
        "import_dll_count": len(set(dlls)),
    }

def main():
    os.makedirs(EVIDENCE, exist_ok=True)
    out = {"timestamp": time.strftime("%Y-%m-%dT%H:%M:%S%z"), "candidate": "retained RC1 extraction", "executables": {}}
    for exe in ("studio.exe", "rizzdaw.exe", "rizzdaw-cli.exe"):
        path = os.path.join(CANDIDATE, exe)
        out["executables"][exe] = pe_imports(path)
    # union of system dlls across all three
    alldlls = set()
    for exe, info in out["executables"].items():
        alldlls.update(info.get("imported_dlls", []))
    out["dll_union"] = sorted(alldlls)
    out["non_system32_note"] = "all imports expected to be Windows system DLLs; any other dependency would require bundling and notice"
    path = os.path.join(EVIDENCE, "wa-pe-imports.json")
    open(path, "w").write(json.dumps(out, indent=2))
    print(json.dumps(out, indent=2)[:1600])
    print("evidence:", path)

if __name__ == "__main__":
    main()
