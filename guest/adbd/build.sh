#!/bin/sh
# Builds nocry-adbd for macOS on x86_64, on Linux, with zig's C compiler and the macOS headers and libSystem stubs zig
# carries: no SDK, nothing fetched.
#
#   M27AOT=/path/to/m27aot ./build.sh      ->  nocry-adbd beside this script (the file Anthem carries)
#
# m27aot (Anathema's tools/m27/aot) signs it ad hoc: zig's linker signs nothing for x86_64.
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
export ZIG_LOCAL_CACHE_DIR="$out/cache"
# (relative names and no debug information: the file must not tell where it was built)
zig cc -target x86_64-macos.11.0 -std=c11 -O2 -g0 -s -Wall -Wextra -Wshadow -Wstrict-prototypes -Wmissing-prototypes \
    -o "$out/nocry-adbd" src/*.c
"${M27AOT:?set M27AOT to the path of m27aot, which signs the program}" --sign "$out/nocry-adbd" --ident nocry-adbd
install -m 755 "$out/nocry-adbd" nocry-adbd
rm -r "$out"
