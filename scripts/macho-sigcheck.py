#!/usr/bin/env python3
"""Check the embedded code signatures of a macOS .app on any OS.

For each Mach-O: signature present, ad-hoc or not, hardened-runtime flag,
Team ID, and whether the code-page hashes still match the file (they don't if
the file was changed after signing, e.g. by install_name_tool).

    python3 scripts/macho-sigcheck.py "Panorama Studio.app" [--strict]

--strict exits 1 when any file is unsigned, has stale page hashes, or is
ad-hoc signed with the hardened runtime (library validation then refuses
every bundled dylib: the v0.1-v0.3.1 Mac start-up crash).
"""
import hashlib
import os
import struct
import sys

LC_CODE_SIGNATURE = 0x1D
CSMAGIC_EMBEDDED = 0xFADE0CC0
CSMAGIC_CODEDIRECTORY = 0xFADE0C02
CS_ADHOC = 0x2
CS_RUNTIME = 0x10000
HASHES = {1: hashlib.sha1, 2: hashlib.sha256}


def slices(data):
    magic = struct.unpack_from(">I", data, 0)[0]
    if magic == 0xCAFEBABE:
        n = struct.unpack_from(">I", data, 4)[0]
        for i in range(n):
            _, _, off, size, _ = struct.unpack_from(">iiIII", data, 8 + 20 * i)
            yield data[off : off + size]
    elif struct.unpack_from("<I", data, 0)[0] == 0xFEEDFACF:
        yield data


def check(sl):
    ncmds = struct.unpack_from("<I", sl, 16)[0]
    off = 32
    sig = None
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<II", sl, off)
        if cmd == LC_CODE_SIGNATURE:
            sig = struct.unpack_from("<II", sl, off + 8)
        off += size
    if not sig:
        return "UNSIGNED"
    dataoff, datasize = sig
    blob = sl[dataoff : dataoff + datasize]
    if struct.unpack_from(">I", blob, 0)[0] != CSMAGIC_EMBEDDED:
        return "bad superblob"
    count = struct.unpack_from(">I", blob, 8)[0]
    best = None
    for i in range(count):
        _, boff = struct.unpack_from(">II", blob, 12 + 8 * i)
        if struct.unpack_from(">I", blob, boff)[0] == CSMAGIC_CODEDIRECTORY:
            cd = blob[boff:]
            htype = cd[37]
            if best is None or htype == 2:
                best = cd
    cd = best
    (_, _, version, flags, hash_off, ident_off, nspecial, ncode, code_limit) = struct.unpack_from(">IIIIIIIII", cd, 0)
    hsize, htype, _, page_shift = cd[36], cd[37], cd[38], cd[39]
    team = None
    if version >= 0x20200:
        team_off = struct.unpack_from(">I", cd, 48)[0]
        if team_off:
            team = cd[team_off : cd.index(b"\0", team_off)].decode()
    page = 1 << page_shift if page_shift else code_limit
    bad = 0
    h = HASHES.get(htype)
    for i in range(ncode):
        chunk = sl[i * page : min((i + 1) * page, code_limit)]
        want = cd[hash_off + i * hsize : hash_off + (i + 1) * hsize]
        if h and h(chunk).digest()[:hsize] != want:
            bad += 1
    kind = "adhoc" if flags & CS_ADHOC else "signed"
    rt = "runtime" if flags & CS_RUNTIME else "no-runtime"
    return f"{kind} {rt} team={team or '-'} pages_bad={bad}/{ncode}"


def main():
    app = sys.argv[1]
    strict = "--strict" in sys.argv
    bad = []
    for dp, _, files in os.walk(os.path.join(app, "Contents")):
        for fn in sorted(files):
            p = os.path.join(dp, fn)
            if os.path.islink(p):
                continue
            with open(p, "rb") as f:
                data = f.read()
            if len(data) < 32:
                continue
            for sl in slices(data):
                res = check(sl)
                print(f"{os.path.relpath(p, app):60s} {res}")
                if res == "UNSIGNED" or "bad superblob" in res or "pages_bad=0/" not in res or ("adhoc" in res and " runtime" in res):
                    bad.append(f"{os.path.relpath(p, app)}: {res}")
    print(f"{len(bad)} signature problem(s)")
    for b in bad:
        print("  " + b)
    if strict and bad:
        sys.exit(1)


if __name__ == "__main__":
    main()
