#!/usr/bin/env bash
# Runs the yukon Linux test: builds the initramfs, makes a 32 MiB blob, starts the host HTTP server, takes a VM slot,
# boots linux-test/bzImage with -device yukon and prints the guest's "===" lines. QEMU's stderr goes to qemu.err.
# usage: run.sh [full|probe]     env: DEVPROPS=",device-id=0x4354"  APPEND="pci=nomsi"  EXTRA="-trace ..."
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
NET=$HOME/anthem-work/net
vmslot() { [ -x "$NET/vmslot.sh" ] && "$NET/vmslot.sh" "$@"; return 0; }  # the shared VM slot tool, when there is one
WORK=${YK_WORK:-$NET/yukon/work/linux-guest}
QEMU=${QEMU:-$NET/yukon/qemu-build/qemu-system-x86_64}
TEST=${1:-full}
PORT=${PORT:-18057}
mkdir -p "$WORK/www"
YK_WORK=$WORK "$HERE/make-initramfs.sh" >/dev/null
[ -f "$WORK/www/blob" ] || head -c $((32*1024*1024)) /dev/urandom > "$WORK/www/blob"
MD5=$(md5sum "$WORK/www/blob" | cut -d' ' -f1)
python3 -I "$HERE/hostserver.py" $PORT "$WORK/www" 2>"$WORK/hostserver.log" &
SRV=$!
SLOT=$(vmslot take yukon)
cleanup() { kill $SRV 2>/dev/null || true; vmslot release "$SLOT"; }
trap cleanup EXIT
sleep 0.5
timeout 300 "$QEMU" -M q35 -accel kvm -cpu host -m 384 -smp 2 -kernel $NET/linux-test/bzImage \
    -initrd "$WORK/initramfs.cpio.gz" \
    -append "console=ttyS0 loglevel=6 test=$TEST port=$PORT md5=$MD5 ${APPEND:-}" -nographic -no-reboot \
    -netdev user,id=n0 -device "yukon,netdev=n0${DEVPROPS:-}" ${EXTRA:-} 2>"$WORK/qemu.err" > "$WORK/guest-$TEST.log" &
QPID=$!
vmslot bind "$SLOT" pid $QPID
wait $QPID || true
grep -a "^===" "$WORK/guest-$TEST.log" || true
echo "--- qemu stderr ($WORK/qemu.err):"; cat "$WORK/qemu.err"
