#!/bin/sh
# macOS side of the AnathemaMSK test: download/upload against hostserver.py (10.0.2.2:PORT), md5 compare.
# usage: sh mac-test.sh PORT EXPECTED_MD5 [cycles]
H=http://10.0.2.2:$1; WANT=$2; CYC=${3:-0}
dl() {
    rm -f /tmp/dl.bin
    r=$(curl -s -m 120 -o /tmp/dl.bin -w '%{size_download} bytes in %{time_total} s, %{speed_download} B/s' $H/blob)
    got=$(md5 -q /tmp/dl.bin 2>/dev/null)
    [ "$got" = "$WANT" ] && echo "=== download ok$1: $r md5 $got" || echo "=== download FAILED$1: $r md5 $got want $WANT"
}
ul() {
    dd if=/dev/urandom of=/tmp/up.bin bs=1048576 count=24 2>/dev/null
    want="$(md5 -q /tmp/up.bin) $(stat -f %z /tmp/up.bin)"
    got=$(curl -s -m 120 --data-binary @/tmp/up.bin -H 'Content-Type: application/octet-stream' \
          -w ' | %{size_upload} bytes in %{time_total} s, %{speed_upload} B/s' $H/upload)
    [ "${got%% |*}" = "$want" ] && echo "=== upload ok: host said ${got}" || echo "=== upload FAILED: host said '$got' want '$want'"
    rm -f /tmp/up.bin
}
waitip() { i=0; while [ $i -lt 30 ]; do a=$(ipconfig getifaddr en0) && [ -n "$a" ] && { echo "=== en0 $a after ${i}s"; return 0; }; sleep 1; i=$((i+1)); done; echo "=== no address"; return 1; }
dl ""
ul
n=1
while [ $n -le $CYC ]; do
    ifconfig en0 down; sleep 2; echo "=== down $n: $(ifconfig en0 | grep -E 'status|flags' | tr -s '\t\n' '  ')"
    ifconfig en0 up; waitip
    ping -c 3 -t 10 10.0.2.2 | tail -2 | tr '\n' ' '; echo
    dl " after down/up $n"
    n=$((n+1))
done
[ $CYC -gt 0 ] && ul
netstat -I en0 -b | tail -1
