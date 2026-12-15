# QEMU for macOS 27 guests

What Anthem changes in QEMU, what it learned about QEMU's own devices with macOS, and tools around both.

| Here | What it is |
| --- | --- |
| [`patches/`](patches) | the changes to QEMU, applied to one pinned release by [`../build.sh`](../build.sh) |
| `patches/0001-hw-net-intel-ax200-model.patch` | an emulated Intel Wi-Fi 6 AX200 with two simulated access points, for testing Wi-Fi drivers without a card: [MODEL.md](MODEL.md) |
| `patches/0002-hw-pci-capabilities-ascending.patch` | PCI capabilities linked in ascending order. Without it macOS does not find a modern VirtIO device's capabilities, and none of its VirtIO drivers start |
| `patches/0003-hw-net-i219.patch` | the Intel I219-LM, the LAN of Intel's desktop chipsets (`-device i219`, Anthem `nic=i219`): the 82574's rings with the chipset's PHY, management-engine semaphores, ultra-low-power and K1 states, and the MAC address in the platform flash. Linux's e1000e and Anathema's AnathemaGbE pass on it (Cannon Point, Sunrise Point and Lynx Point IDs): [MODEL-i219.md](MODEL-i219.md), test guest in `tests/i219/` |
| `patches/0004-hw-net-rtl8111.patch` | the Realtek RTL8168F/8111F gigabit (`-device rtl8168`, Anthem `nic=rtl8111`), written from the drivers and datasheets. Linux's r8169 and Anathema's AnathemaRE pass on it: [MODEL-rtl8111.md](MODEL-rtl8111.md), test guest in `tests/rtl8111/` |
| `patches/0005-hw-net-rtl8125.patch` | the Realtek RTL8125 2.5 GbE (`-device rtl8125`, Anthem `nic=rtl8125`): the 8125B by default, `hwrev=` for the 8125A, D, BP and CP. Linux's r8169 and Anathema's AnathemaRGE pass on it at 2500 Mbit; Apple's AppleEthernetRL refuses all but the 8125CP and fails on that: [MODEL-rtl8125.md](MODEL-rtl8125.md), test guest in `tests/rtl8125/` |
| `patches/0006-hw-net-i226.patch` | the Intel I226-V 2.5 GbE (`-device igc`, Anthem `nic=i226`), from QEMU's igb model, with igb's interrupt-rate timer corrected. Linux's igc and Anathema's AnathemaIGC pass on it at 2500 Mbit: [MODEL-i226.md](MODEL-i226.md), test guest in `tests/i226/` |
| `patches/0007-hw-net-i210.patch` | the Intel I210/I211 gigabit (`-device i210`; `device-id=0x1539` gives the I211, `0x157b` the flashless I210), a device around QEMU's unchanged igb core. It also completes legacy Rx descriptors in `igb_core.c`, which the core had left as a stub: a guest that leaves SRRCTL's descriptor type at 0 now gets them, as on a real 82576 (Linux's igb sets the advanced type, so it isn't affected). Linux's igb and Anathema's AnathemaEM pass on it: [MODEL-i210.md](MODEL-i210.md), test guest in `tests/i210/` |
| `patches/0014-hw-net-rtl8168h.patch` | the RTL8168G and RTL8168H revisions of the `rtl8168` model (`hwrev=0x4c0`, `0x541`; Anthem `nic=rtl8111h`), with their MAC-OCP/GPHY-OCP registers, PHY firmware handshake, EEE and receive gate, plus TSO on every revision. The 8168F stays the default. Linux's r8169 and Anathema's AnathemaRE pass on all three: [MODEL-rtl8168h.md](MODEL-rtl8168h.md), test guest in `tests/rtl8168h/` |
| [RECIPES.md](RECIPES.md) | devices stock QEMU has and macOS 27.3 has drivers for, each tried: a shared folder (virtio-fs), panic reporting (pvpanic), host-guest sockets (vsock), VirtIO keyboard, tablet and mouse, kernel debugging over the network (KDP) |
| [PASSTHROUGH.md](PASSTHROUGH.md) | research notes on handing a real PCI device to a guest (VFIO). Nothing in it has been booted yet |
| [`tools/kdp.py`](tools/kdp.py) | a small client for Apple's kernel debugging protocol: memory and registers of a kernel stopped in its debugger |
| [`tools/pcimatch.py`](tools/pcimatch.py) | which macOS kexts would take this computer's PCI devices, from `lspci` and a folder of kexts |

The patches are changes to QEMU and carry QEMU's licence (GPL-2.0-or-later). They were first published in
[anathema-support](https://github.com/destinal/anathema-support); this is where they are kept from now on.

The guest's end of QEMU's vdagent channel is in [`../guest/vdagent`](../guest/vdagent), an experiment.
