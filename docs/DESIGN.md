# Anthem: design

Written 2026-12-14, at the first commit. It says where Anthem is going; the README says what is there.

## What it is for

A developer working on Anathema wants macOS 27 machines the way one has Linux machines in a virtual machine manager:
several of them, each with its own disk and devices, made in a minute, started in the background, reachable by a
shell, thrown away when broken. And wants to reach under them: choose the kernel extensions a machine starts with,
add one being written, attach a device model or a real PCI or USB device, read the kernel's console, catch a panic,
attach a debugger.

Two kinds of people use it: those who already have an Anathema checkout and builds, and those who have nothing yet.
The first point Anthem at what they have. The second are taken through it by a wizard.

## Principles

- **Everything is a command.** The window is one front end, `anthem` the other, on the same library. Every command
  that reports has `--json`. A program (a script, an AI agent) can do anything a person can.
- **One list of settings.** `settings.rs` is the only place a setting is described: its values, default, help and
  what it needs. The command line's checks and help, `anthem settings --json` and the window's pages come from it.
- **A machine is a folder.** Plain files, readable and movable. The image a machine was made from is not written to
  unless asked.
- **A started machine is its own process** (`anthem run ID`), detached from whatever started it. Whether a machine
  runs is told by a lock that process holds, not by guessing from sockets.
- **Say what was seen.** No claim that something works unless it was started and seen. Errors say what to do.
- **No Apple software in the repository**, and none downloaded without the user reading and accepting Apple's
  licence themselves.

## Parts, built or planned

1. **Machines** (built): create from a disk and a stick, settings, start, stop, pause, suspend and resume (the whole state to a file), status, logs, screenshot, QMP.
2. **Reaching the guest** (built): adb through the VirtIO console served by the run itself (scribbler's adb link
   and adb client: shell, push, pull, ls), a terminal on the kernel's console, waiting for a state
   (`anthem wait ID adb|off|panic`), and what settings need done inside the guest after each start (guest.rs).
   Devices whose state changes while the guest runs (a laptop's battery, lid ...: laptop.rs): QEMU holds the state,
   every program changes it there, and the machine's run writes down what it is, for the windows and the next start.
3. **This computer** (built, `anthem doctor`): KVM and its permissions, the processor, memory, disk space, QEMU and
   whether it is Anthem's own, firmware, virtiofsd, /dev/udmabuf, /dev/vhost-vsock, the IOMMU for PCI passthrough.
4. **The window**: Qt Widgets on the library through a C interface, as scribbler's. The list of machines on the
   left, the chosen one's pages on the right (Overview, Screen, Settings, Console, adb, Files, Logs), a window per
   machine. The screen at first through the machine's local VNC socket (a socket file in its run folder, no
   network) or QEMU's own window; later through QEMU's D-Bus display, which passes frames as shared memory and has
   a channel per display.
5. **Systems and sticks**: what a machine is made from. Built: the engine as a checkout the user names or one
   set-up clones; a machine's stick built for its settings (`anthem stick ID build`); and set-up itself
   (`anthem setup`, setup.rs), which runs Anathema's tools and pipeline steps in `<work>/system` with licences,
   progress and tidying, and makes the system disk machines are overlays on.
   - Each *version* of macOS has its own of all this, side by side (versions.rs, README "Which macOS"): a checkout's
     loader fits one kernel.
   - The *engine* is an Anathema checkout: one the user already has, or one Anthem clones. Its pipeline does the
     work; Anthem runs it, shows its progress and keeps its results.
   - A *library* of Apple's downloads, kept on disk once fetched and verified, so new systems are built without
     downloading again. Fetched only after the user has read and accepted Apple's licence.
   - A *system* is a translated macOS tree (the one-time translation of 27's userspace). Where the user's Anathema
     already has one, Anthem uses it in place.
   - A machine's *disk* is made from a system (desktop or headless); its *stick* is built for the machine: the
     loader, the kernel, the kext collection with the drivers its settings need.
6. **Drivers per machine**: the kernel extensions on a machine's stick as a list one can change (`anthem kext`):
   Anathema's, Apple's, and a folder of one's own being developed, rebuilt into the stick at the next start.
7. **Devices of this computer**: USB devices handed to a machine, PCI passthrough (VFIO) with the checks it needs.
8. **Debugging**: QEMU's gdb stub, the kernel's own debugger (KDP), panic capture with the log kept, a report
   bundle with private details taken out.

## Settings and the recipes

qemu/RECIPES.md is the specification of the settings: for each device it says which QEMU options it takes, what
this computer has to have and what the guest has to carry. A setting is those three made automatic: the options in
qemu.rs, the need in settings.rs (checked before a start, and by doctor), the driver as a switch of the stick build
(engine.rs), and what is left to do in the running guest in guest.rs. A new device is first a recipe, tried by
hand, then a setting.

## The released system in a machine

`anthem setup` (host/core/src/release.rs) runs `anathema-core` out of Anathema's signed release: `fetch`, `build`,
`write-stick`, each with its JSON lines. What comes out is what the installer puts on a PC; the differences are the
machine's, not the system's:

| | A PC | A machine of Anthem |
|---|---|---|
| Boot | its disk's own boot partition | the same: no stick, so no stick settings either |
| Disk, network, sound | what is in it | NVMe, Intel e1000e, HDA: the released system has drivers for them; VirtIO is used once the engine can put Apple's driver in |
| Drivers | chosen by the PC's devices | what the engine takes without being told of a device (it must not look at the host) |
| Root shell (`adb=on`) | none | none unless asked for: `helper=on` puts Anthem's own daemon ([guest/adbd](../guest/adbd/README.md)) in, root without a password for every program and user of this computer. Without it (the default): `adb=off`, so no `anthem adb`, push, pull, file browser, `wait adb`, mounting of the shared folder or clock set after a resume |
| Login | asks for the password | the same; the autologin tick is there when the engine can do it |
| The volume's making | in the installer | the same steps here; the inputs are deleted before the disk is written |
| Where it is written | a disk, or a partition beside another system | a whole disk image. The engine's `--target` (a partition) needs root, so it isn't offered |
| Language, region, keyboard | asked by the installer | not passed to the engine: macOS starts with its defaults |
| Virtual disk | the whole drive | 128 GB unless `disk_size=` says otherwise; see below |
| Processors used | all | two fewer than there are (32 at most), so the desktop stays usable |
| A broken network | the installer tries again for a while | the step stops after 60 s without data and keeps what is there; starting set-up again goes on from it |

`ANTHEM_RELEASE_FROM`, `_MEDIA` and `_TEST_KEY` are for tests: only in debug builds and with `--cfg anthem_test`.
`ANTHEM_PREVIEW_FROM` and `ANTHEM_PREVIEW_TEST_KEY` are the same for the experimental channel.

### Disk space and time

Measured on 2026-12-29 on one PC (20 threads, 18 used, other work beside it, Apple's 10 GB from a local copy), each from an empty
folder. The engine writes the volume from its entry lists (`--image-from entries`), so there is never a second copy of the tree:

| | Anathema 0.1.5 | Preview of 0.2.0 |
|---|---|---|
| Installer | 8 s | 3 s |
| Preparing | 1539 s (load 30 to 55) | 936 s (load 10 to 45) |
| The disk | 440 s | 390 s |
| Most disk space used | 67.2 GB | 68.6 GB |
| What stays | 26 GB | 26 GB |

The most is used while the volume is written and what it is made from is still there. `NEEDS_GB` (72 GiB, 77 GB) is that and a margin.

0.2.0 built here (`parts=build`), the whole of it on 2026-12-30 on the same PC, load above 10: the parts 6386 s, Apple's download 234 s,
preparing 2304 s, the disk 478 s; 82.7 GB (77 GiB) at the most, 28.5 GB stay. Another time the parts took 4260 s.
`parts::NEEDS_GB` (12 GiB) is what that is more than `NEEDS_GB`, with a margin.

### Release channels

host/core/src/release/channel.rs. A channel is a release page and a key: Stable is github.com/summythq/anathema with Anathema's
release key, Experimental github.com/destinal/anathema with a key of its own (`EXPERIMENTAL_KEY`; None until there is one, and until
then the channel builds the pinned commit of 0.2.0 here, as `parts=build` does). Neither key is tried in the other channel, so whoever signs previews can't sign something that Stable
takes, and a release copied to the fork's page is refused there too. There is no unsigned preview.

| | Stable | Experimental |
|---|---|---|
| Tag | `installer-v0.1.5` | `installer-v0.2.0-preview.1`, or `installer-v0.2.0` |
| First line of SHA256SUMS | `version: 0.1.5` | `version: 0.2.0-preview.1`: the tag's, so an older preview can't be passed off as a newer one |
| Marked as a preview by GitHub | not taken | taken |
| Image | `anathema-online-installer-0.1.5-x86_64.img.zst` | `anathema-online-installer-0.2.0-preview.1-x86_64.img.zst` |
| Folder, `macos` of its machines | `release` | `experimental` |

`<work>/channel` keeps the choice. A set-up job is told its channel (`macos=release|experimental`) and stays with it.
A preview's system calls itself 0.2.0 inside macOS. Anathema's updater there takes only a higher version, signed with the
release key: it refuses the final 0.2.0, which has to be set up in the stable channel, with new machines.

### Virtual disk size

A set-up system is one image; each machine made from it has a qcow2 overlay whose virtual size may be larger. The size is
chosen at set-up (`anthem setup run disk_size=256G`, the default of the machines made from it), for one machine
(`anthem create ... disk_size=256G`), or later while the machine is powered off (`anthem disk ID size=300G`). It is
dynamically allocated: the host's storage holds what the guest has written, and a size above the free space on the host is a
warning, not an error.

Growing is two steps (host/core/src/vdisk.rs). The host enlarges the qcow2 and moves the backup GPT to the new last sector,
in the overlay only: the base image is not written to. The guest then extends its APFS container
(`diskutil apfs resizeContainer <store> 0`): with `adb=on` Anthem runs that at the next start, without it `anthem disk`
prints the command to run once in Terminal. The file `disk-grow` in the machine's folder says that this is still to be done.
A smaller size is refused: APFS would have to be shrunk from inside first, and a mistake costs the guest's data.

Tried with Anathema 0.2.0's system (macOS 27.3): 80 GB at set-up, 260 GB at creation, then 300 GB; it booted from the disk each
time, and the running system extended its container from 85.9 to 321.6 GB (diskutil's units) in 22 seconds, volumes verified before and after.

The lowest size is 64 GB. Measured with the same system: 29 GB are in use once an account exists and its desktop is open, and
`diskutil apfs resizeContainer` gives 31.3 GB as the container's minimum. With the container shrunk to 48 GB it started, logged
in and had 19 GB free 10 minutes after its start, with no swap (6 GB of RAM); no apps were installed there. The rest up to 64 GB is for
swap, files and apps.

### vCPUs and RAM of a new machine

host/core/src/resources.rs, from the host's physical cores and RAM:

| | New machine | Warning above |
|---|---|---|
| vCPUs | one per physical core, an even number, 2 to 8 | the physical cores; the CPU threads |
| RAM | half of the host's, an even number, 4 to 16 GB | three quarters of the host's RAM (4 GB stay for the host at least) |

| Host | vCPUs | RAM |
|---|---|---|
| 4 cores, 8 GB | 4 | 4 GB |
| 6 cores, 16 GB | 6 | 8 GB |
| 8 cores, 32 GB | 8 | 16 GB |
| 16 cores, 64 GB | 8 | 16 GB |

Physical cores and not CPU threads: two vCPUs on one core share it, and the host's desktop needs time too. 16 GB at most: the
guest's file cache fills any RAM it has, and the host does not get it back while the machine runs. Whoever wants more sets
`cpus=` and `memory=`: nothing is refused, `anthem create`, `set` and `resources` say what is too much. The values are written into
the machine's `machine.json` when it is created, so existing machines keep theirs, also on another host. `anthem resources` and
`anthem_resources_json` give the ranges, defaults and warnings to a user interface.

## PCI and USB passthrough

`hostdev.rs` reads the host's devices from sysfs and judges them (refusals, warnings; its tests use made-up `/sys`
trees), `passthrough.rs` keeps what a machine has in `machine.json` (`pci`, `usb`) and hands it over, `passthrough.sh`
is the only part run as root.

- The program that starts the machine runs the script, since the password dialog belongs to it. The script's standard
  input is a pipe whose other end the machine's run inherits: its closing is the end of the run, whatever ended it, and
  the script's sign to give the devices back. It moves itself out of the starter's cgroup.
- The kernel blocks an unbind from `vfio-pci` while a QEMU has the group open: the script waits for that first.
- The limit of locked memory is raised for the run's process only (`prlimit`), which its QEMU inherits: RAM + 1 GiB.
- USB device files are opened by the program that starts the machine or attaches the device, and given to QEMU over its monitor (`add-fd`), so the rights
  of the file are changed only until it is open.
- The program text goes to `pkexec` as an argument, so no file the user can write is run as root.

### Graphics card of a new machine

`gpu=auto`: virtio-gpu with 3D where the host's Vulkan driver is proven with macOS (AMD so far), else virtio-gpu 2D, else the
standard VGA; chosen at each start, never a reason not to start. Only for a system whose AnathemaFB takes a virtio-gpu by itself
(0.2.0 on); the catalogue's default stays `std`, so existing machines keep theirs. With 3D a machine cannot be suspended. Measurements
and what is not tested: [gpu-3d.md](gpu-3d.md#the-default-of-new-machines-gpuauto).

An AMD host's KVM needs `+topoext,xlevel=0x8000001e` on the Intel CPU model macOS gets (`cpu_model` in qemu.rs): without it the
27.3 kernel panics at its start.

## What comes from where

- From scribbler (GPL-2.0-or-later, same author): the framework named in the README, and later its terminal, adb
  client, file browser, window frame, wizard frame, downloads with resume, host checks and report bundle.
  Dropped: everything about printers and their chips, and nearly all of its QEMU changes (they serve emulated
  processors running in step, which KVM guests do not need).
- From Anathema (MIT): how the guest is started and which QEMU devices macOS drives, learned there; its pipeline as
  the engine. Code taken over keeps its notice.
- New here: the settings catalogue, the QEMU command line for macOS guests, the system and stick management.
