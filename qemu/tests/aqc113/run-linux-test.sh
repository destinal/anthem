#!/usr/bin/env bash
# Runs the Aquantia Linux test: host server + QEMU guest (in a shared VM slot); prints the guest console and QEMU's stderr.
# usage: run-linux-test.sh [DEVICE[,props]]    default "aqc113"; e.g. "aqc113,device-id=0x12c0" (then SPEED=2500),
#        "aqc107" for the AQ1. Env: SPEED= expected link speed (default 10000), APPEND= more kernel arguments,
#        QEMU_EXTRA= more QEMU arguments, TIMEOUT= seconds (default 300).
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
NET=$HOME/anthem-work/net
vmslot() { [ -x "$NET/vmslot.sh" ] && "$NET/vmslot.sh" "$@"; return 0; }  # the shared VM slot tool, when there is one
W=$NET/aqc113/work
PORT=${PORT:-18113}
QEMU=${QEMU:-$NET/aqc113/qemu-build/qemu-system-x86_64}
DEV=${1:-aqc113}
mkdir -p "$W"
[ -f "$W/blob" ] || head -c 33554432 /dev/urandom > "$W/blob"
"$HERE/make-initramfs.sh" "$W/aq-initramfs.cpio.gz" >/dev/null
python3 -I "$HERE/hostsrv.py" "$PORT" "$W/blob" 2>"$W/hostsrv.log" &
SRV=$!
S=$(vmslot take aqc113)
trap 'kill $SRV 2>/dev/null; vmslot release $S' EXIT
sleep 0.5
timeout "${TIMEOUT:-300}" "$QEMU" -M q35 -accel kvm -cpu host -smp 2 -m 384 -kernel "$NET/linux-test/bzImage" \
    -initrd "$W/aq-initramfs.cpio.gz" \
    -append "console=ttyS0 quiet loglevel=6 port=$PORT speed=${SPEED:-10000} ${APPEND:-}" -nographic -no-reboot \
    -netdev user,id=n0 -device "${DEV%%,*},netdev=n0${DEV#"${DEV%%,*}"}" ${QEMU_EXTRA:-} 2>"$W/qemu-stderr.log" </dev/null &
QP=$!
vmslot bind "$S" pid "$QP"
wait $QP || true
echo "=== qemu stderr:"; cat "$W/qemu-stderr.log"
