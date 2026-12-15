# Anthem

Virtual machines running macOS 27 on a Linux PC, made and run with a few clicks or a few commands. Anthem is to
[Anathema](https://github.com/summythq/anathema) what a virtual machine manager is to a hypervisor: Anathema makes
macOS 27 start on ordinary x86-64 hardware (its own UEFI loader, Apple's kernel, 27's userspace recompiled to
x86-64); Anthem turns that into machines you can create, configure, start, look into and throw away, on QEMU with KVM.

It is made for people who develop for Anathema: testing a kernel extension, trying a device model, reading a panic,
passing a real device through. Everything the window does, the `anthem` command does too, with JSON where a program
wants to read it, so scripts and AI agents can drive it.

**State: early.** What is here was started and seen working on one Linux computer (see "What works"). There is no
release to download.

## What works

Seen on 2026-12-14, Linux (KVM), QEMU 11.1.4 with this repository's patches, a macOS 27.3 disk built with Anathema:

- **Machines.** `anthem create` makes a machine from an existing system disk and stick. By default its disk is an
  overlay: the image it was made from is never written to. `anthem start` boots it to the macOS desktop in the
  background; `stop`, `pause`, `resume`, `status` (JSON), `logs`, `screenshot`, `qmp` (any QEMU machine-protocol
  command), `qemu-args` (the command line, nothing started).
- **Settings** with checks and defaults (`anthem settings`): processors, memory, disk controller, graphics card
  (standard VGA, or VirtIO GPU with several displays: two were seen), input devices, network and forwarded ports, an
  emulated Wi-Fi card, sound, a shared folder (virtio-fs), vsock, pvpanic and what happens on a kernel panic, QEMU's
  gdb stub, extra QEMU arguments. What a setting needs inside the guest is done by Anthem after each start (the
  shared folder mounted, vsock's buffer set): `status` shows it under "guest".
- **A laptop** (`laptop=on`, seen on 2026-12-15): a battery, a power adapter, a lid, a sleep button, a screen whose
  brightness macOS sets and a touchpad, changed while the machine runs from its Laptop page or with `anthem laptop`.
  See "A laptop" below for what macOS does with them.
- **Into the guest**, with no adb program and no network needed: `anthem adb ID` (a root shell, or a command with
  its exit status), `push`, `pull`, `ls`, `console` (the kernel's serial console), `wait ID adb|off|panic`. The
  stock `adb` works beside it on the machine's port. There is no authentication: the port is on 127.0.0.1 only.
- **Sticks built for a machine's settings**: `anthem engine set checkout=... work=...` names an Anathema checkout
  and what its pipeline left; `anthem stick ID build` then builds the stick the settings need (AnathemaFB for
  gpu=virtio, the Wi-Fi driver for wifi=ax200) in under a minute and puts it in the machine. The checkout is read,
  never written to. It needs Anathema's work of December 2026, which is on the branch `dev` of
  [destinal/anathema](https://github.com/destinal/anathema/tree/dev) until it is upstream.
- **From nothing to a system** (`anthem setup`): 14 steps, each resumable - Anathema fetched and built, Apple's
  macOS 27.3 installer, Kernel Debug Kit and kernel headers downloaded (each only after you have read Apple's
  licence and typed your agreement yourself), the system unpacked, about 1,000 programs recompiled to x86-64,
  installed into a folder, a system disk made. Built from macOS 27 alone: nothing from an older macOS is read or
  put in. Seen in one clean pass on 2026-12-14: 69 minutes on 20 threads, 1,008 programs recompiled and none stood
  in for, and the disk it made started to the desktop. `anthem create NAME system=desktop` then makes a machine in
  a second. Not yet seen: the three downloads through Anthem (that pass used files already here).
- **`anthem doctor`** checks this computer: KVM, processor, memory, disk, QEMU, firmware, and what only some
  settings need.

Known not to work: with wifi=ax200 the card and its driver come up (macOS has a Wi-Fi port), but joining the
simulated network failed in the one try made. The pointer reaches the first display only, unless the machine has a
relative mouse and the pointer is grabbed.

- **The window** (`gui/`, Qt 6 Widgets): the machines on the left; the chosen one's Overview, Screen (the live
  display, with keyboard and mouse), Laptop (for one with `laptop=on`), Settings (made from the same catalogue as `anthem settings`) and Logs; a window
  per machine; a New machine dialog. Seen on X11; not tried on Wayland. The wheel does not scroll in the guest yet.
  Set-up has a page of its own there: the steps with their times, a progress bar with an estimate, what the steps
  say, each licence to read with the agreement to type, stop and go on. It runs as a job that goes on when the
  window is closed. Seen with recorded runs played back; not yet with a real one.

Not there yet, in the order planned: terminals, files and logs as panes of a machine's window (being built);
kernel debugging as a setting (KDP); kernel extensions of one's own per machine; USB and PCI devices of this
computer passed to a machine.

## Build

    ./build.sh                               # Anthem's QEMU: fetches destinal/anthem-qemu (QEMU 11.1.4 + Anthem) at a pinned commit, builds
    (cd host && cargo build --release)       # the library and the command line: host/target/release/anthem
    cmake -S gui -B gui/build -DCMAKE_BUILD_TYPE=Release && cmake --build gui/build -j
    gui/build/anthem-gui                     # the window (--show ID: with that machine's window; --start ID: started, too)
    ./install.sh                             # for yourself, without root: ~/.local/bin/anthem and anthem-gui, a menu entry

Needs Linux with KVM (`/dev/kvm`), a Rust toolchain, Qt 6 and CMake for the window, and for QEMU: git, a C compiler, meson, ninja, glib2, pixman,
libslirp, and UEFI firmware (Debian: `ovmf`; Arch: `edk2-ovmf`). `anthem where --tools` says what it found.

## A first machine

From nothing (about 150 GB free and an hour and a half, most of it unattended):

    anthem doctor
    anthem setup                             # the steps, and how far they are
    anthem setup run                         # asks you to read and accept Apple's licences, then works
    anthem create "Desktop" system=desktop
    anthem start desktop

Or with a system disk and a stick you have from an Anathema build:

    anthem doctor
    anthem create "Desktop" disk=/path/to/target.qcow2 stick=/path/to/stick.img kind=desktop memory=8G
    anthem start desktop
    anthem wait desktop adb                  # until a command runs in the guest
    anthem adb desktop sw_vers
    anthem screenshot desktop /tmp/desktop.ppm
    anthem status desktop                    # state, ports, sockets, logs
    anthem stop desktop

Two displays on a VirtIO GPU need another stick, which the engine builds:

    anthem engine set checkout=/path/to/anathema work=/path/to/its/pipeline/work
    anthem set desktop gpu=virtio displays=2
    anthem stick desktop build
    anthem start desktop

### A laptop

    anthem set desktop laptop=on gpu=virtio
    anthem stick desktop build               # Anathema's laptop drivers (M27_LAPTOP), in a checkout that has them
    anthem start desktop
    anthem laptop desktop                    # how it is: charge, adapter, lid, brightness (--json for a program)
    anthem laptop desktop charge=5 ac=off    # 5 % left, unplugged
    anthem laptop desktop lid=closed brightness=40
    anthem laptop desktop auto=on speed=60   # drains and charges by itself, an hour in a minute
    anthem laptop desktop brightness-up      # a key; also brightness-down, sleep, power, tap, tap2 (a right click)

What it is left with is what it starts with the next time. It needs a QEMU with the laptop devices (the fork's branch
`wip/laptop`; not yet in the commit build.sh builds): any other is refused at the start, with what it lacks. `laptop_battery`, `laptop_lid`, `laptop_backlight` and `laptop_touchpad` leave a part
out; `battery_design`, `battery_full` and `battery_cycles` say how worn the battery is.

What macOS 27.3 does with it today:

- The charge, the adapter and the lid show within a second or two, the time left after one to two minutes on
  battery. It is right at any `speed`: the battery then tells macOS that it gives so many times as much power.
- On battery macOS does not believe a charge that goes up. Anthem therefore plugs the adapter in for a quarter of a
  second after such a change, and macOS estimates the time left anew.
- The brightness keys work; the slider in System Settings and Control Centre does not reach the screen. The
  brightness is 0 while the display sleeps ("display off").
- Closing the lid is noticed and does not put macOS to sleep; the sleep and power buttons do nothing yet.
- A battery that was taken out stays in the menu bar with its last charge.
- The touchpad moves the pointer, clicks and scrolls as a mouse would. macOS does not see a trackpad: no gestures
  with more fingers.

`anthem help` lists every command; `anthem settings` every setting with what it needs.

## How it is built

| Part | What it is |
| --- | --- |
| `host/core` | the library: machines and their settings, the QEMU command line, starting and supervising, QEMU's machine protocol, adb and the terminal, the engine, this computer's checks |
| `host/ffi` | the library's C interface, for the window |
| `gui` | the window: Qt 6 Widgets on that interface |
| `host/cli` | `anthem`, the command line; its `run` is what a started machine is, a process of its own, so machines go on running when the terminal or window that started them is closed |
| `qemu/`, `build.sh` | the changes to QEMU, applied to one pinned release, and what was learned about QEMU's own devices with macOS: [qemu/README.md](qemu/README.md) |
| `guest/vdagent` | an experiment: the guest's end of QEMU's vdagent channel |
| `docs/DESIGN.md` | what Anthem is meant to become, and why it is laid out this way |

A machine is a folder (`<work>/machines/<id>/`) with `machine.json`, its disk, its stick and its UEFI variables.
The work folder is `$ANTHEM_WORK`, else `~/anthem-work` where that exists, else `~/.local/share/anthem`.

## Where it comes from

Anthem's framework (the machine folders, the detached run, QEMU's machine protocol, the adb client and its serial
link, the terminal, the screen client, the shape of the command line) comes from [scribbler](https://github.com/destinal/scribbler), an emulator for Klipper 3D printers by the same
author, GPL-2.0-or-later. The way macOS is started, and the QEMU settings it needs, come from work on
[Anathema](https://github.com/summythq/anathema) (MIT).

## Apple's software

This repository contains no Apple code, firmware or images. macOS is licensed by Apple for use on Apple-branded
hardware. What you do with Anthem is your responsibility.

## Licence

GPL-2.0-or-later, see `LICENSE`. Anthem's changes to QEMU live in the [destinal/anthem-qemu](https://github.com/destinal/anthem-qemu) fork and carry
QEMU's licence (GPL-2.0-or-later).
