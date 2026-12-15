#!/usr/bin/env bash
# Builds the usb-ax88179 test guest's initramfs: static busybox and this folder's init.
# Result: $AX_WORK/initramfs.cpio.gz (default AX_WORK=~/anthem-work/net/ax88179/linux-guest)
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
WORK=${AX_WORK:-$HOME/anthem-work/net/ax88179/linux-guest}
BUSYBOX=${BUSYBOX:-$HOME/anthem-work/net/linux-test/busybox}
R=$WORK/initramfs
rm -rf "$R" && mkdir -p "$R"/{bin,sbin,etc,proc,sys,dev,tmp,root,usr/bin,usr/sbin,var/run}
cp "$BUSYBOX" "$R/bin/busybox"
for a in $("$R/bin/busybox" --list); do [ -e "$R/bin/$a" ] || ln -s busybox "$R/bin/$a"; done
cp "$HERE/init" "$R/init" && chmod +x "$R/init"
(cd "$R" && find . | cpio -o -H newc --quiet | gzip -1 > "$WORK/initramfs.cpio.gz")
echo "built $WORK/initramfs.cpio.gz"
