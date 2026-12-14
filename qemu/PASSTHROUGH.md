# PCI passthrough to a macOS 27 guest: research notes

Status: **research only, nothing below has been booted yet.** These notes gather what passthrough needs, which
hardware macOS 27's own x86 drivers can drive, and how to pick a device, so a test machine can be set up for it.

PCI passthrough (VFIO) hands a real PCI device to the VM: the guest's driver programs the real hardware, and its
DMA goes to guest memory through the host's IOMMU. For Anathema that means testing drivers on real hardware
without rebooting the host:
- the Intel AX200 for the Wi-Fi drivers (real radio and firmware instead of the [emulated AX200](MODEL.md));
- Apple's own Ethernet and storage drivers on the chipsets Anathema targets.

## What the host needs

All of this is on the Linux host. The guest needs nothing.

1. **VT-d (the IOMMU) on in the firmware.** On Intel boards it is "VT-d" or "Intel Virtualization Technology for
   Directed I/O", separate from VT-x. When it is off, the ACPI table `/sys/firmware/acpi/tables/DMAR` is missing.
2. **The IOMMU on in Linux.** Add `intel_iommu=on iommu=pt` to the kernel command line and reboot. Then
   `ls /sys/kernel/iommu_groups` is no longer empty. `iommu=pt` keeps the host's own devices on direct mappings, so
   host performance does not change.
   - Limine (CachyOS and others): append to `KERNEL_CMDLINE[default]` in `/etc/default/limine`, then run
     `limine-update`.
   - GRUB: append to `GRUB_CMDLINE_LINUX_DEFAULT` in `/etc/default/grub`, then run `grub-mkconfig -o
     /boot/grub/grub.cfg`.
   - systemd-boot: edit the entry's `options` line.
3. **A device the host can give up, in a group of its own.** A device is passed together with everything in its
   IOMMU group. To list the groups:

       for g in /sys/kernel/iommu_groups/*; do echo "group ${g##*/}:"; for d in $g/devices/*; do lspci -nns ${d##*/}; done; done

   - Devices sharing a slot (`00:1f.0`, `00:1f.3`, `00:1f.4` ...) are usually one group, and the LPC and SPI-flash
     controllers in such a group belong to the host.
   - A card behind a CPU or chipset root port is usually alone.
4. **Hand the device to vfio-pci** (as root; `driverctl` makes it permanent):

       modprobe vfio-pci
       echo 0000:00:17.0 > /sys/bus/pci/devices/0000:00:17.0/driver/unbind
       echo vfio-pci > /sys/bus/pci/devices/0000:00:17.0/driver_override
       echo 0000:00:17.0 > /sys/bus/pci/drivers_probe
       # or: driverctl set-override 0000:00:17.0 vfio-pci

5. **Let QEMU use it.**
   - The group's `/dev/vfio/<group>` must be readable and writable by the user running QEMU, or QEMU runs as root.
   - The user's locked-memory limit must cover guest RAM: VFIO pins all of it (`ulimit -l`, or
     `/etc/security/limits.d`).

## QEMU

On the q35 machine, put a PCIe device behind a root port; a chipset device can also sit on the root bus:

    -device pcie-root-port,id=rp1,chassis=1,slot=1 -device vfio-pci,host=0000:04:00.0,bus=rp1
    -device vfio-pci,host=0000:00:17.0

- `rombar=0` keeps a card's option ROM out of the guest firmware, if it gets in the way.
- Guest RAM is pinned while the VM runs.
- vfio is compatible with the [virtio-fs](RECIPES.md#host-folder-sharing-virtio-fs) shared-memory backend.

## Which hardware macOS 27 drives on x86

From the `IOKitPersonalities` of the 27.3 (26C5056a) KDK, counting only kexts with an x86_64 binary. Several kexts
in the KDK are arm64-only and never load on a PC, for example `AppleUIO`, which matches every Ethernet controller.

| Class | Kext and match rule | Drives |
|---|---|---|
| SATA | `AppleAHCIPort`, "GenericAHCI": class `0x010601` | any AHCI controller, Intel chipset SATA included |
| NVMe | `IONVMeFamily`, "GenericNVMeSSD": class `0x010802` | any NVMe drive |
| USB 3 | `AppleUSBXHCIPCI`: class `0x0c0330` | any xHCI controller (plus ASMedia, Fresco Logic and Intel Thunderbolt-controller variants) |
| SMBus | `AppleSMBusPCI`: class `0x0c0500` | any SMBus controller |
| Ethernet, Realtek | `AppleEthernetRL`: `10ec:8124`–`8127` | RTL8125 (2.5 GbE) and RTL8126 (5 GbE) cards |
| Ethernet, Mellanox | `AppleEthernetMLX5`: any `15b3` Ethernet-class device | ConnectX-4/5/6 cards, SR-IOV virtual functions too |
| Ethernet, Broadcom | `AppleBCM5701Ethernet`: `14e4:1682 1684 1686 16b0 16b4` | BCM57762–57766 (Thunderbolt Ethernet and older Macs) |
| Ethernet, Aquantia | `AppleEthernetAquantiaAqtion`: `1d6a:` AQC107 and AQC113 ids | 5 and 10 GbE cards |
| Wi-Fi | none from Apple; Anathema's `AnxWiFi80211` and `AnathemaWiFi` | Intel AX200 (`8086:2723`) |
| GPU | none: only `IONDRVSupport`, a generic boot-framebuffer fallback; no AMD or Intel GPU kexts in 27 | (AnathemaFB for Intel graphics and QEMU stdvga) |
| HD Audio | none: no AppleHDA in 27 | |
| Intel I225/I226 Ethernet | none | |

`tools/pcimatch.py` runs this matching against a machine's own `lspci`:

    lspci -nn -vmm -D > devices.txt
    tools/pcimatch.py devices.txt KDK/System/Library/Extensions path/to/anathema/kexts

One example, a Comet Lake desktop (Z490) checked this way:
- macOS drives its SATA controller (AppleAHCIPort), xHCI (AppleUSBXHCIPCI), NVMe (IONVMeFamily) and SMBus.
- It has no driver for its I225-V Ethernet, HD Audio or GeForce GPU.
- The only device there that is both unused and drivable is the **onboard SATA controller**. Its xHCI is the board's
  only USB controller, and its NVMe and Ethernet are the host's system disk and network.

## Choosing a device

| Device | Why |
|---|---|
| The **onboard SATA controller**, when nothing is attached | Real chipset hardware Anathema boots on natively, driven by Apple's AHCI driver. A spare SATA SSD plugged into the board gives the guest a real disk on it. |
| An **Intel AX200** (M.2, or on a PCIe adapter) | The Wi-Fi drivers on real radio and firmware: the biggest payoff. |
| An **RTL8125** card | Apple's `AppleEthernetRL` drives it: the quickest proof that passthrough works. |
| A **PCIe USB controller card** (xHCI) | Gives the guest whole USB ports (Bluetooth, trackpad, audio devices) without the host's own controller. Single USB devices can also go through QEMU's `usb-host`, which needs no IOMMU. |
| A **Mellanox ConnectX** card | Near-native 10–100 GbE, and SR-IOV virtual functions shared between several VMs. |

## Guest side (Anathema)

These are expectations to check on the first boot, not observations.

- **IOMMU.** The guest runs with its own IOMMU off (`dart=0`) and sees no emulated one. Device DMA to guest
  physical addresses is translated by the host's IOMMU, so no guest-side IOMMU is needed. QEMU's emulated
  `intel-iommu` is a separate experiment.
- **PCI enumeration.** Anathema's ACPI platform kext enumerates PCI itself (`AnathemaPCIRoot`, the `npci=` boot
  argument). A passed device appears on q35's root bus or behind a `pcie-root-port`.
  - It is untested whether MSI and MSI-X interrupts route correctly for a real device.
  - The same goes for I/O-port BARs (only legacy devices use them).
- **AHCI wait.** Apple's AHCI driver waits on empty ports, about 45 s on q35's own AHCI, which is why Anathema's
  VMs turn q35's SATA off. Anathema's kext collection build carries an AHCI override (`gen_ahci_override.py`). A
  passed controller with nothing attached may show the same wait.
- **Wi-Fi.** For the AX200, the guest needs the Wi-Fi kexts in the kext collection (`M27_WIFI=native` or `intel` in
  the stick build) and Intel's firmware for the card.

## Checklist for the first run

1. Firmware: VT-d on. Linux: `intel_iommu=on iommu=pt`, reboot. Check that `/sys/kernel/iommu_groups` is not empty.
2. Run `tools/pcimatch.py` on the machine. Pick a device that is unused, drivable and alone in its group.
3. Bind it to vfio-pci, and fix the `/dev/vfio/<group>` permissions and the memlock limit.
4. Boot the headless test VM with `-device vfio-pci,host=...`, through `QEMU_EXTRA` in Anathema's launcher.
5. In the guest:
   - `ioreg -l | grep -A3 <vendor-id>`: the device and its driver attached;
   - then the driver's own test: a disk read or write on the SATA SSD, `ifconfig` and `ping` on a NIC, a scan
     and join on the AX200.
