#!/usr/bin/env bash
# Builds the i82579 Linux test guest (the i219 model by device-id)'s initramfs: the shared static busybox and ./init.
# usage: make-initramfs.sh [OUT]   (default ~/anthem-work/net/i82579/work/linux-initramfs.cpio.gz)
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=${1:-$HOME/anthem-work/net/i82579/work/linux-initramfs.cpio.gz}
BB=${BUSYBOX:-$HOME/anthem-work/net/linux-test/busybox}
R=$(mktemp -d)
trap 'rm -rf "$R"' EXIT
mkdir -p "$R"/{bin,sbin,etc,proc,sys,dev,tmp,usr/bin,usr/sbin}
cp "$BB" "$R/bin/busybox"
for a in $("$R/bin/busybox" --list); do [ -e "$R/bin/$a" ] || ln -s busybox "$R/bin/$a"; done
cp "$HERE/init" "$R/init" && chmod +x "$R/init"
(cd "$R" && find . | cpio -o -H newc --quiet | gzip -1 > "$OUT")
echo "built $OUT"
