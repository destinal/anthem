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
# For gpu=virtio-3d (virtio-gpu with Venus: Vulkan forwarded to the host's GPU): epoxy, gbm, libdrm and the Vulkan
# loader (its pkg-config file); virglrenderer itself is built here from source (MIT, pinned) into <work>/virgl.
# ANTHEM_3D=off leaves it out (QEMU is then built as before, without virtio-gpu-gl).
# ANTHEM_CONFIGURE: more options for QEMU's configure.  QEMU_URL, QEMU_COMMIT: another fork or commit.
set -euo pipefail
WORK=${ANTHEM_WORK:-$HOME/anthem-work}/qemu
QEMU_TAG=v11.1.4   # the QEMU release the fork's branch anthem/$QEMU_TAG starts from
QEMU_URL=${QEMU_URL:-https://github.com/destinal/anthem-qemu.git}
QEMU_COMMIT=${QEMU_COMMIT:-9f5237bbb0f57bc23b8b5955e589cccace2aa2ea}
VIRGL_URL=https://gitlab.freedesktop.org/virgl/virglrenderer.git
VIRGL_TAG=virglrenderer-1.3.0   # Venus; QEMU 11.1's async fences need >= 1.1.2
VIRGL=${ANTHEM_WORK:-$HOME/anthem-work}/virgl
HERE=$(cd "$(dirname "$0")" && pwd)

[ "${1:-}" = --clean ] && rm -rf "$WORK/src" "$WORK/build" "$VIRGL"

# ---- virglrenderer with Venus, for virtio-gpu-gl (gpu=virtio-3d); QEMU finds it by pkg-config and an rpath
three_d=()
if [ "${ANTHEM_3D:-on}" != off ]; then
    # built again when the tag or the patch changes
    stamp="$VIRGL_TAG $(sha256sum "$HERE/qemu/virglrenderer-plain-queue-sync-fences.patch" | cut -d' ' -f1)"
    if [ "$(cat "$VIRGL/prefix/anthem-virgl" 2>/dev/null)" != "$stamp" ]; then
        rm -rf "$VIRGL/src" "$VIRGL/build" "$VIRGL/prefix"
        git clone -q --depth 1 -b "$VIRGL_TAG" "$VIRGL_URL" "$VIRGL/src"
        # the render server's fences plain, not sync-fd exportable: NVIDIA wakes waits on exportable fences only
        # every ~10 ms (a guest's per-frame submits cap near 290 fps); QEMU never asks for fence fds
        git -C "$VIRGL/src" apply "$HERE/qemu/virglrenderer-plain-queue-sync-fences.patch"
        meson setup "$VIRGL/build" "$VIRGL/src" --prefix="$VIRGL/prefix" --libdir=lib --buildtype=release -Dvenus=true
        ninja -C "$VIRGL/build" install
        echo "$stamp" > "$VIRGL/prefix/anthem-virgl"
    fi
    export PKG_CONFIG_PATH=$VIRGL/prefix/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}
    three_d=(--enable-virglrenderer --enable-opengl "--extra-ldflags=-Wl,-rpath,$VIRGL/prefix/lib")
fi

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
# configure again when the options change (a build from before gpu=virtio-3d gets virglrenderer this way)
opts="--target-list=x86_64-softmmu --enable-kvm --enable-slirp --enable-vnc --disable-docs --disable-werror ${three_d[*]} ${ANTHEM_CONFIGURE:-}"
if [ ! -f "$WORK/build/build.ninja" ] || [ "$(cat "$WORK/build/anthem-configure" 2>/dev/null)" != "$opts" ]; then
    rm -rf "$WORK/build"; mkdir -p "$WORK/build"
    # shellcheck disable=SC2086  # ANTHEM_CONFIGURE is a list of options
    (cd "$WORK/build" && "$WORK/src/configure" --target-list=x86_64-softmmu --enable-kvm --enable-slirp --enable-vnc \
        --disable-docs --disable-werror "${three_d[@]}" ${ANTHEM_CONFIGURE:-})
    echo "$opts" > "$WORK/build/anthem-configure"
fi
cd "$WORK/build"
# (the keyboard maps: -vnc does not start without the one it is told, en-us by default)
ninja qemu-system-x86_64 qemu-img $(ninja -t targets all | sed -n 's|^\(pc-bios/keymaps/[a-z-]*\):.*|\1|p' | sort -u)
echo "built $WORK/build/qemu-system-x86_64"
# gpu_priority=high: the launcher that gives Venus's render server CAP_SYS_NICE (anthem install-qemu installs it,
# root-owned, with virglrenderer's render server beside it)
if [ ${#three_d[@]} -gt 0 ]; then
    ${CC:-cc} -O2 -Wall -o "$WORK/build/anthem-render-server" "$HERE/qemu/render-server-launch.c"
    echo "built $WORK/build/anthem-render-server (anthem install-qemu puts it in place, for gpu_priority=high)"
fi
