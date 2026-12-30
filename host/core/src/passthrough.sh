# Anthem: the step of a PCI or USB passthrough that needs root. passthrough.rs runs this text with pkexec, each time
# anew; nothing of it is installed, and what it changes is undone when its standard input ends, which is when the
# machine's run ends, however that ends.
#   $1 the user's number   $2 bytes of memory its QEMU may lock (0: as it is)   then pci:ADDRESS and usb:BUS/DEVICE
PATH=/usr/sbin:/usr/bin:/sbin:/bin
LC_ALL=C
export PATH LC_ALL
cd /
trap '' HUP INT TERM PIPE
uid=$1
limit=$2
shift 2
sys=/sys/bus/pci
bound=
groups=
nodes=

driver() {
    l=$(readlink "$sys/devices/$1/driver") && echo "${l##*/}"
}

give_usb() {
    for n in $nodes; do
        IFS='|' read -r file owner mode inode <<X
$n
X
        # (unplugged meanwhile: the file is gone, or another device's)
        [ "$(stat -c %i "$file" 2>/dev/null)" = "$inode" ] && chown "$owner" "$file" && chmod "$mode" "$file"
    done
    nodes=
}

give_pci() {
    # the kernel blocks an unbind for as long as a QEMU has the group open
    for g in $groups; do
        while [ "$(ls -l /proc/[0-9]*/fd 2>/dev/null | grep -c " /dev/vfio/${g%%|*}\$")" -gt 0 ]; do sleep 1; done
    done
    for b in $bound; do
        IFS='|' read -r a was override <<X
$b
X
        echo "$a" >"$sys/drivers/vfio-pci/unbind"
        echo "$override" >"$sys/devices/$a/driver_override"
        [ "$was" = - ] && continue
        echo "$a" >"$sys/drivers_probe"
        [ "$(driver "$a")" = "$was" ] || echo "$a" >"$sys/drivers/$was/bind"
        [ "$(driver "$a")" = "$was" ] || logger -t anthem "PCI device $a: its driver $was did not take it back"
    done 2>/dev/null
    for g in $groups; do
        IFS='|' read -r number owner mode <<X
$g
X
        [ -e "/dev/vfio/$number" ] && chown "$owner" "/dev/vfio/$number" && chmod "$mode" "/dev/vfio/$number"
    done
}

fail() {
    echo "failed $*"
    give_usb
    give_pci
    exit 1
}

case $uid$limit in '' | *[!0-9]*) fail "bad arguments" ;; esac
[ "${PKEXEC_UID:-${SUDO_UID:-$uid}}" = "$uid" ] || fail "bad user"
# out of the cgroup of the program that asked: its end must not take this with it
{ echo $$ >/sys/fs/cgroup/cgroup.procs; } 2>/dev/null

for item in "$@"; do
    case $item in
    pci:[0-9a-f][0-9a-f][0-9a-f][0-9a-f]:[0-9a-f][0-9a-f]:[0-9a-f][0-9a-f].[0-7])
        a=${item#pci:}
        d=$sys/devices/$a
        case $(cat "$d/class" 2>/dev/null) in '' | 0x06*) fail "$a is no device that can be passed through" ;; esac
        # (looked at again: the password may have taken minutes)
        for b in $(find "$d/" -path '*/block/*' -name dev 2>/dev/null); do
            b=${b%/dev}
            grep -q "^/dev/${b##*/} " /proc/mounts /proc/swaps && fail "${b##*/}, a disk of $a, is in use on the host"
        done
        was=$(driver "$a")
        if [ "$was" != vfio-pci ]; then
            modprobe vfio-pci 2>/dev/null
            [ -d "$sys/drivers/vfio-pci" ] || fail "the kernel has no vfio-pci driver"
            override=$(cat "$d/driver_override")
            [ "$override" = "(null)" ] && override=
            bound="$a|${was:--}|$override $bound"
            echo vfio-pci >"$d/driver_override"
            [ -n "$was" ] && echo "$a" >"$d/driver/unbind"
            echo "$a" >"$sys/drivers_probe"
            [ "$(driver "$a")" = vfio-pci ] || fail "vfio-pci did not take $a"
            echo "bound $a"
        fi
        g=$(readlink "$d/iommu_group")
        g=${g##*/}
        [ -n "$g" ] || fail "$a has no IOMMU group"
        case " $groups" in *" $g|"*) continue ;; esac
        i=0
        while [ ! -e "/dev/vfio/$g" ] && [ $i -lt 50 ]; do sleep 0.1; i=$((i + 1)); done
        [ -e "/dev/vfio/$g" ] || fail "/dev/vfio/$g did not appear"
        groups="$g|$(stat -c '%u:%g|%a' "/dev/vfio/$g") $groups"
        chown "$uid" "/dev/vfio/$g" && chmod 600 "/dev/vfio/$g" || fail "/dev/vfio/$g could not be handed over"
        ;;
    usb:[0-9][0-9][0-9]/[0-9][0-9][0-9])
        f=/dev/bus/usb/${item#usb:}
        [ -c "$f" ] || fail "the USB device $f is gone"
        nodes="$f|$(stat -c '%u:%g|%a|%i' "$f") $nodes"
        chown "$uid" "$f" && chmod u+rw "$f" || fail "$f could not be handed over"
        ;;
    *) fail "bad arguments" ;;
    esac
done 2>/dev/null

echo ready
exec >/dev/null 2>&1
while read -r word pid; do
    case $word in
    opened) give_usb ;;
    limit)
        case $pid in '' | *[!0-9]*) continue ;; esac
        [ "$limit" -gt 0 ] && [ "$(stat -c %u "/proc/$pid")" = "$uid" ] && prlimit --pid "$pid" --memlock="$limit:$limit"
        ;;
    esac
done
give_usb
give_pci
