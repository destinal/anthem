#!/usr/bin/env bash
# Builds the RTL8126 model's Linux test guest: static busybox and guest/init. With FW=1 it also carries
# rtl_nic/rtl8126a-2.fw and -3.fw from this computer's linux-firmware (r8169 asks for it; it works without it).
# usage: guest/make-initramfs.sh [OUT]     default OUT: ~/anthem-work/net/rtl8126/linux-work/initramfs[-fw].cpio.gz
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
NET=${NET:-$HOME/anthem-work/net}
WORK=$NET/rtl8126/linux-work
FW=${FW:-0}
SUF=; [ "$FW" = 1 ] && SUF=-fw
OUT=${1:-$WORK/initramfs$SUF.cpio.gz}
R=$(mktemp -d)
trap 'rm -rf "$R"' EXIT
mkdir -p "$R"/{bin,sbin,etc,proc,sys,dev,tmp,root,lib/firmware/rtl_nic,usr/bin,usr/sbin,var/run}
cp "$NET/linux-test/busybox" "$R/bin/busybox"
for a in $("$R/bin/busybox" --list); do [ -e "$R/bin/$a" ] || ln -s busybox "$R/bin/$a"; done
if [ "$FW" = 1 ]; then
    # 0x649 (MAC_R26_1) asks for rtl8126a-2.fw, 0x64a (MAC_R26_2) for rtl8126a-3.fw
    for n in rtl8126a-2.fw rtl8126a-3.fw; do
        f=/usr/lib/firmware/rtl_nic/$n
        if [ -f "$f.zst" ]; then zstd -q -d -f "$f.zst" -o "$R/lib/firmware/rtl_nic/$n"
        elif [ -f "$f" ]; then cp "$f" "$R/lib/firmware/rtl_nic/"
        else echo "no $f(.zst): install linux-firmware-realtek" >&2; exit 1; fi
    done
fi
cp "$HERE/init" "$R/init" && chmod +x "$R/init"
mkdir -p "$(dirname "$OUT")"
(cd "$R" && find . | cpio -o -H newc --quiet | gzip -1 > "$OUT")
echo "built $OUT"
