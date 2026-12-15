#!/usr/bin/env bash
# Boots the Linux test guest on the rtl8126 model with the host test server beside it, inside a VM slot
# (../vmslot.sh: take before, bind to the QEMU pid, release after). Only kills what it started.
# usage: guest/run-linux.sh [initramfs] [extra kernel args]    log: linux-work/run-<time>.log
#   QEMU_DEV="rtl8126,hwrev=0x64a" QEMU_EXTRA="-trace ..." PORT= MB=   override the defaults
set -uo pipefail
R=$HOME/anthem-work/net/rtl8126
NET=$HOME/anthem-work/net
vmslot() { [ -x "$NET/vmslot.sh" ] && "$NET/vmslot.sh" "$@"; return 0; }  # the shared VM slot tool, when there is one
INITRD=${1:-$R/linux-work/initramfs.cpio.gz}
EXTRA=${2:-}
PORT=${PORT:-18126}
MB=${MB:-32}
DEV=${QEMU_DEV:-rtl8126}
LOG=$R/linux-work/run-$(date +%H%M%S).log
python3 -I "$R/guest/hostserver.py" "$PORT" "$MB" > "$LOG.server" 2>&1 &
SRV=$!
S=$(vmslot take rtl8126)
timeout 300 "$R/qemu-build/qemu-system-x86_64" -M q35 -accel kvm -cpu host -smp 2 -m 384 \
    -kernel "$NET/linux-test/bzImage" -initrd "$INITRD" \
    -append "console=ttyS0 loglevel=6 port=$PORT $EXTRA" -nographic -no-reboot \
    -netdev user,id=n0 -device "$DEV,netdev=n0" ${QEMU_EXTRA:-} > "$LOG" 2>&1 &
QPID=$!
vmslot bind "$S" pid "$QPID"
echo "slot $S server pid $SRV qemu pid $QPID log $LOG"
wait $QPID; echo "qemu exit $?" >> "$LOG"
vmslot release "$S"
kill $SRV 2>/dev/null; wait $SRV 2>/dev/null
cat "$LOG.server" >> "$LOG"
echo "$LOG"
