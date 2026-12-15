#!/usr/bin/env bash
# Runs the igc Linux test: host server + QEMU guest; prints the guest console and QEMU's stderr.
# usage: run-linux-test.sh [extra -device igc properties, e.g. ,device-id=0x15f3]
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
NET=$HOME/anthem-work/net
W=$NET/i226/work
PORT=${PORT:-18226}
QEMU=${QEMU:-$NET/i226/qemu-build/qemu-system-x86_64}
[ -f "$W/blob" ] || head -c 33554432 /dev/urandom > "$W/blob"
"$HERE/make-initramfs.sh" "$W/igc-initramfs.cpio.gz" >/dev/null
python3 -I "$HERE/hostsrv.py" "$PORT" "$W/blob" 2>"$W/hostsrv.log" &
SRV=$!
trap 'kill $SRV 2>/dev/null' EXIT
sleep 0.5
timeout 300 "$QEMU" -M q35 -accel kvm -cpu host -smp 2 -m 512 -kernel "$NET/linux-test/bzImage" \
    -initrd "$W/igc-initramfs.cpio.gz" \
    -append "console=ttyS0 quiet loglevel=6 port=$PORT ${APPEND:-}" -nographic -no-reboot \
    -netdev user,id=n0 -device "igc,netdev=n0${1:-}" ${QEMU_EXTRA:-} 2>"$W/qemu-stderr.log"
echo "=== qemu stderr:"; cat "$W/qemu-stderr.log"
