# QEMU recipes for a macOS 27 guest

Devices that stock QEMU already has and that macOS 27.3 already has drivers for. Neither is a patch to QEMU: each
is a few command-line options, plus what the Anathema image needs to carry.

| recipe | QEMU device | Apple's driver (27.3 KDK) | what it gives you |
|---|---|---|---|
| [Host folder sharing](#host-folder-sharing-virtio-fs) | `vhost-user-fs-pci` + `virtiofsd` | `AppleVirtIOFS`, inside `AppleVirtIO.kext` | A host folder mounted in the guest: copy builds and test files in without rebuilding the disk image. |
| [Panic reporting](#panic-reporting-pvpanic) | `pvpanic` (ISA, ACPI `QEMU0001`) | `ApplePVPanicISA`, in `ApplePVPanic.kext` | QEMU learns of a kernel panic directly: it pauses the guest and QMP says `guest-panicked`. No reading of the serial log. |
| [Host-guest sockets](#host-guest-sockets-vsock) | `vhost-vsock-pci` | `AppleVirtIOSocket`, inside `AppleVirtIO.kext` | `AF_VSOCK` stream sockets between host and guest with no network: a channel for test harnesses and tools. |
| [Keyboard, tablet and mouse](#keyboard-tablet-and-mouse-virtio-input) | `virtio-keyboard-pci`, `virtio-tablet-pci`, `virtio-mouse-pci` | `AppleVirtIOInput`, inside `AppleVirtIO.kext` | Input without the USB controller. |
| [Kernel debugging over the network](#kernel-debugging-over-the-network-kdp) | `virtio-net-pci` + a UDP forward | `AppleVirtIONetwork` as the KDP link | Apple's own kernel debugger protocol, the one a real PC would use over Ethernet: kernel memory and registers from a stopped kernel. |

Tested with macOS 27.3 (26C5056a) under KVM on a Linux host, QEMU v11.1.4.

**In Anthem** the first four are settings of a machine, and Anthem writes the QEMU options below itself
(`anthem qemu-args ID` shows them): `share=FOLDER` (with `share_tag`), `pvpanic=on` with `on_panic`, `vsock=on`,
`input=virtio` or `input=virtio-mouse`. The recipes say what those settings do underneath and what the guest has
to carry. Kernel debugging over the network is not a setting yet: it needs the options below through `qemu_args`
and `forward`, and the test-only guest changes its section names.

## Host folder sharing (virtio-fs)

### Host

[virtiofsd](https://gitlab.com/virtio-fs/virtiofsd) serves the folder (packaged as `virtiofsd` on Debian and
Arch; tested with 1.15). It can run as your user, without root:

    virtiofsd --socket-path=/run/user/$UID/vfs.sock --shared-dir=$HOME/share --sandbox none --cache auto \
      --xattr --xattrmap ':map::user.macos.:' \
      --translate-uid squash-guest:0:$(id -u):4294967295 --translate-gid squash-guest:0:$(id -g):4294967295 \
      --translate-uid squash-host:0:501:4294967295 --translate-gid squash-host:0:20:4294967295 &

Why each option is there:

- `--sandbox none`: an unprivileged virtiofsd cannot set up its namespace sandbox.
- `--translate-uid/gid squash-guest:...`: an unprivileged virtiofsd cannot create files as other users. Without
  this, every write from the guest (as root or as the user) fails with "Operation not permitted". With it, every
  file the guest creates belongs to you on the host.
- `--translate-uid/gid squash-host:...`: host files appear in the guest as uid 501, gid 20 (staff), the first
  macOS user.
- `--xattr --xattrmap ':map::user.macos.:'`: macOS uses extended attributes everywhere (`com.apple.quarantine`,
  `com.apple.TextEncoding`, ...). Without `--xattr` they fail with ENOSYS. Linux only accepts namespaced names, so
  without the map they fail with EOPNOTSUPP. With the map, `com.apple.quarantine` is stored as
  `user.macos.com.apple.quarantine` on the host. Linux allows no `user.*` attributes on symlinks, so `cp -R` warns
  "could not copy extended attributes" for each symlink; the link itself is copied.

### QEMU

vhost-user needs guest RAM to be shared memory. Add, with the same size as `-m`:

    -m 6G -object memory-backend-memfd,id=mem,size=6G,share=on -machine memory-backend=mem \
    -chardev socket,id=vfs,path=/run/user/$UID/vfs.sock -device vhost-user-fs-pci,chardev=vfs,tag=host

`vhost-user-fs-pci` is a modern-only VirtIO device, so it needs the QEMU built with
[the PCI capabilities fix](https://github.com/destinal/anthem-qemu/commit/b350c79) (see the
[README](../README.md#virtio-for-a-macos-guest)). Start virtiofsd first; restarting it means restarting the VM.

### Guest

Nothing to build: `AppleVirtIO.kext` (already in the kext collection of an Anathema image with VirtIO) matches the
device and shows the tag (`ioreg` class `AppleVirtIOFS`, property `AppleVirtIOFSTag`), and the image's own
`mount_virtiofs` (`/System/Library/Filesystems/virtiofs.fs`) has an x86_64 slice:

    sudo mkdir -p /Volumes/host && sudo mount_virtiofs host /Volumes/host

### What was seen

Headless guest (1 and 4 vCPUs):

- mount in 14 ms
- 64 MiB read with matching SHA-256, about 79 MB/s uncached
- 256 MiB written, byte-identical on the host, about 70 MB/s
- 2,985 small files copied and verified, about 130 files/s on 1 vCPU
- rename, mkdir, chmod, hard and symbolic links, `flock`
- programs run straight from the share
- host edits visible at once
- xattrs round-trip
- umount and remount work
- no errors in the guest log

Desktop guest: TextEdit opened a file from the share and saved an edit (temporary file, rename and its xattrs all
landed on the host). Not tested: Finder browsing the share, long soak runs, DAX.

## Panic reporting (pvpanic)

### QEMU

    -device pvpanic,events=1 -action panic=pause

- `events=1` matters. QEMU's default offers every event (7 on v11.1.4). `ApplePVPanic` reads the offered events
  at panic time and sends "crash loaded" whenever it is offered, falling back to "panicked" otherwise. QEMU only
  logs a "crash loaded" event (`GUEST_CRASHLOADED`): no pause, no `guest-panicked` status. Offering only
  "panicked" makes the driver send it.
- `-action panic=pause` keeps the guest's memory and registers for a look (or `dump-guest-memory`);
  `shutdown`, `exit-failure` and `none` are the other choices.

A test harness then asks QMP:

    {"execute": "query-status"}   ->   {"return": {"status": "guest-panicked", ...}}

or waits for the `GUEST_PANICKED` event.

### Guest

The kext collection has to carry the driver, and two Anathema fixes are needed:

- `com.apple.driver.ApplePVPanic` linked in. It is a small kext from the 27.3 KDK that needs only the IOKit and
  libkern KPIs. The driver also has an MMIO variant for Apple's arm64 virtual machines, unused here.
- [summythq/anathema#130](https://github.com/summythq/anathema/pull/130): `ApplePVPanicISA::start` takes the
  device only if its I/O range is tagged `kIOACPIIOSpace` (`getTag() & 1`), as Apple's ACPI platform tags it.
  `AnathemaACPIPlatform` tagged no ranges, so the device (`PEVT`, `QEMU0001`, port 0x505) was published and no
  driver attached.
- [summythq/anathema#129](https://github.com/summythq/anathema/pull/129): without it, any panic with a kext frame in
  its backtrace faulted inside XNU's panic log writer and recursed until the machine reset. The platform panic
  hook that `ApplePVPanic` uses runs after the log, so it was never reached.

### What was seen

The test was a headless guest with all three in place and a known reproducible panic: a legacy `virtio-serial-pci`
with MSI-X makes `AppleVirtIOConsole` fault when the line opens. That panic produced:

- one panic, no nesting, and a complete panic log through the in-memory stackshot
- QEMU paused, with QMP reporting `guest-panicked`

Clean boots were otherwise unchanged.

Triggers that do *not* work on a release 27.3 kernel, for anyone looking for a test switch: dtrace's `panic()`
(destructive actions are refused with SIP on), and QMP `inject-nmi` (with `debug=0x14e` the NMI is only counted,
`machdep.misc.nmis`).

## Host-guest sockets (vsock)

### QEMU

    -device vhost-vsock-pci,guest-cid=42

- The CID has to be unique among the host's running VMs; the host itself is CID 2.
- The host needs `/dev/vhost-vsock` (module `vhost_vsock`). It is a modern-only device, so it needs the
  [capabilities-fixed](https://github.com/destinal/anthem-qemu/commit/b350c79) QEMU.

### Guest

Nothing to build: `AppleVirtIOSocket` attaches by itself, and `AF_VSOCK` is 40 on macOS. Its `struct sockaddr_vm`
is Linux's with a leading length byte: `svm_len`, `svm_family`, a 16-bit reserved field, `svm_port`, `svm_cid`.

One setting matters, the guest's vsock receive space:

    sysctl -w net.vsock.recvspace=262144     # default 524288

With the default, a stream from a Linux host socket that uses the default buffer (256 KiB) stops for good after
exactly 256 KiB:

- xnu's `vsock_soreceive` sends a credit update only once the reader is within one packet (64 KiB) of the space it
  last advertised, 512 KiB.
- The Linux host never sends more than its own socket buffer. The two never meet.

Either lower the guest's receive space as above (Anathema's boot-fix script does that at every boot) or raise the
host socket's `SO_VM_SOCKETS_BUFFER_SIZE` to 512 KiB or more. Guest-to-host streams, and request/response traffic,
are not affected: each guest packet carries the credit along.

### What was seen

Headless guest, host side in Python (`socket.AF_VSOCK`), guest side a 20-line Perl script:

- connections in both directions
- with the setting: 512 MiB host-to-guest, every byte counted by the guest
- guest-to-host at about 247 MB/s
- without it: the 256 KiB stall, whatever the guest's `SO_RCVBUF` or read size

## Keyboard, tablet and mouse (virtio-input)

### QEMU

    -device virtio-keyboard-pci -device virtio-tablet-pci [-device virtio-mouse-pci]

These are modern-only devices, so they need the [capabilities-fixed](https://github.com/destinal/anthem-qemu/commit/b350c79) QEMU.

### Guest

`AppleVirtIOInput` attaches to each device and names its type from the device. QEMU's tablet comes up as
`Trackpad`, its mouse as `Mouse` and its keyboard as `Keyboard`. Each publishes an `IOHIDInterface`, but nothing
used those interfaces:

- In the kernel, `IOHIDEventDriver`'s keyboard and pointer personalities match only an interface carrying
  `HIDDefaultBehavior`. USB HID devices get that property from their own personality (`IOUSBHostHIDDevice`,
  "Generic Keyboard"); the `AppleVirtIOInput*` personalities do not have it.
- In user space, the DriverKit HID driver that would take these interfaces does not run in Anathema's images.

Anathema's kext collection build adds `HIDDefaultBehavior = ""` to the three `AppleVirtIOInput*` personalities.
`IOHIDEventDriver` then attaches to each interface, and WindowServer opens them.

### What was seen

Desktop guest with only the virtio devices, no USB input:

- the tablet moved the pointer to the expected place and clicked
- the keyboard typed into TextEdit (spell check underlined the text)
- the relative mouse moved the pointer
- Cmd-S saved the file

Not tried: scrolling, and trackpad gestures (QEMU has no way to send them).

Buttons: `AppleVirtIOInput` gives BTN_RIGHT to the middle button and BTN_MIDDLE to the secondary click. Anthem's
QEMU has `macos-buttons=on` on `virtio-tablet-pci` and `virtio-mouse-pci`, which sends the two swapped, and Anthem
sets it for `input=virtio` and `input=virtio-mouse` where the QEMU has it. With it a right click is
`rightMouseDown`; without it, `otherMouseDown` (button 2). Side and extra buttons and the horizontal wheel reach
nothing: the HID report `AppleVirtIOInput` makes for the guest has five buttons, X, Y and a vertical wheel only.

### Driving them from QMP

`input-send-event` without `device` routes each event to the one device of its kind: keys to the keyboard,
absolute moves to the tablet, relative moves to the mouse. Avoid giving `device` with `-display none`: QEMU v11.1.4
then exits at once with "Property 'qemu-fixed-text-console.device' not found".

## Kernel debugging over the network (KDP)

QEMU's own gdbstub (`-gdb tcp::1234`) is the better tool in a VM:
- it works from the first instruction (firmware, loader, early kernel);
- it works with the kernel wedged and interrupts off, and has hardware watchpoints;
- it needs nothing from the guest.

KDP is what debugging looks like on a real PC, where there is no gdbstub, and it is worth having working before
that is needed. In a VM it takes two guest changes that are **test-only** and that Anathema does not ship.

### QEMU

    -netdev user,id=n0,hostfwd=udp:127.0.0.1:41139-:41139 -device virtio-net-pci,netdev=n0

If the guest also has the [pvpanic](#panic-reporting-pvpanic) device, use `-action panic=none`. Entering the
debugger runs the same platform hook as a panic, so `pause` freezes the VM before it can answer.

### Guest

- **The link.** `AppleVirtIONetwork` implements the polled send and receive the kernel debugger uses and attaches
  itself as `IOKernelDebugger` (`IOPrimaryDebugPort`), so the virtio NIC is the KDP link without any work.
- **Boot argument.** `debug=` with `DB_NMI` (0x4) makes an NMI enter the debugger.
- **The kernel must know it is in a VM.** XNU's `NMIInterruptHandler` enters the debugger on an injected NMI only
  when it is `virtualized`, that is, when CPUID.1:ECX bit 31 is set. Anathema's early CPUID hook clears that bit, so
  this needs a test build that leaves it. With it, `kern.hv_vmm_present` is 1, and that changes behaviour across
  the whole image.
- **SIP must allow the kernel debugger** (`CSR_ALLOW_KERNEL_DEBUGGER`, 0x8, passed as `boot_args.csrActiveConfig`
  with `kBootArgsFlagCSRActiveConfig`). Without it the kernel treats a debugger entry like a panic: it writes the
  panic log and stackshot, then reboots. **This relaxes SIP: test machines only.**

### Connecting

    (qemu) nmi                          # or QMP {"execute": "inject-nmi"}
    kdp.py --kernel KERNEL info str version read version 48 regs 0

The serial console shows "Debugger called: <requested by NMI>", then "Waiting for remote debugger connection.".

- **Client.** lldb's `kdp-remote` is the usual client, but on Linux (lldb 23.1.5) it never sends a packet: it hangs
  before it opens a socket. This repository has a small Python client, [`tools/kdp.py`](tools/kdp.py).
  It runs `info`, `read ADDR|SYMBOL LEN`, `str`, `regs [CPU]`, then disconnects, which resumes the kernel.
- **Protocol notes:**
  - The two reply ports in `KDP_CONNECT` are in network byte order; every other field is little-endian.
  - The kernel replies to the address the request came from, at those ports.
  - Within a session it checks sequence numbers ("kdp: bad sequence 99 (want 1)" on the console).

### What was seen

Headless guest, test stick with both changes:
- the NMI stopped the kernel and the client connected at once
- KDP protocol 12, 4 CPUs, the kernel version string and UUID
- the `version` symbol read from kernel memory
- CPU 0's registers (`rip` in `machine_idle`)
- a disconnect that resumed the guest in the same boot

Not tried: breakpoints, kernel core dumps over the network, and lldb's KDP from macOS.
