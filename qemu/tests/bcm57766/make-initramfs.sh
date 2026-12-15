#!/usr/bin/env bash
# Builds the bcm57766 test guest's initramfs: static busybox and guest/init.
# Result: $BGE_WORK/initramfs.cpio.gz (default BGE_WORK=~/anthem-work/net/bcm57766/linux-guest)
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
WORK=${BGE_WORK:-$HOME/anthem-work/net/bcm57766/linux-guest}
BUSYBOX=${BUSYBOX:-$HOME/anthem-work/net/linux-test/busybox}
R=$WORK/initramfs
OUT=$WORK/initramfs.cpio.gz
rm -rf "$R" && mkdir -p "$R"/{bin,sbin,etc,proc,sys,dev,tmp,root,usr/bin,usr/sbin,var/run}
cp "$BUSYBOX" "$R/bin/busybox"
for a in $("$R/bin/busybox" --list); do [ -e "$R/bin/$a" ] || ln -s busybox "$R/bin/$a"; done
cp "$HERE/init" "$R/init" && chmod +x "$R/init"
(cd "$R" && find . | cpio -o -H newc --quiet | gzip -1 > "$OUT")
echo "built $OUT"
