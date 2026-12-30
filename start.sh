#!/usr/bin/env bash
# From a fresh copy of this repository to a machine with macOS in one go: checks this computer, names the packages that
# are missing (and installs them with sudo if you say yes), builds Anthem's QEMU, the command and the window, installs
# them for this user, sets macOS up and makes the first machine. Run again, it goes on where it was.
# usage: start.sh [stable|experimental] [--build-only]
#   stable         Anathema's newest final release (the default)
#   experimental   Anathema's next version (built on this PC while no signed preview exists), with a system disk of its own
#   --build-only   checks, builds and installs Anthem; no macOS
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); CHANNEL=stable; ONLY=0
for a in "$@"; do
    case $a in
        stable|experimental) CHANNEL=$a ;;
        --build-only) ONLY=1 ;;
        *) echo "usage: $0 [stable|experimental] [--build-only]" >&2; exit 2 ;;
    esac
done
say() { printf '\n== %s\n' "$*"; }
no() { echo "$*" >&2; exit 1; }
[ "$(uname -sm)" = "Linux x86_64" ] || no "Anthem runs on Linux on an x86-64 PC."
[ "$(id -u)" != 0 ] || no "Run this as your own user, not as root: Anthem, its QEMU and its machines belong to one user."

# ---- packages. What is needed is asked of the tools themselves, not of the package manager, so any distribution will do
missing=()
for p in git cc c++ diff meson ninja cmake pkg-config python3 flex bison; do command -v $p >/dev/null || missing+=($p); done
if command -v pkg-config >/dev/null; then
    for p in glib-2.0 pixman-1 slirp epoxy gbm libdrm vulkan Qt6Widgets Qt6OpenGLWidgets; do pkg-config --exists $p || missing+=("$p (development files)"); done
fi
python3 -c 'import yaml' 2>/dev/null || missing+=("python3 yaml")
rust() { command -v cargo >/dev/null && v=$(rustc --version 2>/dev/null | cut -d' ' -f2) && [ "$(printf '1.89\n%s\n' "$v" | sort -V | sed -n 1p)" = 1.89 ]; }
rust || missing+=("Rust 1.89 or newer")
fw=0; for f in /usr/share/{OVMF,edk2,edk2-ovmf,qemu}; do [ -e "$f" ] && [ -n "$(find -L "$f" -iname 'OVMF_CODE*' -print -quit 2>/dev/null)" ] && fw=1; done
[ $fw = 1 ] || missing+=("UEFI firmware (OVMF)")
if [ ${#missing[@]} -gt 0 ]; then
    printf 'Missing:'; printf ' %s;' "${missing[@]}"; echo
    if command -v pacman >/dev/null; then
        cmd="sudo pacman -S --needed base-devel git meson cmake python-yaml glib2-devel pixman libslirp libepoxy mesa libdrm vulkan-icd-loader vulkan-headers qt6-base edk2-ovmf"
        command -v cargo >/dev/null || cmd+=" rust"
    elif command -v apt-get >/dev/null; then
        cmd="sudo apt-get install git build-essential diffutils meson ninja-build cmake pkg-config flex bison python3-yaml python3-venv libglib2.0-dev libpixman-1-dev libslirp-dev libepoxy-dev libgbm-dev libdrm-dev libvulkan-dev qt6-base-dev ovmf"
        command -v cargo >/dev/null || cmd+=" rustup"
    elif command -v dnf >/dev/null; then
        cmd="sudo dnf install git gcc gcc-c++ diffutils meson ninja-build cmake flex bison python3-pyyaml glib2-devel pixman-devel libslirp-devel libepoxy-devel mesa-libgbm-devel libdrm-devel vulkan-loader-devel qt6-qtbase-devel edk2-ovmf"
        command -v cargo >/dev/null || cmd+=" cargo"
    else
        no "Install these with your distribution's package manager, then run this again."
    fi
    echo "This installs them:  $cmd"
    [ -t 0 ] || exit 1
    read -rp "Run it now? [y/N] " a; [ "$a" = y ] || [ "$a" = Y ] || exit 1
    $cmd
    if ! rust; then
        command -v rustup >/dev/null || no "Rust is older than 1.89 here. Install rustup (https://rustup.rs), run: rustup default stable, then run this again."
        rustup default stable
    fi
fi
[ -r /dev/kvm ] && [ -w /dev/kvm ] || no "/dev/kvm can't be opened. Turn on virtualization (VT-x or AMD-V) in the firmware set-up; if it is on: sudo usermod -aG kvm $USER, log out and in, and run this again."

say "Anthem's QEMU";  "$HERE/build.sh"
say "Anthem";         (cd "$HERE/host" && cargo build --release)
cmake -S "$HERE/gui" -B "$HERE/gui/build" -DCMAKE_BUILD_TYPE=Release && cmake --build "$HERE/gui/build" -j"$(nproc)"
"$HERE/install.sh"
[ $ONLY = 0 ] || exit 0
A=$HOME/.local/bin/anthem
say "macOS"
"$A" setup run channel="$CHANNEL"
name="macOS"; [ "$CHANNEL" = stable ] || name="macOS Experimental"
id=$(echo "$name" | tr 'A-Z ' 'a-z-')
"$A" status "$id" >/dev/null 2>&1 || "$A" create "$name" system=desktop
"$A" start "$id"
echo "macOS is starting; the first start takes 2 to 4 minutes to the login window. Opening Anthem's window (later: \"Anthem\" in the menu)."
setsid "$HOME/.local/bin/anthem-gui" --show "$id" >/dev/null 2>&1 < /dev/null &
