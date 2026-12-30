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
    ANTHEM_WINDOW_SIZE=1280x820 ANTHEM_SELFTEST_SECONDS=8 ANTHEM_MANAGER_PLAY="$2" timeout 60 "$gui" --selftest "$d/p.png" 2>/dev/null | grep -E '^(wizard|new|settings):'; }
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
cat > "$d/work/release/system/state.json" <<'J'
{"user": "testuser", "full_name": "Test User", "version": "0.1.5", "made_with": "0.1.5", "macos": "26C62", "licence": "b88e", "drivers": ["nvme", "e1000e", "hda"], "done": {"fetch": true, "make": true}}
J
mkdir -p "$d/c/anthem"; truncate -s 137650765824 "$d/work/release/system/disk.img"; : > "$d/work/release/system/events.jsonl"
printf '[setup]\nmachine="{\\"name\\":\\"Work Mac\\"}"\n' > "$d/c/anthem/anthem.conf"
c=$(run c "2 wizard begin|5 wizard say") || c="(said nothing)"
want "$c" 'machine "Work Mac"' "the last page has the name given in the first"
# a new machine can't have the name of one there is
mkdir -p "$d/work/machines/my-mac"; truncate -s 137650765824 "$d/work/machines/my-mac/disk.qcow2"
echo '{"name": "My Mac", "kind": "desktop", "created": 1798623148.0, "disk": {"from": "import"}, "settings": {}, "boot": "disk"}' > "$d/work/machines/my-mac/machine.json"
e=$(run e "2 new|3 new say|3.5 new name my mac|4 new next|4.5 new say|5 new name Other|5.5 new next|6 new say") || e="(said nothing)"
want "$e" 'step 1, name "My Mac 2", Next on, ""' "a free name is proposed"
i=$(run i "2 wizard begin|5 wizard say") || i="(said nothing)"
want "$i" 'machine "My Mac 2"' "and on the set-up's last page"
# the disk of a set-up with 128 GB is some MB larger: still 128 GB
k=$(run k "2 new|3 new disksize") || k="(said nothing)"
want "$k" 'new: disk 128 GB' "a new machine has the size chosen in the set-up"
k=$(run k "2 tab settings|2.5 settings page Storage|5 settings disk") || k="(said nothing)"
want "$k" 'settings: disk 128 GB, no less than 128' "and its settings say the same"
want "$e" 'step 1, name "my mac", Next off, "A virtual machine named "my mac" already exists."' "a taken name is refused, with the reason"
want "$e" 'step 2, name "Other", Next on, ""' "with another name it goes on"
# a window opened again after the set-up, with no machine yet: that macOS is ready, by its version
rm -r "$d/work/machines"
f=$(run f "3 wizard text") || f="(said nothing)"
want "$f" "macOS 27.3 (26C62), Anathema 0.1.5 is set up and ready to use." "a window opened after the set-up says that macOS is ready"
# ... and that 0.1.5 has Standard VGA, with the reason
g=$(run g "2 wizard begin|5 wizard text") || g="(said nothing)"
h=$(run h "2 new|3 new devices|4 new source install|5 new devices") || h="(said nothing)"
want "$h" 'graphics "Standard VGA", network "Intel' "the devices of a new machine are the ones its system has"
want "$h" 'graphics "Automatic", network "Automatic"' "a macOS still to be installed is given its devices later"
want "$g" "Standard VGA: this Anathema version does not enable its virtio-gpu driver by default" "the last page says why the display adapter is Standard VGA"
# a set-up that runs: what is left in all is never less than what its step says itself
rm "$d/work/release/system/disk.img"; now=$(date +%s)
cat > "$d/work/release/system/events.jsonl" <<J
{"kind":"begin","pid":1,"t":$((now - 7200))}
{"kind":"step","id":"make","title":"Preparing","about":"","minutes":26,"n":3,"of":4,"state":"start","t":$((now - 7200))}
{"kind":"status","id":"make","text":"0.7 of 1.6 GB, about 19 min left","left_s":1140,"t":$((now + 5))}
J
flock "$d/work/release/system/setup.lock" sleep 14 & h=$(run h "2 wizard build|5 wizard text") || h="(said nothing)"
wait
want "$h" "Step 3 of 4 | About 26 min left in all" "19 minutes left in the step, 1 and 6 for the others: 26 in all"
want "$h" "longer than the usual" "a step past its usual time says so"
# a licence that was accepted is not asked for any more, whichever step asked
cat >> "$d/work/release/system/events.jsonl" <<J
{"kind":"licence","id":"fetch","what":"Apple's licence","t":$((now + 6))}
{"kind":"line","id":"make","text":"goes on","t":$((now + 7))}
J
flock "$d/work/release/system/setup.lock" sleep 14 & i=$(run i "2 wizard build|5 wizard text") || i="(said nothing)"
wait
want "$i" "left in all" "after the answer the set-up is shown as running again"
# "Stop", and "Stop set-up" in its question: with the mouse, pressed for as long as a hand does it, and with the keyboard
rm "$d/work/release/system/events.jsonl"; now=$(date +%s)
echo "{\"kind\":\"step\",\"id\":\"make\",\"title\":\"Preparing\",\"about\":\"\",\"minutes\":26,\"n\":3,\"of\":4,\"state\":\"start\",\"t\":$now}" > "$d/work/release/system/events.jsonl"
stops() { setsid bash -c 'echo $$ > "$1/job.pid"; exec flock "$1/setup.lock" sleep 20' - "$d/work/release/system" & job=$!
    run j "2 wizard build|4 wizard stop|5 $1" > /dev/null || true
    if kill -0 $job 2>/dev/null; then echo "FAIL $2: the set-up still runs"; bad=1; else echo "ok   $2"; fi; wait; }
stops "press Stop set-up" "Stop set-up, pressed with the mouse, ends the job"
stops "keys Tab Return" "Stop set-up, moved to with Tab and pressed with Enter, ends the job"
# the channel without a release: the field for a checkout is there at once, and the version is that of the build
k=$(run k "2 wizard begin|3 wizard goto 1|4 wizard channel experimental|5 wizard text") || k="(said nothing)"
want "$k" "Optional: a local checkout to build instead" "Experimental shows the field for a checkout at once"
mkdir -p "$d/work/experimental/system"
echo '{"user": "testuser", "full_name": "Test User", "version": "0.1.5", "built_version": "0.2.0", "done": {"get": true}}' > "$d/work/experimental/system/state.json"
l=$(run l "3 wizard build|5 wizard text") || l="(said nothing)"
want "$l" "Set up macOS, Anathema 0.2.0 (Experimental)" "the title names the version that is being built, not the release the companion app is from"
exit $bad
