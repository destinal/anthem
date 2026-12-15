#!/usr/bin/env bash
# runs the Linux test on every device this work touches; one log per run in work/linux-runs/
set -u
G=$HOME/anthem-work/net/i350/deliver/guest
W=$HOME/anthem-work/net/i350/work
mkdir -p $W/linux-runs
run() { # name dev props [append]
    local n=$1
    DEV=$2 APPEND="${4:-}" QEMU_EXTRA="-trace enable=e1000e_wrn_regs_read_unknown -trace enable=e1000e_wrn_regs_write_unknown -D $W/linux-runs/$n.trace" \
        $G/run-linux-test.sh "$3" > $W/linux-runs/$n.log 2>&1
    echo "$n: $(grep RESULT $W/linux-runs/$n.log) $(grep -c 'FAIL' $W/linux-runs/$n.log) FAIL lines; unknown regs: $(grep -c . $W/linux-runs/$n.trace 2>/dev/null)"
}
for t in ${TESTS:-i350 i350-intx i210 i211 i210fl igb}; do
    case $t in
    i350) run i350 i210 ,device-id=0x1521 ;;
    i350-intx) run i350-intx i210 ,device-id=0x1521 pci=nomsi ;;
    i210) run i210 i210 "" ;;
    i211) run i211 i210 ,device-id=0x1539 ;;
    i210fl) run i210fl i210 ,device-id=0x157b ;;
    igb) run igb igb "" ;;
    esac
done
