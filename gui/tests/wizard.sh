#!/bin/bash
# wizard.sh ANTHEM-GUI: the set-up's page "macOS" says what keeps "Next" from going on, and leads to it; the last page
# keeps the machine's name; a new machine can't have the name of one there is.
# Needs no display, no network and no macOS; everything goes into a folder of its own.
set -eu
gui=$(realpath "$1"); d=$(mktemp -d); trap 'rm -r "$d"' EXIT
mkdir -p "$d/work/release/system"
# a set-up whose download broke off, as a window finds it that is opened again (the password is never written down)
cat > "$d/work/release/system/state.json" <<'J'
{"user": "testuser", "full_name": "Test User", "wants": {"autologin": false, "helper": false, "disk_gb": 128}}
J
cat > "$d/work/release/system/events.jsonl" <<'J'
{"kind":"step","id":"get","title":"Anathema's installer","about":"","minutes":1,"n":1,"of":4,"state":"failed","seconds":67,"error":"the download stopped","t":1798619811.1}
{"kind":"end","ok":false,"error":"the download stopped","t":1798619811.2}
J
run() { env -i PATH="$PATH" HOME="$d" ANTHEM_WORK="$d/work" XDG_CONFIG_HOME="$d/$1" DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent/bus ANTHEM_ELEVATE=/bin/false QT_QPA_PLATFORM=offscreen \
    ANTHEM_WINDOW_SIZE=1280x820 ANTHEM_SELFTEST_SECONDS=8 ANTHEM_MANAGER_PLAY="$2" timeout 60 "$gui" --selftest "$d/p.png" 2>/dev/null | grep -E '^(wizard|new):'; }
bad=0
want() { if grep -qF -- "$2" <<< "$1"; then echo "ok   $3"; else echo "FAIL $3: $1"; bad=1; fi; }
a=$(run a "2 wizard build|4 wizard next|5 wizard say") || a="(said nothing)"
want "$a" "step 1" "Try again without the password leads to the page with the account"
want "$a" "the password is missing" "the footer says what is missing"
want "$a" "password field seen and focused" "the password's field is in view and has the cursor"
b=$(run b "2 wizard build|3 wizard goto 1|4 wizard next|5 wizard say|5.5 wizard account testuser secret|6 wizard next|7 wizard say") || b="(said nothing)"
want "$b" "step 1, Next on" "Next can be pressed while the password is missing, and stays on the page"
want "$b" "step 2" "with the password it goes on"
# the machine's name, given in the page for a new machine, is still there when the window was closed during the set-up
mkdir -p "$d/c/anthem"; truncate -s 64G "$d/work/release/system/disk.img"; : > "$d/work/release/system/events.jsonl"
printf '[setup]\nmachine="{\\"name\\":\\"Work Mac\\"}"\n' > "$d/c/anthem/anthem.conf"
c=$(run c "2 wizard begin|5 wizard say") || c="(said nothing)"
want "$c" 'machine "Work Mac"' "the last page has the name given in the first"
# a new machine can't have the name of one there is
mkdir -p "$d/work/machines/my-mac"; truncate -s 1M "$d/work/machines/my-mac/disk.qcow2"
echo '{"name": "My Mac", "kind": "desktop", "created": 1798623148.0, "disk": {"from": "import"}, "settings": {}, "boot": "disk"}' > "$d/work/machines/my-mac/machine.json"
e=$(run e "2 new|3 new say|3.5 new name my mac|4 new next|4.5 new say|5 new name Other|5.5 new next|6 new say") || e="(said nothing)"
want "$e" 'step 1, name "My Mac 2", Next on, ""' "a free name is proposed"
want "$e" 'step 1, name "my mac", Next off, "A virtual machine named "my mac" already exists."' "a taken name is refused, with the reason"
want "$e" 'step 2, name "Other", Next on, ""' "with another name it goes on"
exit $bad
