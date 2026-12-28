# nocry-adbd: Anthem's helper inside macOS

A small adb daemon (MIT, see `LICENSE`) that runs as root in a macOS guest. Anthem copies files, opens shared folders and
sets the clock through it. It is Anathema's `tools/m27/adbd`, where its tests and the notes on its protocol are.

**It asks for no password.** Whoever reaches it is root in the guest. The set-up puts it into macOS only where the
user ticked "Let Anthem work inside macOS without a password" (`helper=on`), and Anthem offers it on 127.0.0.1 only.

`nocry-adbd` is the built file, which Anthem carries; `M27AOT=/path/to/m27aot ./build.sh` makes the same one again, byte
for byte, with zig on Linux.
