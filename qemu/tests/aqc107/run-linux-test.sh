#!/usr/bin/env bash
# Runs the aqc107 Linux test: host server + QEMU guest (in a shared VM slot); prints the guest console and QEMU's stderr.
# usage: run-linux-test.sh [extra -device aqc107 properties, e.g. ,speed=2500]   (APPEND= adds kernel arguments)
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
NET=$HOME/anthem-work/net
vmslot() { [ -x "$NET/vmslot.sh" ] && "$NET/vmslot.sh" "$@"; return 0; }  # the shared VM slot tool, when there is one
W=$NET/aqc107/work
PORT=${PORT:-18107}
QEMU=${QEMU:-$NET/aqc107/qemu-build/qemu-system-x86_64}
mkdir -p "$W"
[ -f "$W/blob" ] || head -c 33554432 /dev/urandom > "$W/blob"
"$HERE/make-initramfs.sh" "$W/aq-initramfs.cpio.gz" >/dev/null
python3 -I "$HERE/hostsrv.py" "$PORT" "$W/blob" 2>"$W/hostsrv.log" &
SRV=$!
S=$(vmslot take aqc107)
trap 'kill $SRV 2>/dev/null; vmslot release $S' EXIT
sleep 0.5
"$QEMU" -M q35 -accel kvm -cpu host -smp 2 -m 384 -kernel "$NET/linux-test/bzImage" \
    -initrd "$W/aq-initramfs.cpio.gz" \
    -append "console=ttyS0 quiet loglevel=6 port=$PORT ${APPEND:-}" -nographic -no-reboot \
    -netdev user,id=n0 -device "aqc107,netdev=n0${1:-}" ${QEMU_EXTRA:-} 2>"$W/qemu-stderr.log" </dev/null &
QP=$!
vmslot bind "$S" pid "$QP"
( sleep "${TIMEOUT:-300}"; kill $QP 2>/dev/null ) >/dev/null 2>&1 &
WD=$!
wait $QP || true
kill $WD 2>/dev/null || true
echo "=== qemu stderr:"; cat "$W/qemu-stderr.log"
