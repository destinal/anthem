#!/usr/bin/env bash
# Runs the usb-rtl8156 (or usb-rtl8153) Linux test: host server + QEMU guest (through a vmslot.sh slot), prints the
# guest console and QEMU's stderr. Copied from the RTL8153 agent's, with the device type as a variable.
# usage: [DEV=usb-rtl8153] run-linux-test.sh [extra device properties, e.g. ,chipver=0x7410]
#        APPEND="drv=cdc_ncm" for the NCM run, APPEND="speed=1000" for a gigabit partner or the RTL8153
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
NET=$HOME/anthem-work/net
vmslot() { [ -x "$NET/vmslot.sh" ] && "$NET/vmslot.sh" "$@"; return 0; }  # the shared VM slot tool, when there is one
W=${W:-$NET/rtl8156/work/linux}
PORT=${PORT:-18156}
QEMU=${QEMU:-$NET/rtl8156/qemu-build/qemu-system-x86_64}
DEV=${DEV:-usb-rtl8156}
mkdir -p "$W"
[ -f "$W/blob" ] || head -c 33554432 /dev/urandom > "$W/blob"
"$HERE/make-initramfs.sh" "$W/initramfs.cpio.gz" >/dev/null
python3 -I "$HERE/hostsrv.py" "$PORT" "$W/blob" 2>"$W/hostsrv.log" &
SRV=$!
S=$(vmslot take rtl8156)
trap 'kill $SRV 2>/dev/null; vmslot release $S' EXIT
timeout 300 "$QEMU" -M q35 -accel kvm -cpu host -smp 2 -m 384 -kernel "$NET/linux-test/bzImage" \
    -initrd "$W/initramfs.cpio.gz" \
    -append "console=ttyS0 quiet loglevel=6 port=$PORT ${APPEND:-}" -nographic -no-reboot \
    -device qemu-xhci,id=xhci -netdev user,id=n0 -device "$DEV,bus=xhci.0,netdev=n0${1:-}" \
    ${QEMU_EXTRA:-} 2>"$W/qemu-stderr.log" &
QPID=$!
vmslot bind "$S" pid $QPID
wait $QPID || true
echo "=== qemu stderr:"; cat "$W/qemu-stderr.log"
