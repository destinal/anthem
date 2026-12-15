#!/usr/bin/env bash
# Runs the usb-rtl8153 Linux test: host server + QEMU guest (through a vmslot.sh slot), prints the guest console
# and QEMU's stderr.
# usage: run-linux-test.sh [extra usb-rtl8153 properties, e.g. ,ecm=off]   APPEND="drv=cdc_ether" for the ECM run
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
NET=$HOME/anthem-work/net
vmslot() { [ -x "$NET/vmslot.sh" ] && "$NET/vmslot.sh" "$@"; return 0; }  # the shared VM slot tool, when there is one
W=${W:-$NET/rtl8153/work/linux}
PORT=${PORT:-18153}
QEMU=${QEMU:-$NET/rtl8153/qemu-build/qemu-system-x86_64}
mkdir -p "$W"
[ -f "$W/blob" ] || head -c 33554432 /dev/urandom > "$W/blob"
"$HERE/make-initramfs.sh" "$W/initramfs.cpio.gz" >/dev/null
python3 -I "$HERE/hostsrv.py" "$PORT" "$W/blob" 2>"$W/hostsrv.log" &
SRV=$!
S=$(vmslot take rtl8153)
trap 'kill $SRV 2>/dev/null; vmslot release $S' EXIT
timeout 300 "$QEMU" -M q35 -accel kvm -cpu host -smp 2 -m 384 -kernel "$NET/linux-test/bzImage" \
    -initrd "$W/initramfs.cpio.gz" \
    -append "console=ttyS0 quiet loglevel=6 port=$PORT ${APPEND:-}" -nographic -no-reboot \
    -device qemu-xhci,id=xhci -netdev user,id=n0 -device "usb-rtl8153,bus=xhci.0,netdev=n0${1:-}" \
    ${QEMU_EXTRA:-} 2>"$W/qemu-stderr.log" &
QPID=$!
vmslot bind "$S" pid $QPID
wait $QPID || true
echo "=== qemu stderr:"; cat "$W/qemu-stderr.log"
