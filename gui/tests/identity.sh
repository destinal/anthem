#!/bin/bash
# identity.sh ANTHEM-GUI: the settings page "Machine identity": off and locked until ticked and confirmed; generated
# values are written to the boot partition; a value the loader would ignore is refused at its field; unticking takes the
# file out; an older loader gets the page with the reason. Needs qemu-img, mtools and python3; no display, no macOS;
# everything goes into a folder of its own. No value is printed.
set -eu
gui=$(realpath "$1"); d=$(mktemp -d); trap 'rm -r "$d"' EXIT
export MTOOLS_SKIP_CHECK=1
# a machine whose disk has a GPT, an EFI partition and on it a loader that says what it reads
machine() {  # id, strings in the loader
    local m="$d/work/machines/$1"; mkdir -p "$m"
    python3 -I -c '
import sys, struct
first, n = 2048, 64 * 2048
b = bytearray((first + n + 40) * 512)
b[512:520] = b"EFI PART"
b[1024:1040] = bytes.fromhex("28732ac11ff8d211ba4b00a0c93ec93b")
b[1056:1072] = struct.pack("<QQ", first, first + n - 1)
open(sys.argv[1], "wb").write(b)
open(sys.argv[2], "wb").write(bytes(100) + "".join(sys.argv[3:]).encode("utf-16-le") + (b"anathema-identity" if "hand" in sys.argv[2] else b""))
' "$m/base.raw" "$d/$1.efi" '\anathema\xmacid'
    mformat -i "$m/base.raw@@1M" -T $((64 * 2048)) ::
    mmd -i "$m/base.raw@@1M" ::/EFI ::/EFI/BOOT
    mcopy -i "$m/base.raw@@1M" "$d/$1.efi" ::/EFI/BOOT/BOOTX64.EFI
    qemu-img convert -q -O qcow2 "$m/base.raw" "$m/disk.qcow2"; rm "$m/base.raw"
    echo "{\"name\": \"$1\", \"kind\": \"desktop\", \"created\": 1798623148.0, \"disk\": {\"from\": \"import\"}, \"settings\": {}, \"boot\": \"disk\"}" > "$m/machine.json"
}
file_of() { qemu-img convert -O raw "$d/work/machines/$1/disk.qcow2" "$d/out.raw"; mtype -i "$d/out.raw@@1M" ::/anathema/xmacid 2>/dev/null || true; }
run() { env -i PATH="$PATH" HOME="$d" ANTHEM_WORK="$d/work" XDG_CONFIG_HOME="$d/c" DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent/bus ANTHEM_ELEVATE=/bin/false QT_QPA_PLATFORM=offscreen \
    ANTHEM_WINDOW_SIZE=1280x900 ANTHEM_SELFTEST_SECONDS="$1" ANTHEM_MANAGER_PLAY="1 select $2|1.5 tab settings|2.5 settings page Machine identity|$3" timeout 90 "$gui" --selftest "$d/p.png" 2>&1 | grep -E '^identity:'; }
bad=0
want() { if grep -qF -- "$2" <<< "$1"; then echo "ok   $3"; else echo "FAIL $3: $1"; bad=1; fi; }
wantline() { want "$(sed -n "$2p" <<< "$1")" "$3" "$4"; }
machine hand
tick="settings identity tick|6 press I understand, turn it on"
a=$(run 22 hand "4 settings identity say|5 $tick|7 settings identity say|8 settings identity random|11 settings identity say|12 settings identity rom 0123|15 settings identity say") || a="(said nothing)"
wantline "$a" 1 "ticked=0 editable=0 filled= " "off and locked at first"
wantline "$a" 2 "ticked=1 editable=1" "ticked and confirmed, the fields can be edited"
wantline "$a" 3 "filled=model,board_id,serial,mlb,rom wrong= state=Written" "generated values are written"
wantline "$a" 4 "wrong=rom state=Not written" "a ROM too short is refused at its field"
[ -n "$(file_of hand)" ] && echo "ok   the file is on the boot partition" || { echo "FAIL no file"; bad=1; }
before=$(file_of hand | sha256sum)
b=$(run 12 hand "5 settings identity say|6 settings identity untick|9 settings identity say") || b="(said nothing)"
wantline "$b" 1 "ticked=1 editable=1 filled=model,board_id,serial,mlb,rom" "a window opened again shows what was written"
wantline "$b" 2 "ticked=0 editable=0 filled= wrong= state=Removed" "unticked, it says it is removed"
[ -z "$(file_of hand)" ] && echo "ok   unticked, the file is gone" || { echo "FAIL the file is still there"; bad=1; }
c=$(run 18 hand "4 settings identity tick|5 press Cancel|6 settings identity say|7 settings identity tick|8 press I understand, turn it on|9 settings identity serial testserial01|12 settings identity say") || c="(said nothing)"
wantline "$c" 1 "ticked=0 editable=0" "cancelled, it stays off"
file_of hand | grep -qx 'serial=TESTSERIAL01' && echo "ok   a serial typed by hand is written" || { echo "FAIL typed serial: $(sed -n 2p <<< "$c")"; bad=1; }
machine old
e=$(run 12 old "4 settings identity say|5 $tick|7 settings identity serial testserial01|9 settings identity say") || e="(said nothing)"
wantline "$e" 2 "wrong=model,board_id,mlb,rom state=Not written" "an older loader takes generated identities only"
machine none
mkdir -p "$d/work/machines/none"; rm "$d/work/machines/none/disk.qcow2"; qemu-img create -q -f qcow2 "$d/work/machines/none/disk.qcow2" 1G
f=$(run 8 none "5 settings identity say") || f="(said nothing)"
want "$f" "available=0 running=0 ticked=0 editable=0" "without a system the page is locked, with the reason"
exit $bad
