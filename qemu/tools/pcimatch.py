#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""pcimatch.py: which macOS kexts would take this machine's PCI devices.

usage: lspci -nn -vmm -D > devices.txt
       pcimatch.py devices.txt EXTENSIONS_DIR [EXTENSIONS_DIR ...]

EXTENSIONS_DIR is a folder of .kext bundles, for example the KDK's System/Library/Extensions and Anathema's own
built kexts. Only kexts whose executable has an x86_64 slice are counted (a kext with only arm64 code can never
load on a PC). Each device is matched the way IOKit matches an IOPCIDevice: IOPCIMatch (primary or subsystem id),
IOPCIPrimaryMatch, IOPCISecondaryMatch, IOPCIClassMatch (with &masks) and IONameMatch ("pciVVVV,DDDD"). Bridges
match IOPCIFamily's generic bridge driver; that is normal.
"""
import glob, os, plistlib, re, struct, sys

CPU_X86_64 = 0x01000007


def has_x86_64(macho):
    try:
        d = open(macho, "rb").read(4096)
    except OSError:
        return False
    magic = struct.unpack_from(">I", d)[0]
    if magic == 0xCAFEBABE:                               # fat: big-endian arch table
        n = struct.unpack_from(">I", d, 4)[0]
        return any(struct.unpack_from(">i", d, 8 + 20 * i)[0] == CPU_X86_64 for i in range(min(n, 16)))
    if magic in (0xFEEDFACF, 0xCFFAEDFE):
        return struct.unpack_from("<i", d, 4)[0] == CPU_X86_64
    return False


def devices(path):
    out, cur = [], {}
    for line in list(open(path)) + [""]:
        line = line.rstrip("\n")
        if not line:
            if cur:
                out.append(cur)
            cur = {}
            continue
        k, _, v = line.partition(":\t")
        cur[k] = v

    def hexid(s):
        m = re.search(r"\[([0-9a-f]{4})\]\s*$", s or "")
        return int(m.group(1), 16) if m else 0

    for d in out:
        d["ven"], d["dev"] = hexid(d.get("Vendor")), hexid(d.get("Device"))
        d["sven"], d["sdev"] = hexid(d.get("SVendor")), hexid(d.get("SDevice"))
        c = re.search(r"\[([0-9a-f]{4})\]", d.get("Class", ""))
        d["cc"] = ((int(c.group(1), 16) if c else 0) << 16) | (int(d.get("ProgIf", "0"), 16) << 8)  # 0xCCSSPP00
    return out


def words(v):
    out = []
    for w in str(v).split():
        a, _, b = w.partition("&")
        out.append((int(a, 16), int(b, 16) if b else 0xFFFFFFFF))
    return out


def hit(val, spec):
    return any((val & mask) == (want & mask) for want, mask in words(spec))


def personalities(roots):
    for r in roots:
        for p in glob.glob(os.path.join(r, "**", "Contents", "Info.plist"), recursive=True):
            try:
                pl = plistlib.load(open(p, "rb"))
            except Exception:
                continue
            exe = os.path.join(os.path.dirname(p), "MacOS", pl.get("CFBundleExecutable", ""))
            if not pl.get("CFBundleExecutable") or not has_x86_64(exe):
                continue
            kext = os.path.splitext(os.path.basename(os.path.dirname(os.path.dirname(p))))[0]
            for name, pers in (pl.get("IOKitPersonalities") or {}).items():
                if isinstance(pers, dict) and pers.get("IOProviderClass") == "IOPCIDevice":
                    yield kext, name, pers


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    devs = devices(sys.argv[1])
    pers = list(personalities(sys.argv[2:]))
    for d in devs:
        prim, sec = (d["dev"] << 16) | d["ven"], (d["sdev"] << 16) | d["sven"]
        names = {"pci%x,%x" % (d["ven"], d["dev"]), "pci%x,%x" % (d["sven"], d["sdev"])}
        hits = set()
        for kext, name, p in pers:
            keys = [k for k in ("IOPCIMatch", "IOPCIPrimaryMatch", "IOPCISecondaryMatch", "IOPCIClassMatch", "IONameMatch") if k in p]
            if not keys:
                continue
            ok = True
            if "IOPCIMatch" in p:
                ok &= hit(prim, p["IOPCIMatch"]) or hit(sec, p["IOPCIMatch"])
            if "IOPCIPrimaryMatch" in p:
                ok &= hit(prim, p["IOPCIPrimaryMatch"])
            if "IOPCISecondaryMatch" in p:
                ok &= hit(sec, p["IOPCISecondaryMatch"])
            if "IOPCIClassMatch" in p:
                ok &= hit(d["cc"], p["IOPCIClassMatch"])
            if "IONameMatch" in p:
                nm = p["IONameMatch"] if isinstance(p["IONameMatch"], list) else [p["IONameMatch"]]
                ok &= any(x.lower() in names for x in nm)
            if ok:
                hits.add("%s (%s)" % (kext, name))
        print("%s %04x:%04x %-50s -> %s" % (d.get("Slot", "?"), d["ven"], d["dev"], d.get("Device", "")[:50],
                                            ", ".join(sorted(hits)) or "no driver"))


if __name__ == "__main__":
    main()
