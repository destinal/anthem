#!/usr/bin/env bash
# Builds Anthem's QEMU: QEMU 11.1.4 with Anthem's changes (the emulated network cards and the fixes macOS guests
# need), from the destinal/anthem-qemu fork at a pinned commit, for x86-64 guests on KVM. The fork's branch
# anthem/v11.1.4 has one commit per device or fix on top of QEMU's v11.1.4 tag (qemu/README.md lists them).
#
# usage: build.sh            build (first run: fetch the pinned commit, configure)
#        build.sh --clean    throw the QEMU tree and the build away first
# Work folder: $ANTHEM_WORK (default ~/anthem-work).  Result: <work>/qemu/build/qemu-system-x86_64, where
# `anthem` looks for it (anthem where --tools), with qemu-img and the keyboard maps VNC needs.
# Needs: git, a C compiler, meson, ninja, glib2, pixman, libslirp (the guests' network); GTK 3 for QEMU's own
# window (qemu_window=on); the spice-protocol headers for the qemu-vdagent channel, where installed.
# ANTHEM_CONFIGURE: more options for QEMU's configure.  QEMU_URL, QEMU_COMMIT: another fork or commit.
set -euo pipefail
WORK=${ANTHEM_WORK:-$HOME/anthem-work}/qemu
QEMU_TAG=v11.1.4   # the QEMU release the fork's branch anthem/$QEMU_TAG starts from
QEMU_URL=${QEMU_URL:-https://github.com/destinal/anthem-qemu.git}
QEMU_COMMIT=${QEMU_COMMIT:-48b6d3c8c1b6567eb99befa80d060bc3e4047052}

[ "${1:-}" = --clean ] && rm -rf "$WORK/src" "$WORK/build"
mkdir -p "$WORK/src"
cd "$WORK/src"
[ -d .git ] || git init -q
if [ "$(git rev-parse -q --verify HEAD 2>/dev/null)" != "$QEMU_COMMIT" ]; then
    # a tree from before the fork had the patches applied as changes of its own; this would lose them
    [ -z "$(git status --porcelain 2>/dev/null)" ] || { echo "$WORK/src has changes of its own (a tree from the patch days?): build.sh --clean" >&2; exit 1; }
    git fetch -q --depth 1 "$QEMU_URL" "$QEMU_COMMIT"
    git checkout -q --detach FETCH_HEAD
    echo "QEMU at $QEMU_COMMIT"
fi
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
