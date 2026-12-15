#!/usr/bin/env bash
# Builds the rtl8168 test guest's initramfs: static busybox and guest/init.
# usage: make-initramfs.sh [--fw]   (--fw also adds rtl_nic/rtl8168f-1.fw from this machine's linux-firmware)
# Result: $RTL_WORK/initramfs.cpio.gz (default RTL_WORK=~/anthem-work/net/rtl8111/linux-guest)
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
WORK=${RTL_WORK:-$HOME/anthem-work/net/rtl8111/linux-guest}
BUSYBOX=${BUSYBOX:-$HOME/anthem-work/net/linux-test/busybox}
R=$WORK/initramfs
OUT=$WORK/initramfs.cpio.gz
rm -rf "$R" && mkdir -p "$R"/{bin,sbin,etc,proc,sys,dev,tmp,root,lib/firmware/rtl_nic,usr/bin,usr/sbin,var/run}
cp "$BUSYBOX" "$R/bin/busybox"
for a in $("$R/bin/busybox" --list); do [ -e "$R/bin/$a" ] || ln -s busybox "$R/bin/$a"; done
if [ "${1:-}" = --fw ]; then
    FW=/usr/lib/firmware/rtl_nic/rtl8168f-1.fw
    if [ -f "$FW.zst" ]; then zstd -q -d -f "$FW.zst" -o "$R/lib/firmware/rtl_nic/rtl8168f-1.fw"
    elif [ -f "$FW" ]; then cp "$FW" "$R/lib/firmware/rtl_nic/"
    else echo "no $FW (install linux-firmware-realtek)" >&2; exit 1; fi
    OUT=$WORK/initramfs-fw.cpio.gz
fi
cp "$HERE/init" "$R/init" && chmod +x "$R/init"
(cd "$R" && find . | cpio -o -H newc --quiet | gzip -1 > "$OUT")
echo "built $OUT"
