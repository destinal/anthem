#!/usr/bin/env bash
# Boots the Linux test guest on the rtl8125 model with the host test server beside it. Only kills what it started.
# usage: guest/run-linux.sh [initramfs] [extra kernel args]    log: linux-work/run-<time>.log
set -uo pipefail
R=$HOME/anthem-work/net/rtl8125
INITRD=${1:-$R/linux-work/initramfs.cpio.gz}
EXTRA=${2:-}
PORT=${PORT:-18125}
MB=${MB:-32}
LOG=$R/linux-work/run-$(date +%H%M%S).log
SLOTS=$HOME/anthem-work/net/vmslot.sh
SLOT=; [ -x "$SLOTS" ] && SLOT=$("$SLOTS" take rtl8125)
python3 -I "$(dirname "$0")/hostserver.py" "$PORT" "$MB" > "$LOG.server" 2>&1 &
SRV=$!
sleep 1
timeout 300 "${QEMU:-$R/qemu-build/qemu-system-x86_64}" -M q35 -accel kvm -cpu host -smp 2 -m 384 \
    -kernel "${KERNEL:-$HOME/anthem-work/net/linux-test/bzImage}" -initrd "$INITRD" \
    -append "console=ttyS0 loglevel=6 port=$PORT $EXTRA" -nographic -no-reboot \
    -netdev user,id=n0 -device rtl8125,netdev=n0 ${QEMU_EXTRA:-} > "$LOG" 2>&1 &
QPID=$!
[ -n "$SLOT" ] && "$SLOTS" bind "$SLOT" pid "$QPID"
echo "server pid $SRV qemu pid $QPID log $LOG"
wait $QPID; echo "qemu exit $?" >> "$LOG"
[ -n "$SLOT" ] && "$SLOTS" release "$SLOT"
kill $SRV 2>/dev/null; wait $SRV 2>/dev/null
cat "$LOG.server" >> "$LOG"
echo "$LOG"
