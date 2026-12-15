#!/usr/bin/env bash
# Boots the Linux test guest on the i219 model. usage: run.sh [extra -device i219 options, e.g. ,me=off,ulp=on,device-id=0x156f]
# Env: TEST=full|probe, DBG=1 (e1000e dynamic debug + model trace), QEMU, OUT (log file). Needs server.py running.
set -euo pipefail
W=$HOME/anthem-work/net/i82579
QEMU=${QEMU:-$W/qemu-build/qemu-system-x86_64}
PORT=${PORT:-18579}
SHA=$(sha256sum "$W/work/srv/blob" | cut -d' ' -f1)
APP="console=ttyS0 loglevel=7 panic=-1 port=$PORT sha=$SHA test=${TEST:-full}"
TR=()
if [ -n "${DBG:-}" ]; then APP="$APP e1000e.dyndbg=+p"; TR=(-trace "i219_*" -D "$W/work/model-trace.log"); fi
exec timeout "${TIMEOUT:-240}" "$QEMU" -M q35 -accel kvm -cpu host -m 384 -smp 2 -nographic -no-reboot \
    -kernel "$W/../linux-test/bzImage" -initrd "$W/work/linux-initramfs.cpio.gz" -append "$APP" \
    -netdev user,id=n0 -device "i219,netdev=n0${1:-}" "${TR[@]}" -d guest_errors,unimp
