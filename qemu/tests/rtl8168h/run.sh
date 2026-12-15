#!/usr/bin/env bash
# Runs the rtl8168 Linux test for one chip revision: builds the initramfs, makes a 32 MiB blob, starts the host HTTP
# server, takes a VM slot, boots linux-test/bzImage with -device rtl8168,hwrev=... and prints the guest's "===" lines.
# QEMU's own stderr goes to qemu-REV.err, the guest's console to guest-REV-TEST.log.
# usage: run.sh f|g|h [full|probe] [--fw]
#   f = RTL8168F (hwrev 0x480, the RTL8111 agent's default), g = RTL8168G (0x4c0), h = RTL8168H (0x541)
#   --fw puts linux-firmware's rtl8168f-1 / rtl8168g-2 / rtl8168h-2 .fw into the initramfs
# env: QEMU (default ~/anthem-work/net/rtl8168h/qemu-build/qemu-system-x86_64), EXTRA (more QEMU args), APPEND
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
NET=$HOME/anthem-work/net
vmslot() { [ -x "$NET/vmslot.sh" ] && "$NET/vmslot.sh" "$@"; return 0; }  # the shared VM slot tool, when there is one
WORK=${RTL_WORK:-$NET/rtl8168h/linux-guest}
QEMU=${QEMU:-$NET/rtl8168h/qemu-build/qemu-system-x86_64}
REV=${1:?usage: run.sh f|g|h [full|probe] [--fw]}; TEST=${2:-full}; FW=${3:-}
case $REV in
f) HWREV=0x480 FWNAME=rtl8168f-1 ;;
g) HWREV=0x4c0 FWNAME=rtl8168g-2 ;;
h) HWREV=0x541 FWNAME=rtl8168h-2 ;;
*) echo "revision $REV: f, g or h" >&2; exit 2 ;;
esac
[ "$FW" = --fw ] || FWNAME=
PORT=${PORT:-18169}
mkdir -p "$WORK/www"
"$HERE/make-initramfs.sh" $FWNAME >/dev/null
INITRD=$WORK/initramfs${FWNAME:+-$FWNAME}.cpio.gz
[ -f "$WORK/www/blob" ] || head -c $((32*1024*1024)) /dev/urandom > "$WORK/www/blob"
MD5=$(md5sum "$WORK/www/blob" | cut -d' ' -f1)
python3 -I "$HERE/hostserver.py" $PORT "$WORK/www" 2>"$WORK/hostserver.log" &
SRV=$!
S=; S=$(vmslot take rtl8168h)
QPID=
cleanup() { [ -n "$QPID" ] && kill $QPID 2>/dev/null; kill $SRV 2>/dev/null; [ -n "$S" ] && vmslot release $S; }
trap cleanup EXIT
sleep 0.5
TAG=$REV${FWNAME:+-fw}
timeout 300 "$QEMU" -M q35 -accel kvm -cpu host -m 384 -smp 2 -kernel $NET/linux-test/bzImage -initrd "$INITRD" \
    -append "console=ttyS0 loglevel=6 test=$TEST port=$PORT md5=$MD5 ${APPEND:-}" -nographic -no-reboot \
    -netdev user,id=n0 -device rtl8168,netdev=n0,hwrev=$HWREV ${EXTRA:-} 2>"$WORK/qemu-$TAG.err" \
    > "$WORK/guest-$TAG-$TEST.log" &
QPID=$!
[ -n "$S" ] && vmslot bind $S pid $QPID
wait $QPID || true
QPID=
grep -a "^===" "$WORK/guest-$TAG-$TEST.log" || true
echo "--- qemu stderr ($WORK/qemu-$TAG.err):"; cat "$WORK/qemu-$TAG.err"
