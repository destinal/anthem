#!/usr/bin/env bash
# Runs the i350/82576/i210 Linux test: host server + QEMU guest; prints the guest console and QEMU's stderr.
# usage: [DEV=igb] run-linux-test.sh [extra -device properties, e.g. ,device-id=0x1539]
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
NET=$HOME/anthem-work/net
vmslot() { [ -x "$NET/vmslot.sh" ] && "$NET/vmslot.sh" "$@"; return 0; }  # the shared VM slot tool, when there is one
W=$NET/i350/work
PORT=${PORT:-18350}
QEMU=${QEMU:-$NET/i350/qemu-build/qemu-system-x86_64}
mkdir -p "$W"
[ -f "$W/blob" ] || head -c 33554432 /dev/urandom > "$W/blob"
"$HERE/make-initramfs.sh" "$W/i350-initramfs.cpio.gz" >/dev/null
python3 -I "$HERE/hostsrv.py" "$PORT" "$W/blob" 2>"$W/hostsrv.log" &
SRV=$!
trap 'kill $SRV 2>/dev/null' EXIT
sleep 0.5
# one of the shared VM slots (~/anthem-work/net/vmslot.sh), held by this QEMU's pid
SLOT=$(vmslot take i350)
trap 'kill $SRV 2>/dev/null; vmslot release $SLOT' EXIT
timeout 300 "$QEMU" -M q35 -accel kvm -cpu host -smp 2 -m 384 -kernel "$NET/linux-test/bzImage" \
    -initrd "$W/i350-initramfs.cpio.gz" \
    -append "console=ttyS0 quiet loglevel=6 port=$PORT ${APPEND:-}" -nographic -no-reboot \
    -netdev user,id=n0 -device "${DEV:-i210},netdev=n0${1:-}" ${QEMU_EXTRA:-} 2>"$W/qemu-stderr.log" &
QPID=$!
vmslot bind "$SLOT" pid "$QPID"
wait "$QPID" || true
echo "=== qemu stderr:"; cat "$W/qemu-stderr.log"
