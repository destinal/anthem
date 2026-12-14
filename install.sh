#!/usr/bin/env bash
# Installs what was built (build.sh, cargo, cmake: see the README) for one user, without root:
#   <prefix>/bin/anthem, <prefix>/bin/anthem-gui, a menu entry and the icon.
# usage: install.sh [--prefix DIR]     (default ~/.local; its bin has to be on your PATH)
#        install.sh --uninstall [--prefix DIR]
# QEMU is not copied: `anthem` finds it in the work folder (<work>/qemu/build, where build.sh puts it).
# Machines and the work folder are never touched, by installing or by uninstalling.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
PREFIX=$HOME/.local; UNINSTALL=0
while [ $# -gt 0 ]; do
    case $1 in
        --prefix) PREFIX=$2; shift 2 ;;
        --uninstall) UNINSTALL=1; shift ;;
        *) echo "usage: $0 [--uninstall] [--prefix DIR]" >&2; exit 2 ;;
    esac
done
BIN=$PREFIX/bin; APPS=$PREFIX/share/applications; ICONS=$PREFIX/share/icons/hicolor/256x256/apps
FILES=("$BIN/anthem" "$BIN/anthem-gui" "$APPS/anthem.desktop" "$ICONS/anthem.png")
if [ $UNINSTALL = 1 ]; then
    rm -f "${FILES[@]}"
    echo "removed from $PREFIX (machines and the work folder are untouched)"
    exit 0
fi
CLI=$HERE/host/target/release/anthem; GUI=$HERE/gui/build/anthem-gui
[ -x "$CLI" ] || { echo "not built yet: $CLI ((cd host && cargo build --release))" >&2; exit 1; }
[ -x "$GUI" ] || { echo "not built yet: $GUI (cmake -S gui -B gui/build -DCMAKE_BUILD_TYPE=Release && cmake --build gui/build -j)" >&2; exit 1; }
mkdir -p "$BIN" "$APPS" "$ICONS"
# (install: a new file put in place, so a running program keeps the one it was started from)
install -m 755 "$CLI" "$BIN/anthem"
install -m 755 "$GUI" "$BIN/anthem-gui"
install -m 644 "$HERE/gui/packaging/anthem.png" "$ICONS/anthem.png"
sed "s|^Exec=.*|Exec=$BIN/anthem-gui|" "$HERE/gui/packaging/anthem.desktop" > "$APPS/anthem.desktop"
command -v update-desktop-database >/dev/null && update-desktop-database -q "$APPS" || true
echo "installed: $BIN/anthem, $BIN/anthem-gui, a menu entry \"Anthem\""
case ":$PATH:" in *":$BIN:"*) ;; *) echo "note: $BIN is not on your PATH" ;; esac
"$BIN/anthem" where --tools | sed -n 2p
