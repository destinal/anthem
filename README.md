# Anthem

> **Unfinished development branch.** The new windows and passthrough settings are being built here; things may be
> missing or broken. The released version is on [main](https://github.com/destinal/anthem).

Virtual machines running macOS 27 on a Linux PC, made and run with a few clicks or a few commands. Anthem is to
[Anathema](https://github.com/summythq/anathema) what a virtual machine manager is to a hypervisor: Anathema makes
macOS 27 start on ordinary x86-64 hardware (its own UEFI loader, Apple's kernel, 27's userspace recompiled to
x86-64); Anthem turns that into machines you can create, configure, start, look into and throw away, on QEMU with KVM.

It is made for people who develop for Anathema: testing a kernel extension, trying a device model, reading a panic,
passing a real device through. Everything the window does, the `anthem` command does too, with JSON where a program
wants to read it, so scripts and AI agents can drive it.

**State: early.** What is here was started and seen working on one Linux computer (see "What works"). Releases are source
only: you build Anthem yourself (see "Build").

## What works

Seen on 2026-12-14, Linux (KVM), QEMU 11.1.4 with this repository's patches, a macOS 27.3 disk built with Anathema.
A macOS that `anthem setup` makes from Anathema's released parts has fewer drivers: no 3D (no Metal), no emulated laptop, no
Wi-Fi card. Anthem offers its machines only the settings that do something there; what is said of those three below was seen
with a disk and a stick from an Anathema checkout.

- **Machines.** `anthem create` makes a machine from an existing system disk and stick. By default its disk is an
  overlay: the image it was made from is never written to. `anthem start` boots it to the macOS desktop in the
  background; `stop`, `pause`, `suspend`, `resume`, `status` (JSON), `logs`, `screenshot`, `qmp` (any QEMU machine-protocol
  command), `qemu-args` (the command line, nothing started).
- **Settings** with checks and defaults (`anthem settings`): processors, memory, disk controller, graphics card
  (standard VGA, or VirtIO GPU with several displays: two were seen), input devices, network and forwarded ports, an
  emulated Wi-Fi card, sound, a shared folder (virtio-fs), vsock, pvpanic and what happens on a kernel panic, QEMU's
  gdb stub, extra QEMU arguments. What a setting needs inside the guest is done by Anthem after each start (the
  shared folder mounted, vsock's buffer set): `status` shows it under "guest".
- **The screen** (`screen=native`, the default for every machine that has not set `screen=vnc`): QEMU shows the
  machine on its D-Bus display, and Anthem's window takes the picture straight from it - with `gpu=virtio-3d` as the
  graphics card's own buffer (a dma-buf drawn as a texture, nothing copied by the processor, and a guest's full-screen
  program scanned out directly); with `gpu=std` and `gpu=virtio` as pixels QEMU shares with the window. The machine's
  VNC sockets stay for everything else (viewers, scripts, `anthem screenshot`'s fallback): QEMU's own VNC beside the
  D-Bus display, or with `gpu=virtio-3d` served by the machine's run from the same display. `screen=vnc`, a QEMU
  without the D-Bus display, or `qemu_window=on` show it over VNC as before; the run's log says which and why
  (`screen: ...`). Measured and seen: [docs/gpu-3d.md](docs/gpu-3d.md#the-screen).
- **A laptop** (`laptop=on`, seen on 2026-12-15): a battery, a power adapter, a lid, a sleep button, a screen whose
  brightness macOS sets and a touchpad, changed while the machine runs from its Laptop page or with `anthem laptop`.
  See "A laptop" below for what macOS does with them.
- **Into the guest**, with no adb program and no network needed: `anthem adb ID` (a root shell, or a command with
  its exit status), `push`, `pull`, `ls`, `wait ID adb`. These need Anthem's helper in that macOS, which `anthem setup`
  puts in only when asked (`helper=on`, see "A first machine"). `console` (the kernel's serial console) and
  `wait ID off|panic` work without it. The stock `adb` works beside it on the machine's port. There is no
  authentication: the port is on 127.0.0.1 only.
- **Sticks built for a machine's settings**: `anthem engine set checkout=... work=...` names an Anathema checkout
  and what its pipeline left; `anthem stick ID build` then builds the stick the settings need (AnathemaFB for
  gpu=virtio, the Wi-Fi driver for wifi=ax200) in under a minute and puts it in the machine. The checkout is read,
  never written to. It needs Anathema's work of December 2026, which is on the branch `dev` of
  [destinal/anathema](https://github.com/destinal/anathema/tree/dev) until it is upstream.
- **Which macOS**: the one Anathema's newest release is for. `anthem versions` lists it beside what earlier versions of
  Anthem set up here; a machine knows the build of its disk and of its stick, and a pair that differs is said before it is
  built or started.
- **macOS as Anathema's installer makes it** (`anthem setup`, and the window's first page): Anathema's published
  installer is downloaded and its signature checked, macOS is downloaded from Apple after you have read Apple's licence
  and typed your agreement, and Anathema's own engine puts the system disk together on this computer. No compiler and
  no checkout. macOS itself is always downloaded from Apple to this computer. Apple's Kernel Debug Kit (the kernel and
  Apple's drivers) is not: Anathema's installer downloads it from a copy on GitHub that is not Apple's, and checks it
  against a fixed checksum. Anthem never contains or shares any of this.
  Seen on 2026-12-28 with Anathema 0.1.4 and macOS 26C62, from an empty folder to the desktop, on a busy computer with 20
  threads (three set-ups, 12 of the threads used): preparing 25 to 33 minutes, the disk 6 to 11. Apple's download, 10.1 GB, took
  about 3 minutes on a fast line; stopped in the middle, it went on where it was. 26 GB stay. Not seen: an installation by
  hand to its end (`system=installer` starts to the installer's first page).
- **What earlier versions of Anthem set up** from an Anathema checkout, in 14 steps, is still used: those machines start,
  resume and are deleted as before, their sticks can be built anew (`anthem engine`, `anthem stick`), and new ones are made
  with `anthem create NAME system=desktop macos=26C62`. A set-up of that kind that was not finished is not gone on with:
  Anthem says so, sets macOS up afresh, and leaves the old files where they are.
- **`anthem doctor`** checks this computer: KVM, processor, memory, disk, QEMU, firmware, and what only some
  settings need.

Known not to work: with wifi=ax200 the card and its driver come up (macOS has a Wi-Fi port), but joining the
simulated network failed in the one try made. The pointer reaches the first display only, unless the machine has a
relative mouse and the pointer is grabbed.

- **The window** (`gui/`, Qt 6 Widgets): the machines on the left; the chosen one's Overview, Screen (the live
  display, with keyboard and mouse), Laptop (for one with `laptop=on`), Settings (made from the same catalogue as `anthem settings`) and Logs; a window
  per machine; a New machine dialog. Seen on X11, and (the screen as a GL view, since the D-Bus display) on Wayland
  with KDE Plasma at a fractional scale. The wheel does not scroll in the guest yet.
  Set-up has a page of its own there: the steps with their times, a progress bar with an estimate, what the steps
  say, each licence to read with the agreement to type, stop and go on. It runs as a job that goes on when the
  window is closed. Seen from the first click to the desktop of the machine made at the end.

Not there yet, in the order planned: terminals, files and logs as panes of a machine's window (being built);
kernel debugging as a setting (KDP); kernel extensions of one's own per machine; pages for PCI and USB passthrough
in the window (the commands are there: "PCI and USB passthrough").

## Build

In one go, from nothing to the first machine (it names the packages that are missing and asks before it installs them with sudo;
`start.sh experimental` takes Anathema's next version instead):

    git clone https://github.com/destinal/anthem && anthem/start.sh

The same by hand:

    ./build.sh                               # Anthem's QEMU: fetches destinal/anthem-qemu (QEMU 11.1.4 + Anthem) at a pinned commit, builds
    (cd host && cargo build --release)       # the library and the command line: host/target/release/anthem
    cmake -S gui -B gui/build -DCMAKE_BUILD_TYPE=Release && cmake --build gui/build -j
    gui/build/anthem-gui                     # the window (--show ID: with that machine's window; --start ID: started, too)
    ./install.sh                             # for yourself, without root: ~/.local/bin/anthem and anthem-gui, a menu entry

Needs Linux with KVM (`/dev/kvm`), Rust 1.89 or newer, Qt 6 and CMake for the window, and for QEMU: git, a C compiler, meson, ninja, glib2, pixman,
libslirp, libusb (for USB passthrough), and UEFI firmware (Debian: `ovmf`; Arch: `edk2-ovmf`). `anthem where --tools` says what it found. For `gpu=virtio-3d`
build.sh also builds virglrenderer (pinned, MIT) and needs epoxy, gbm, libdrm and the Vulkan loader's development files
(Debian: `libepoxy-dev libgbm-dev libdrm-dev libvulkan-dev`; Arch: `libepoxy mesa libdrm vulkan-icd-loader`); `ANTHEM_3D=off` leaves it out.

## A first machine

From nothing (72 GB free; 25 to 45 minutes on a PC with 20 threads, and Apple's download of 10 GB):

    anthem doctor
    anthem setup                             # the steps, and how far they are
    anthem setup run                         # asks for your account in macOS and shows Apple's licence, then works
    anthem create "Desktop" system=desktop
    anthem start desktop

A new machine gets its vCPUs and RAM from the host (one vCPU per physical core, up to 8; half of the RAM, 4 to 16 GB) and a
dynamically allocated virtual disk of 128 GB. All three can be chosen, and changed while the machine is powered off:

    anthem resources                         # ranges, defaults and warnings for this host
    anthem setup run disk_size=256G          # the virtual disk size of the machines made from this set-up
    anthem create "Big" system=desktop cpus=6 memory=12G disk_size=512G
    anthem set big cpus=8 memory=16G
    anthem disk big size=1T                  # larger only; the guest extends its APFS container at the next start

Without the helper (below) macOS does not extend its container by itself: `anthem disk big` then prints the one command to run
in Terminal.

Nothing that asks for no password is put into macOS by itself. `helper=on` (a tick in the window, off by default) adds
Anthem's helper ([guest/adbd](guest/adbd/README.md)), a command line inside macOS as its administrator without a password:

    anthem setup run helper=on

With it Anthem copies files in and out (`anthem push`, `pull`, `adb`), shared folders open by themselves, and the clock is right
after a pause. Any program and any user of this computer can then do anything in that macOS; other computers can't reach it.
Without it those three are missing. The helper, the account and its password are chosen before macOS is set up. A finished
set-up is not changed any more; Anthem says so if you ask for something else. For a macOS with other choices, set it up in a work
folder of its own (72 GB free again), and name that folder each time you use it:

    ANTHEM_WORK=~/anthem-second anthem setup run helper=on
    ANTHEM_WORK=~/anthem-second anthem-gui

A machine starts only on the system disk it was made from. If that disk is gone or was replaced, Anthem says so and doesn't start it.

Anathema's own parts (translator, drivers, graphics) come from its release page. To build them on your computer instead
(1 to 2 hours longer, 12 GB more disk space during set-up; the programs it needs are named before anything starts):

    anthem setup run parts=build                      # commit e58b6b412 of github.com/destinal/anathema
    anthem setup run parts=build checkout=DIR         # your own copy; it is only read
    anthem setup run parts=build source=URL commit=HASH [drivers=URL]   # another repository, one commit of it

That commit, of the branch Anathema 0.2.0 is developed in, is the one this version of Anthem was tried with; Anathema's own
repository doesn't have it. The drivers come from commit 8885f7c02 of github.com/destinal/anathema-drivers, the one that commit
names. The window looks first whether it can be reached and built here, and says why where it can't. What you choose
yourself stays.

There are two release channels. **Stable** (the default) is Anathema's final releases. **Experimental** is previews of the next
version from the fork it is developed in, signed with a key of their own that Anthem accepts in this channel only:

    anthem setup channel                              # both channels, and what is set up of each
    anthem setup run channel=experimental             # sets up the newest preview and keeps the choice
    anthem setup channel stable                       # back; nothing is deleted

Each channel has a system disk of its own (`release` and `experimental` in Anthem's work folder), so both can be set up side by side,
each with its own disk space. A machine stays with the channel it was created from. As long as no preview is published that this
version of Anthem has a key for, the experimental channel builds Anathema 0.2.0 on your computer from the public source (commit
above). Only the companion app and the licence texts come from the newest final release. That takes 1 to 2 hours
longer than Stable, needs 84 GB of free disk space instead of 72 and asks for Apple's licence for the macOS SDK in addition.

Before a release is set up, Anthem reads Anathema's signed list of withdrawn releases. A withdrawn one is refused, and without
a list that can be checked nothing is set up.

Or install macOS yourself, as on a real PC, in a machine with an empty disk and Anathema's installer in a USB port:

    anthem setup run get                     # only the installer
    anthem create "By hand" system=installer
    anthem start by-hand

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

New machines from Anathema 0.2.0 on have `gpu=auto`: VirtIO GPU with 3D on hosts where it is proven (AMD so far), else VirtIO
GPU 2D; `anthem status` says which one a machine runs with. A machine running with 3D cannot be suspended, `gpu=virtio` can.
Where QEMU fails to start with 3D, it runs with virtio-gpu 2D and Anthem shows what QEMU said; 3D is tried again at the next
power-on. `gpu=std` ignores `resolution` and `displays`.

3D (experimental): the same VirtIO GPU with Vulkan passed through to this computer's graphics card (Venus). Linux
guests with Mesa's Venus driver use it now, and macOS guests whose system disk was made with Anathema's Vulkan package
(docs/gpu-3d.md; `anthem engine` lists `vulkan` when the checkout can). `anthem doctor` says which Vulkan driver
a machine would get (`gpu_vulkan`). `anthem screenshot` takes QEMU's screendump, or reads the picture over VNC with a
QEMU whose screendump has no GL yet:

    anthem set linux gpu=virtio-3d                    # gpu_vulkan=auto: the graphics card's driver, never lavapipe
    anthem start linux

High-priority GPU queues for a guest's Vulkan (`gpu_priority=high`, off by default) need a root-owned launcher
that gives virglrenderer's render server CAP_SYS_NICE; `anthem install-qemu` installs it with sudo (what that allows
and why it is built so: docs/gpu-3d.md):

    anthem install-qemu --dry-run                   # the commands it would run with sudo
    anthem install-qemu
    anthem set linux gpu_priority=high

### A laptop

For a machine with a stick from an Anathema checkout (a macOS from `anthem setup` has no laptop drivers):

    anthem set desktop laptop=on gpu=virtio
    anthem stick desktop build               # Anathema's laptop drivers (M27_LAPTOP), in a checkout that has them
    anthem start desktop
    anthem laptop desktop                    # how it is: charge, adapter, lid, brightness (--json for a program)
    anthem laptop desktop charge=5 ac=off    # 5 % left, unplugged
    anthem laptop desktop lid=closed charge=40
    anthem laptop desktop auto=on speed=60   # drains and charges by itself, an hour in a minute
    anthem laptop desktop brightness-up      # a key; also brightness-down, sleep, power, tap, tap2 (a right click)

What it is left with is what it starts with the next time. It needs a QEMU with the laptop devices, which
build.sh makes: any other is refused at the start, with what it lacks. `laptop_battery`, `laptop_lid`, `laptop_backlight` and `laptop_touchpad` leave a part
out; `battery_design`, `battery_full` and `battery_cycles` say how worn the battery is.

What macOS 27.3 does with it today:

- The charge, the adapter and the lid show within a second or two, the time left after one to two minutes on
  battery. It is right at any `speed`: the battery then tells macOS that it gives so many times as much power.
- On battery macOS does not believe a charge that goes up. Anthem therefore plugs the adapter in for a quarter of a
  second after such a change, and macOS estimates the time left anew.
- The guest sets the backlight level; on the host it is read-only, and the window dims the display to match. The
  brightness keys work, the slider in System Settings and Control Centre has no effect yet. The level is 0 while
  the display sleeps ("display off").
- Closing the lid is noticed and does not put macOS to sleep; the sleep and power buttons do nothing yet.
- A battery that was taken out stays in the menu bar with its last charge.
- The touchpad moves the pointer, clicks and scrolls as a mouse would. macOS does not see a trackpad: no gestures
  with more fingers.

### Tweaking a test machine

    anthem tweak dev                         # the stick it starts from, its boot args, whether the guest logs in by itself
    anthem tweak dev bootargs+=cpus=1        # with the machine off: a boot arg on its stick (same name: replaced)
    anthem tweak dev bootargs-=cpus=1        # taken out again (bootargs-=cpus: every cpus=)
    anthem tweak dev autologin=off           # with it running, over adb: the login window from its next start
    anthem tweak dev autologin=on            # back on; the first time with --password-stdin (the account's password)
    anthem set dev stick_writable=on         # starts from a writable copy of its stick, which keeps what the guest writes

The boot args are the words of `anathema/xargs.txt` on the stick's FAT file system (mtools). The stick a machine
starts from is `stick.img`, which the guest cannot change: what it writes there is gone at the next stop. With
`stick_writable=on` it starts from `stick-writable.img` instead, a copy of `stick.img` made at the next start or
tweak (a reflink on btrfs, XFS and bcachefs, which takes no room until written; a plain copy elsewhere, and Anthem
says which). Boot args then go onto the copy, and `stick.img` stays as it was built. `anthem tweak dev stick=fresh`
makes the copy again; `anthem stick dev build` writes a new `stick.img` and leaves the copy alone (a start says so).

Autologin is set inside the guest as Anathema's `--test-autologin` sets it (loginwindow's `autoLoginUser`,
`autoLoginUserScreenLocked`, `/etc/kcpassword`), so it needs the guest's adb daemon (systems set up with
`helper=on` have it, and those of earlier versions of Anthem). `/etc/kcpassword` gives the password away to whoever reads it: test machines only. Off keeps it as
`/var/db/anthem-kcpassword` (root only), so that on needs no password again.

`anthem help` lists every command; `anthem settings` every setting with what it needs.

### PCI and USB passthrough

    anthem pci dev                           # the host's PCI devices: IOMMU group, driver, what speaks against it
    anthem pci attach dev 0000:03:00.0       # from the next power-on, with its whole IOMMU group
    anthem usb dev                           # the host's USB devices, by port
    anthem usb attach dev 1-4                # to the running machine at once
    anthem usb attach dev 0403:6001 --any-port --at-power-on    # by vendor and product, at each power-on
    anthem usb detach dev 1-4

**PCI** needs the IOMMU on (VT-d or AMD-Vi in the firmware setup; `anthem doctor` checks it). At power-on the devices
are bound to `vfio-pci`, at power-off each goes back to the driver it had. Refused, with the reason: the GPU that
drives the host's display or is in use, a controller with a disk that is mounted, swap or part of a volume, bridges,
and whatever shares an IOMMU group with one of these. Attached only once you accept a warning (`--accept CODE`): the
network card with the default route or an interface that is up, the boot GPU, controllers with your keyboard or
mouse, Bluetooth, disks not in use. All of it is looked at again at each power-on. All of the guest's RAM is locked in the
host's memory for as long, and the machine can't be suspended.

**USB** goes to a running machine at once. A device unplugged from the host and plugged in again has to be attached
again. Needs a QEMU built with libusb.

**Root.** Binding a driver, the rights of `/dev/vfio/GROUP` or of a USB device file, and the limit of locked memory
need it. Anthem runs one short script for that (`host/core/src/passthrough.sh`, part of the program) with `pkexec`: polkit asks
for the administrator's password at every power-on of a machine with PCI devices, and for a USB device your user
may not open. The dialog names `/bin/sh`, as nothing is installed that could give it another name. The script
stays until the machine's run ends, then gives everything back: also when QEMU, Anthem or the window was killed.
Nothing is installed setuid, no file under `/etc` is written; the `vfio-pci` module stays loaded until the
host restarts. It is not asked for when the devices are on `vfio-pci` already with rights for your user and
enough lockable memory; such devices are left on `vfio-pci`. Without polkit: `ANTHEM_ELEVATE="sudo"` names
the program that runs the script instead.

### Pausing and suspending

Two ways to put a running machine aside without losing what it is doing. Never stop its QEMU with a signal
(`kill -STOP`): its window then hangs, and whoever closes it loses the machine.

    anthem pause dev on                      # the light pause: QEMU holds the guest still
    anthem pause dev off                     # ... and lets it go on
    anthem suspend dev                       # its whole state to its folder, its QEMU ended
    anthem resume dev                        # back where it was (a start does the same)

| | `pause ID on` | `suspend ID` |
| --- | --- | --- |
| Processor | none (the guest's processors are stopped) | none: QEMU has ended |
| Memory | all of the guest's, still held | none; the state file takes up to the guest's memory on disk |
| Window | stays open and answers; the screen stands still | closes; `resume` opens it again, on the same screen |
| Takes | a moment, either way | 1 s per GiB or so of memory in use, either way (8 GiB macOS: 15-20 s out, 5 s in) |
| Survives | nothing: a stop, a crash or a reboot of this computer ends it | a reboot of this computer, as long as the folder and the disks stay |
| For | a minute or two: a breakpoint, a look at the screen | longer: the memory is wanted for something else, the test goes on tomorrow |

A suspend saves the guest with QEMU's migration to a file (`suspend/state.mig` in the machine's folder: mapped-ram,
as large as the memory with holes where it was never written) and ends the run; `anthem list` and `status` say
`suspended`, and `status` says when, how large and whether its disks have changed since. What the guest had
written to a drive QEMU keeps only for the run (the stick without `stick_writable`, the disk with
`disk_writes=discard`) is copied next to it first, and the resumed run goes on writing there: it is thrown away
at the stop after the resume, as it would have been. The resume starts QEMU with the command line the machine
was suspended with (settings changed meanwhile are there from the next start after a stop), reads the state
back, lets the guest go on unless it was paused, sets the guest's clock (it stood still meanwhile) over adb, and
the adb line comes back by itself. The suspend is done by the machine's run, so a window or terminal closed in
the middle of it does not leave the guest held still.

What refuses a suspend, before the guest is touched: a PCI or USB device of the host that is attached, 3D graphics (`gpu=virtio-3d`, or `gpu=auto` where it took 3D), a `share`, a USB network card (QEMU cannot
save these), and anything QEMU itself cannot save (said as QEMU says it; the guest then goes on as it was). The
VirtIO sound card and the emulated Wi-Fi card (`wifi=ax200`, `ax201`, with the simulated access points and the
guest's association and keys) are saved by Anthem's QEMU from the pin that has the fork's `anthem/suspend-state`
on; with an older build `sound=virtio` is refused by QEMU and a Wi-Fi card comes back reset. Set them off with the machine off. A resume is
refused when a disk, the stick or the UEFI variables were written to since the suspend (their size, time and
first bytes are kept): the saved guest would damage them. While a machine is suspended its stick cannot be built
or tweaked and its laptop not changed. `anthem stop ID --discard` throws the saved state away (as pulling the
plug at the moment of the suspend); `anthem delete` removes it with the machine.

### Priority on this computer

QEMU's threads run at nice 0, as most programs do, whatever the program that started the machine runs at:

    anthem set dev priority=10               # this machine's QEMU behind the rest (-20..19; default: the global one)
    anthem defaults priority=5               # every machine without a priority of its own
    anthem defaults priority=default         # back to 0

`anthem status` says it under "priority": what it is to be, where that comes from, and what QEMU runs at now.
Some systems set it otherwise: ananicy-cpp (CachyOS and others turn it on) has a rule for `qemu-system-x86_64`,
type `Heavy_CPU`, that sets nice 9 and I/O best-effort 7 within a second or two of QEMU's start, once. A
machine's run looks at QEMU's threads every two seconds and sets back any that differ (its I/O priority then
follows the nice value again), and its launch log (`anthem logs ID launch`) says once that it did. Anthem does not
change the system's rules; to keep ananicy-cpp out of it, take its rule out of
`/etc/ananicy.d/00-default/Tools/qemu.rules` (a package update may put it back). Below 0 needs the right to raise
priority (`ulimit -e`, limits.conf).

## Which macOS

`anthem setup` makes the macOS that Anathema's newest release is for. Earlier versions of Anthem set up builds of macOS from an
Anathema checkout, each beside the others; what they made is still used, under the system's build (`sw_vers -buildVersion`):

    anthem versions                                      # what there is here
    anthem create "Final" system=desktop macos=26C62     # another machine on what was set up then
    anthem engine macos=26C62                            # the checkout its sticks are built with
    anthem set final macos=26C5056a                      # its stick from another build than its disk: Anthem says what that means
    anthem stick final build

Anathema's loader patches one kernel at fixed addresses, so a checkout is for one build. Where it says its builds itself
(`tools/m27/r273/pipeline/builds.conf`), it is believed. Without `macos=` the one set up first is meant, or the one `anthem versions
default BUILD` names. 26C5056a is in `<work>/engine` and `<work>/system`, every other build in `<work>/macos/<build>`, the newest in
`<work>/release`.

## How it is built

| Part | What it is |
| --- | --- |
| `host/core` | the library: machines and their settings, the QEMU command line, starting and supervising, QEMU's machine protocol, adb and the terminal, the engine, this computer's checks |
| `host/ffi` | the library's C interface, for the window |
| `gui` | the window: Qt 6 Widgets on that interface |
| `host/cli` | `anthem`, the command line; its `run` is what a started machine is, a process of its own, so machines go on running when the terminal or window that started them is closed |
| `qemu/`, `build.sh` | the changes to QEMU, applied to one pinned release, and what was learned about QEMU's own devices with macOS: [qemu/README.md](qemu/README.md) |
| `guest/adbd` | Anthem's helper inside macOS, only in a system whose owner asked for it |
| `guest/vdagent` | an experiment: the guest's end of QEMU's vdagent channel |
| `docs/DESIGN.md` | what Anthem is meant to become, and why it is laid out this way |

A machine is a folder (`<work>/machines/<id>/`) with `machine.json`, its disk, its stick and its UEFI variables.
Its QEMU runs with `TMPDIR` set to the folder's `tmp/`: the temporary overlays of drives QEMU throws away at the
stop (the stick, and the disk with `disk_writes=discard`), deleted while open and as large as what the guest writes,
are there on the disk, not in `/tmp`, which is a tmpfs in memory on many systems (`lsof -p QEMU | grep deleted`).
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
