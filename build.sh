#!/usr/bin/env bash
# Builds Anthem's QEMU: one pinned QEMU release with the changes in qemu/patches/, for x86-64 guests on KVM.
#   0001  an emulated Intel Wi-Fi 6 AX200 (-device iwl-ax200), for testing Wi-Fi drivers without a card
#   0002  PCI capabilities linked in ascending order: macOS finds a modern VirtIO device's capabilities only
#         then (stock QEMU links them from the highest offset down, and Apple's walk over them never ends)
#
# usage: build.sh            build (first run: fetch QEMU, apply the patches, configure)
#        build.sh --clean    throw the QEMU tree and the build away first
# Work folder: $ANTHEM_WORK (default ~/anthem-work).  Result: <work>/qemu/build/qemu-system-x86_64, where
# `anthem` looks for it (anthem where --tools), with qemu-img and the keyboard maps VNC needs.
# Needs: git, a C compiler, meson, ninja, glib2, pixman, libslirp (the guests' network); GTK 3 for QEMU's own
# window (qemu_window=on); the spice-protocol headers for the qemu-vdagent channel, where installed.
# ANTHEM_CONFIGURE: more options for QEMU's configure.  QEMU_URL: where to clone QEMU from.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
WORK=${ANTHEM_WORK:-$HOME/anthem-work}/qemu
QEMU_TAG=v11.1.4
QEMU_URL=${QEMU_URL:-https://gitlab.com/qemu-project/qemu.git}

[ "${1:-}" = --clean ] && rm -rf "$WORK/src" "$WORK/build"
mkdir -p "$WORK"
[ -d "$WORK/src/.git" ] || git clone -q --depth 1 -b "$QEMU_TAG" "$QEMU_URL" "$WORK/src"
cd "$WORK/src"
[ "$(git describe --tags --exact-match 2>/dev/null)" = "$QEMU_TAG" ] || { echo "$WORK/src is not QEMU $QEMU_TAG (build.sh --clean)" >&2; exit 1; }
for p in "$HERE"/qemu/patches/*.patch; do
    if git apply --check -R "$p" 2>/dev/null; then
        echo "already applied: $(basename "$p")"
    else
        git apply "$p" || { echo "$(basename "$p") does not apply (changes of your own in $WORK/src? build.sh --clean)" >&2; exit 1; }
        echo "applied: $(basename "$p")"
    fi
done
if [ ! -f "$WORK/build/build.ninja" ]; then
    mkdir -p "$WORK/build"
    # shellcheck disable=SC2086  # ANTHEM_CONFIGURE is a list of options
    (cd "$WORK/build" && "$WORK/src/configure" --target-list=x86_64-softmmu --enable-kvm --enable-slirp --enable-vnc \
        --disable-docs --disable-werror ${ANTHEM_CONFIGURE:-})
fi
cd "$WORK/build"
# (the keyboard maps: -vnc does not start without the one it is told, en-us by default)
ninja qemu-system-x86_64 qemu-img $(ninja -t targets all | sed -n 's|^\(pc-bios/keymaps/[a-z-]*\):.*|\1|p' | sort -u)
echo "built $WORK/build/qemu-system-x86_64"
