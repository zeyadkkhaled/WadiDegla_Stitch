#!/usr/bin/env python3
"""Inspect a macOS .app bundle without otool (works on any OS).

For every Mach-O file in the bundle (thin or universal) print its install
name, rpaths and the libraries it loads, then check that each dependency
resolves to a file *inside* the bundle (or to /usr/lib, /System). Exits 1 when
something would fail to load on a Mac without Homebrew.

    python3 scripts/macho-deps.py "Panorama Studio.app" [-v]
"""
import os
import struct
import sys

MH_MAGIC_64 = 0xFEEDFACF
FAT_MAGIC = 0xCAFEBABE
LC_LOAD_DYLIB = 0xC
LC_ID_DYLIB = 0xD
LC_LOAD_WEAK_DYLIB = 0x80000018
LC_REEXPORT_DYLIB = 0x8000001F
LC_LAZY_LOAD_DYLIB = 0x20
LC_LOAD_UPWARD_DYLIB = 0x80000023
LC_RPATH = 0x8000001C
LC_CODE_SIGNATURE = 0x1D
LOADS = {LC_LOAD_DYLIB, LC_LOAD_WEAK_DYLIB, LC_REEXPORT_DYLIB, LC_LAZY_LOAD_DYLIB, LC_LOAD_UPWARD_DYLIB}
CPU = {0x01000007: "x86_64", 0x0100000C: "arm64"}


def cstr(b, off):
    end = b.index(b"\0", off)
    return b[off:end].decode("utf-8", "replace")


def parse_thin(data, base=0):
    magic, cputype, _, _, ncmds, _, _, _ = struct.unpack_from("<IiiIIIII", data, base)
    if magic != MH_MAGIC_64:
        return None
    off = base + 32
    info = {"arch": CPU.get(cputype, hex(cputype)), "id": None, "rpaths": [], "loads": [], "signed": False}
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<II", data, off)
        if cmd in LOADS or cmd == LC_ID_DYLIB:
            name = cstr(data, off + struct.unpack_from("<I", data, off + 8)[0])
            if cmd == LC_ID_DYLIB:
                info["id"] = name
            else:
                info["loads"].append(name)
        elif cmd == LC_RPATH:
            info["rpaths"].append(cstr(data, off + struct.unpack_from("<I", data, off + 8)[0]))
        elif cmd == LC_CODE_SIGNATURE:
            info["signed"] = True
        off += size
    return info


def parse(path):
    with open(path, "rb") as f:
        data = f.read()
    if len(data) < 32:
        return []
    magic = struct.unpack_from(">I", data, 0)[0]
    if magic == FAT_MAGIC:
        n = struct.unpack_from(">I", data, 4)[0]
        out = []
        for i in range(n):
            _, _, off, _, _ = struct.unpack_from(">iiIII", data, 8 + 20 * i)
            t = parse_thin(data, off)
            if t:
                out.append(t)
        return out
    t = parse_thin(data)
    return [t] if t else []


def main():
    app = os.path.abspath(sys.argv[1])
    verbose = "-v" in sys.argv
    contents = os.path.join(app, "Contents")
    machos = {}
    for dp, _, files in os.walk(contents):
        for fn in files:
            p = os.path.join(dp, fn)
            if os.path.islink(p):
                continue
            try:
                infos = parse(p)
            except Exception:
                continue
            if infos:
                machos[p] = infos
    problems = []
    exe_dir = os.path.join(contents, "MacOS")
    for p, infos in sorted(machos.items()):
        rel = os.path.relpath(p, app)
        for info in infos:
            if verbose:
                print(f"\n{rel} [{info['arch']}] signed={info['signed']}")
                if info["id"]:
                    print(f"  id      {info['id']}")
                for r in info["rpaths"]:
                    print(f"  rpath   {r}")
            for dep in info["loads"]:
                ok, why = resolve(dep, p, exe_dir, info["rpaths"])
                if verbose:
                    print(f"  {'ok ' if ok else 'BAD'}     {dep}{'' if ok else '  <- ' + why}")
                if not ok:
                    problems.append(f"{rel} [{info['arch']}]: {dep} ({why})")
            if not info["signed"]:
                problems.append(f"{rel} [{info['arch']}]: no code signature (arm64 refuses unsigned code)")
    print(f"\n{len(machos)} Mach-O files checked, {len(problems)} problem(s)")
    for pr in problems:
        print("  " + pr)
    sys.exit(1 if problems else 0)


def resolve(dep, path, exe_dir, rpaths):
    """Does `dep` (as loaded from `path`) point to a file in the bundle / system?"""
    if dep.startswith("/usr/lib/") or dep.startswith("/System/"):
        return True, ""
    loader_dir = os.path.dirname(path)

    def sub(s):
        return s.replace("@executable_path", exe_dir).replace("@loader_path", loader_dir)

    if dep.startswith("@rpath/"):
        if not rpaths:
            return False, "@rpath but no LC_RPATH in this file"
        for r in rpaths:
            if r.startswith("/") and not r.startswith(("/usr/lib", "/System")):
                continue  # absolute rpaths outside the bundle don't count
            cand = os.path.normpath(os.path.join(sub(r), dep[len("@rpath/"):]))
            if os.path.exists(cand):
                return True, ""
        return False, f"not found via rpaths {rpaths}"
    if dep.startswith("@executable_path/") or dep.startswith("@loader_path/"):
        cand = os.path.normpath(sub(dep))
        return (True, "") if os.path.exists(cand) else (False, f"missing file {os.path.basename(cand)}")
    return False, "absolute path outside the bundle"


if __name__ == "__main__":
    main()
