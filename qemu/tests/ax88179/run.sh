#!/usr/bin/env bash
# Runs the usb-ax88179 Linux test: builds the initramfs, makes a 32 MiB blob, starts the host HTTP server, takes a VM
# slot, boots linux-test/bzImage with qemu-xhci + usb-ax88179 and prints the guest's "===" lines.
# usage: run.sh [full|probe]     env: EXTRA="more qemu args"  APPEND="more kernel args"  PORT
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
NET=$HOME/anthem-work/net
vmslot() { [ -x "$NET/vmslot.sh" ] && "$NET/vmslot.sh" "$@"; return 0; }  # the shared VM slot tool, when there is one
WORK=${AX_WORK:-$NET/ax88179/linux-guest}
QEMU=${QEMU:-$NET/ax88179/qemu-build/qemu-system-x86_64}
TEST=${1:-full}
PORT=${PORT:-18179}
mkdir -p "$WORK/www"
"$HERE/make-initramfs.sh" >/dev/null
[ -f "$WORK/www/blob" ] || head -c $((32*1024*1024)) /dev/urandom > "$WORK/www/blob"
MD5=$(md5sum "$WORK/www/blob" | cut -d' ' -f1)
python3 -I "$HERE/hostserver.py" $PORT "$WORK/www" 2>"$WORK/hostserver.log" &
SRV=$!
S=$(vmslot take ax88179)
trap 'kill $SRV 2>/dev/null; vmslot release $S' EXIT
sleep 0.5
timeout 400 "$QEMU" -M q35 -accel kvm -cpu host -m 384 -smp 2 -kernel $NET/linux-test/bzImage \
    -initrd "$WORK/initramfs.cpio.gz" \
    -append "console=ttyS0 loglevel=6 test=$TEST port=$PORT md5=$MD5 ${APPEND:-}" -nographic -no-reboot \
    -device qemu-xhci,id=xhci -netdev user,id=n0 -device usb-ax88179,bus=xhci.0,netdev=n0 ${EXTRA:-} \
    2>"$WORK/qemu.err" > "$WORK/guest-$TEST.log" &
QPID=$!
vmslot bind $S pid $QPID
wait $QPID || true
grep -a "^===" "$WORK/guest-$TEST.log" || true
echo "--- qemu stderr ($WORK/qemu.err):"; cat "$WORK/qemu.err"
