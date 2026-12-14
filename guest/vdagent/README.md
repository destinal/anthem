# anathema-vdagent: an experiment

The guest's end of QEMU's `qemu-vdagent` channel, for a macOS guest: QEMU sends the host pointer as a position on
the display it is over, and this program turns that into pointer input in the guest. It was written to reach a
second display, which a tablet cannot (macOS puts every absolute pointer on the main display).

**State: it does not solve that.** What was seen with macOS 27.3 on 2026-12-14:

- The channel works: with `-chardev qemu-vdagent,id=vda,mouse=on` and a `virtserialport` named
  `com.redhat.spice.0`, the guest has `/dev/cu.com.redhat.spice.0`, and the agent gets every move with its display.
- Posted events (`CGEventPost`) are dropped: they need accessibility approval, and `tccd` on an Anathema system
  cannot tell who is asking ("Failed to fetch responsible file descriptor").
- `CGWarpMouseCursorPosition` moves the cursor on every display and needs no approval, but makes no move events,
  and clicks from a virtual HID device then land where the HID system thinks the pointer is.
- A virtual absolute HID pointer (`IOHIDUserDeviceCreateWithProperties`, which this version uses) works on the main
  display with moves, clicks and drags, and is mapped onto the main display only, like the tablet.

What is left to try: a virtual relative mouse steered towards the target, or fixing accessibility approval.
VMware Fusion, Parallels and Apple's Virtualization framework all give a macOS guest one display.

Build (on Linux, with zig and a macOS SDK), then sign in the guest with the entitlement it needs:

    zig cc -target x86_64-macos.11.0 --sysroot $SDK -F /System/Library/Frameworks -std=c11 -O2 \
        -o anathema-vdagent anathema-vdagent.c -framework CoreGraphics -framework CoreFoundation -framework IOKit
    codesign -s - -i net.summyt.anathema.vdagent --entitlements ent.plist -f anathema-vdagent   # in the guest

`ent.plist` has one key, `com.apple.developer.hid.virtual.device`, true. It runs in the user's session.
