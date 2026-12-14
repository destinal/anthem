# Anthem

Virtual machines running macOS 27 on a Linux PC, made and run with a few clicks or a few commands. Anthem is to
[Anathema](https://github.com/summythq/anathema) what a virtual machine manager is to a hypervisor: Anathema makes
macOS 27 start on ordinary x86-64 hardware (its own UEFI loader, Apple's kernel, 27's userspace recompiled to
x86-64); Anthem turns that into machines you can create, configure, start, look into and throw away, on QEMU with KVM.

It is made for people who develop for Anathema: testing a kernel extension, trying a device model, reading a panic,
passing a real device through. Everything the window does, the `anthem` command does too, with JSON where a program
wants to read it, so scripts and AI agents can drive it.

**State: early.** What is here was started and seen working on one Linux computer (see "What works"). There is no
window yet and no release to download.

## What works

Seen on 2026-12-14, Linux (KVM), QEMU 11.1.4 with this repository's patches, a macOS 27.3 disk and stick built with
Anathema:

- `anthem create` makes a machine from an existing system disk and stick. By default its disk is an overlay: the
  image it was made from is never written to.
- `anthem start` boots it to the macOS desktop in the background; `stop`, `pause`, `resume`, `status` (JSON),
  `logs`, `screenshot`, `qmp` (any QEMU machine-protocol command), `qemu-args` (the command line, nothing started).
- Settings with checks and defaults (`anthem settings`): processors, memory, disk controller, graphics card (standard
  VGA or VirtIO GPU with several displays), input devices, network and forwarded ports, sound, a shared folder
  (virtio-fs), vsock, pvpanic and what happens on a kernel panic, QEMU's gdb stub, extra QEMU arguments.

Not there yet, in the order planned: adb served by Anthem itself and a terminal on the kernel's console; checking
this computer (`doctor`); the window; building the system and the stick from Apple's downloads (the first-run
wizard); kernel extensions per machine; USB and PCI devices of this computer passed to a machine.

## Build

    ./build.sh                               # Anthem's QEMU: fetches QEMU 11.1.4, applies qemu/patches, builds
    (cd host && cargo build --release)       # the library and the command line: host/target/release/anthem

Needs Linux with KVM (`/dev/kvm`), a Rust toolchain, and for QEMU: git, a C compiler, meson, ninja, glib2, pixman,
libslirp, and UEFI firmware (Debian: `ovmf`; Arch: `edk2-ovmf`). `anthem where --tools` says what it found.

## A first machine

With a system disk and a stick from an Anathema build:

    anthem create "Desktop" disk=/path/to/target.qcow2 stick=/path/to/stick.img kind=desktop memory=8G
    anthem start desktop
    anthem screenshot desktop /tmp/desktop.ppm
    anthem status desktop                    # state, ports, sockets, logs
    anthem set desktop gpu=virtio displays=2 # from its next start
    anthem stop desktop

`anthem help` lists every command; `anthem settings` every setting with what it needs.

## How it is built

| Part | What it is |
| --- | --- |
| `host/core` | the library: machines and their settings, the QEMU command line, starting and supervising, QEMU's machine protocol |
| `host/cli` | `anthem`, the command line; its `run` is what a started machine is, a process of its own, so machines go on running when the terminal or window that started them is closed |
| `qemu/`, `build.sh` | the changes to QEMU, applied to one pinned release, and what was learned about QEMU's own devices with macOS: [qemu/README.md](qemu/README.md) |
| `guest/vdagent` | an experiment: the guest's end of QEMU's vdagent channel |
| `docs/DESIGN.md` | what Anthem is meant to become, and why it is laid out this way |

A machine is a folder (`<work>/machines/<id>/`) with `machine.json`, its disk, its stick and its UEFI variables.
The work folder is `$ANTHEM_WORK`, else `~/anthem-work` where that exists, else `~/.local/share/anthem`.

## Where it comes from

Anthem's framework (the machine folders, the detached run, QEMU's machine protocol, the shape of the command line)
comes from [scribbler](https://github.com/destinal/scribbler), an emulator for Klipper 3D printers by the same
author, GPL-2.0-or-later. The way macOS is started, and the QEMU settings it needs, come from work on
[Anathema](https://github.com/summythq/anathema) (MIT).

## Apple's software

This repository contains no Apple code, firmware or images. macOS is licensed by Apple for use on Apple-branded
hardware. What you do with Anthem is your responsibility.

## Licence

GPL-2.0-or-later, see `LICENSE`. The patches in `qemu/patches` are changes to QEMU and carry QEMU's licence
(GPL-2.0-or-later).
