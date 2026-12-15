# Sleep (ACPI S3): how it ends, and VirtIO devices that keep their state

Two commits of [destinal/anthem-qemu](https://github.com/destinal/anthem-qemu/tree/anthem/v11.1.4) (its pull request
#4), both changes to QEMU's own code. GPL-2.0-or-later.

- `c846985`, `hw/acpi/core.c`: **the power button and enabled wake GPEs end S3.** In stock QEMU a `system_powerdown`
  while the guest is suspended is lost; now it always wakes the machine, whatever the guest has enabled. A GPE that
  becomes active while the guest sleeps, and that the guest left enabled for wake, wakes it too. The wake reason is
  left for the guest to read: the GPE's status bit (the suspend well keeps it, so it survives the reset on the way
  out) and WAK_STS, where stock QEMU reports the power button for every wake of this kind.
- `f5d0a47`, `hw/pci/pci.c`, `hw/virtio/virtio-pci.c`: **`keep-on-wakeup`**, a property of every VirtIO PCI device,
  off by default. On, the device keeps its state through S3 instead of being reset. Apple's VirtIO drivers never set a
  device up again after a wake, so without it the disk, network and console of a macOS guest are dead after one. Real
  device models (NVMe, the network cards, HDA, xHCI, VGA) still lose their state, as hardware does.

## Use

    -global ICH9-LPC.disable_s3=0 -global virtio-pci.keep-on-wakeup=on

`disable_s3=1` takes `_S3` out of the ACPI tables: macOS then accepts `pmset sleepnow`, turns display and sound off
and keeps running. A sleeping machine is woken with QMP `system_wakeup`, `system_powerdown` (the power button), the
guest's RTC alarm, or a key on QEMU's PS/2 keyboard; QEMU's USB keyboard cannot wake it. QMP reports the events
`SUSPEND` and `WAKEUP`, and `query-status` says `suspended` in between.

Anthem has no sleep setting yet: add both `-global` options with the machine's `qemu_args`. macOS sleeps only with a
stick that has Anathema's sleep drivers (loader and AnathemaACPIPlatform), which are not on Anathema's main yet.

## Not in the fork

`_PRW` for the laptop's lid and sleep button (so that opening the lid wakes the machine) is on a separate branch, not
in `9e1522d`. Without it the lid cannot wake a guest; see [MODEL-laptop.md](MODEL-laptop.md). Wake by USB or network
is not modelled.

## Linux results (shared kernel 7.3.8)

The test guest (busybox and an `init` that suspends the guest itself with `echo mem > /sys/power/state`) and the
script that drives it over QMP (`s3test.py`) are not in this repository. q35 with OVMF, KVM, 2 CPUs, 384 MB, stdvga,
an e1000e on user networking, an xHCI controller with a USB keyboard, a VirtIO disk of 16 MiB random bytes; the
script wakes the guest 3 s after each `SUSPEND`. Before the first sleep and after each wake the guest checks the
network (ping), the disk (md5 of its first 8 MiB, read after dropping the caches), the processors, the USB devices
and the clock (system time against the RTC).

**On the fork's `9e1522d`, 2026-12-15, three cycles each:**

| wake by | result |
|---|---|
| power button (`system_powerdown`) | 3 of 3: `mem_sleep` deep, "Waking up from system sleep state S3", network, disk md5, 2 CPUs, 6 USB devices, clock all as before each time |
| QMP `system_wakeup` | 3 of 3, the same |
| the guest's RTC alarm (5 s) | 3 of 3, the same |
| QMP `system_wakeup`, with `-global virtio-pci.keep-on-wakeup=on` | 3 of 3, the same: Linux's VirtIO block driver takes a device that kept its state |
| a key (`input-send-event`), as the script sends it | **fails**: the guest suspends and never wakes; the script gives up after 180 s |
| a key, the script without the USB keyboard | 3 of 3, the same as the others (4 USB devices) |

The key failure is the test's, not the model's: with a USB keyboard on the machine, QMP's `input-send-event` goes to
it, and QEMU's USB keyboard cannot wake a sleeping machine. The same key on the PS/2 keyboard wakes it. The test
should send its key to the PS/2 keyboard, or leave the USB keyboard out of the key run; the model needs no change. An
earlier key run (2026-12-14) had stopped the same way and was not written down.

**Earlier, on the sleep branch's build (same code), 2026-12-15:** power button, QMP and RTC alarm, three cycles
each: all passed with the same checks.

So Linux's own drivers sleep and wake on this machine, by every wake source the fork has.

## macOS 27.3 results (Anathema's sleep drivers)

- On the branch of pull request #4: two machines (VirtIO disk; NVMe disk and e1000e), six cycles each, woken by
  alarm, power button and QMP: 12 of 12, with disk, network, USB, clock and display checked. With the lid's `_PRW`
  from the separate branch, opening the lid wakes it and macOS names the lid as the reason.
- On the sleep branch's build: a PC-like headless machine (NVMe, 82574, HDA, PS/2, xHCI, stdvga with AnathemaFB, 2
  CPUs) 20 of 20 cycles by RTC alarm, power button and QMP; macOS reports the wake type "Alarm"/"RTC" for the alarm and
  "User"/"PWRB" for the button and for QMP. Under disk and network load 5 of 5.

## Not covered

Sleep under Linux with other devices of the fork (the Wi-Fi models, the laptop devices); S4; wake by USB or network;
any real machine. On a real PC a desktop display that the firmware does not light again after S3 keeps macOS from
sleeping at all (Anathema's sleep notes).
