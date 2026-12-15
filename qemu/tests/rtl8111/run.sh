#!/usr/bin/env bash
# Runs the rtl8168 Linux test: builds the initramfs, makes a 32 MiB blob, starts the host HTTP server, boots
# linux-test/bzImage with -device rtl8168 and prints the guest's "===" lines. QEMU's own stderr goes to qemu.err.
# usage: run.sh [full|probe] [--fw]
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
NET=$HOME/anthem-work/net
WORK=${RTL_WORK:-$NET/rtl8111/linux-guest}
QEMU=${QEMU:-$NET/rtl8111/qemu-build/qemu-system-x86_64}
TEST=${1:-full}; FW=${2:-}
PORT=${PORT:-18168}
mkdir -p "$WORK/www"
"$HERE/make-initramfs.sh" $FW >/dev/null
INITRD=$WORK/initramfs.cpio.gz; [ "$FW" = --fw ] && INITRD=$WORK/initramfs-fw.cpio.gz
[ -f "$WORK/www/blob" ] || head -c $((32*1024*1024)) /dev/urandom > "$WORK/www/blob"
MD5=$(md5sum "$WORK/www/blob" | cut -d' ' -f1)
python3 -I "$HERE/hostserver.py" $PORT "$WORK/www" 2>"$WORK/hostserver.log" &
SRV=$!
trap 'kill $SRV 2>/dev/null' EXIT
sleep 0.5
timeout 300 "$QEMU" -M q35 -accel kvm -cpu host -m 512 -smp 2 -kernel $NET/linux-test/bzImage -initrd "$INITRD" \
    -append "console=ttyS0 loglevel=6 test=$TEST port=$PORT md5=$MD5 ${APPEND:-}" -nographic -no-reboot \
    -netdev user,id=n0 -device rtl8168,netdev=n0 ${EXTRA:-} 2>"$WORK/qemu.err" | tee "$WORK/guest-$TEST.log" | grep -a "^===" || true
echo "--- qemu stderr ($WORK/qemu.err):"; cat "$WORK/qemu.err"
