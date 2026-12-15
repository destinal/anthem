#!/usr/bin/env bash
# Runs the x550 Linux test: host server + QEMU guest through a vmslot.sh slot; prints the
# guest console and QEMU's stderr.
# usage: run-linux-test.sh [extra -device x550 properties, e.g. ,device-id=0x10fb,sfp=da]
#   env: DEV (QEMU device type, default x550; x520 = x550 with device-id 0x10fb)
#   env: APPEND (extra kernel args, e.g. speed=1000 or pci=nomsi), QEMU_EXTRA, PORT, SMP
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
NET=$HOME/anthem-work/net
vmslot() { [ -x "$NET/vmslot.sh" ] && "$NET/vmslot.sh" "$@"; return 0; }  # the shared VM slot tool, when there is one
W=$NET/x520/work
PORT=${PORT:-18520}
QEMU=${QEMU:-$NET/x520/qemu-build/qemu-system-x86_64}
[ -f "$W/blob" ] || head -c 33554432 /dev/urandom > "$W/blob"
"$HERE/make-initramfs.sh" "$W/ixgbe-initramfs.cpio.gz" >/dev/null
python3 -I "$HERE/hostsrv.py" "$PORT" "$W/blob" 2>"$W/hostsrv.log" &
SRV=$!
S=$(vmslot take x520)
cleanup() { kill $SRV 2>/dev/null || true; vmslot release "$S"; }
trap cleanup EXIT
timeout 300 "$QEMU" -M q35 -accel kvm -cpu host -smp "${SMP:-2}" -m 384 -kernel "$NET/linux-test/bzImage" \
    -initrd "$W/ixgbe-initramfs.cpio.gz" \
    -append "console=ttyS0 quiet loglevel=6 port=$PORT ${APPEND:-}" -nographic -no-reboot \
    -netdev user,id=n0 -device "${DEV:-x550},netdev=n0${1:-}" ${QEMU_EXTRA:-} 2>"$W/qemu-stderr.log" &
QPID=$!
vmslot bind "$S" pid "$QPID"
wait $QPID || echo "=== qemu exit $?"
echo "=== qemu stderr:"; cat "$W/qemu-stderr.log"
