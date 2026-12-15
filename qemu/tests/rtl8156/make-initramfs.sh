#!/usr/bin/env bash
# Builds the RTL8153/RTL8156 test guest's initramfs (copied from the RTL8153 agent) from the shared static busybox and this folder's init
# (same layout as the igc agent's guest).
# usage: make-initramfs.sh OUT.cpio.gz
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=${1:?usage: make-initramfs.sh OUT.cpio.gz}
BB=${BUSYBOX:-$HOME/anthem-work/net/linux-test/busybox}
R=$(mktemp -d)
trap 'rm -rf "$R"' EXIT
mkdir -p "$R"/{bin,sbin,etc,proc,sys,dev,tmp,root,usr/bin,usr/sbin,var/run}
cp "$BB" "$R/bin/busybox"
for a in $("$R/bin/busybox" --list); do [ -e "$R/bin/$a" ] || ln -s busybox "$R/bin/$a"; done
cp "$HERE/init" "$R/init" && chmod +x "$R/init"
(cd "$R" && find . | cpio -o -H newc --quiet | gzip -1 > "$OUT")
echo "built $OUT"
