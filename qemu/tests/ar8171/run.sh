#!/usr/bin/env bash
# Runs the ar8171 Linux test: builds the initramfs, makes a 32 MiB blob, starts the host HTTP server, takes a VM slot,
# boots linux-test/bzImage with -device ar8171 and prints the guest's "===" lines. QEMU's stderr goes to qemu.err.
# usage: run.sh [full|probe|flap]     env: DEVID=0xe091 (device-id), APPEND="pci=nomsi ...", EXTRA="-smp 2 ..."
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
NET=$HOME/anthem-work/net
vmslot() { [ -x "$NET/vmslot.sh" ] && "$NET/vmslot.sh" "$@"; return 0; }  # the shared VM slot tool, when there is one
WORK=${AR_WORK:-$NET/ar8171/linux-guest}
QEMU=${QEMU:-$NET/ar8171/qemu-build/qemu-system-x86_64}
TEST=${1:-full}
PORT=${PORT:-18171}
DEV=ar8171,netdev=n0${DEVID:+,device-id=$DEVID}
mkdir -p "$WORK/www"
"$HERE/make-initramfs.sh" >/dev/null
[ -f "$WORK/www/blob" ] || head -c $((32*1024*1024)) /dev/urandom > "$WORK/www/blob"
MD5=$(md5sum "$WORK/www/blob" | cut -d' ' -f1)
python3 -I "$HERE/hostserver.py" $PORT "$WORK/www" 2>"$WORK/hostserver.log" &
SRV=$!
SLOT=$(vmslot take ar8171)
trap 'kill $SRV 2>/dev/null; vmslot release $SLOT' EXIT
sleep 0.5
timeout 300 "$QEMU" -M q35 -accel kvm -cpu host -m 384 -kernel $NET/linux-test/bzImage -initrd "$WORK/initramfs.cpio.gz" \
    -append "console=ttyS0 loglevel=6 test=$TEST port=$PORT md5=$MD5 ${APPEND:-}" -nographic -no-reboot \
    -netdev user,id=n0 -device $DEV -monitor unix:$WORK/mon.sock,server,nowait ${EXTRA:-} 2>"$WORK/qemu.err" > "$WORK/guest-$TEST.log" &
QPID=$!
vmslot bind $SLOT pid $QPID
if [ "$TEST" = flap ]; then
    # toggle the link through the monitor socket once the guest is ready
    ( until grep -aq "flap: ready" "$WORK/guest-$TEST.log" 2>/dev/null; do kill -0 $QPID 2>/dev/null || exit 0; sleep 1; done
      python3 -I "$HERE/monitor.py" "$WORK/mon.sock" "set_link n0 off"; sleep 3
      python3 -I "$HERE/monitor.py" "$WORK/mon.sock" "set_link n0 on" ) >"$WORK/flap.log" 2>&1 &
fi
wait $QPID || true
grep -a "^===" "$WORK/guest-$TEST.log" || true
echo "--- qemu stderr ($WORK/qemu.err):"; cat "$WORK/qemu.err"
