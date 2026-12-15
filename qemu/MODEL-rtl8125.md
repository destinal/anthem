# The RTL8125 model: what it does and where it stands

`hw/net/rtl8125.c` (patch `0005-hw-net-rtl8125.patch`, against QEMU 11.1.4 + Anthem's patches, tag `anthem-base`)
is a Realtek RTL8125-family 2.5 gigabit controller, PCI 10ec:8125 rev 5, subsystem 10ec:0123:
`-device rtl8125,netdev=n0` (Anthem `nic=rtl8125`). QEMU had no model of this family, so it was written from what
Linux's r8169 and OpenBSD's rge(4) ask of the hardware. Realtek's GPL vendor driver r8125 9.018.00 was used only to
check layouts (see PROVENANCE.md). No code was copied from any of them.

**Revision modelled by default: RTL8125B** (property `hwrev=0x641`, TxConfig bits 30..20). It is the most common
onboard 8125, and both open drivers handle it: Linux as `RTL_GIGA_MAC_VER_63` "RTL8125B", OpenBSD as `MAC_R25B`.
Firmware needs:

- Linux asks for `rtl_nic/rtl8125b-2.fw` and works without it (a warning only). It also works with it: the PHY
  patch goes through the PHY OCP and MCU handshake.
- OpenBSD rge(4) will not attach without its microcode. AnathemaRGE compiles that microcode in at build time
  (see below).

Other revisions, through `hwrev`:

| hwrev | chip |
|---|---|
| 0x609 | RTL8125A |
| 0x688, 0x689 | RTL8125D |
| 0x681 | RTL8125BP |
| 0x708 | RTL8125CP: the only one Apple's AppleEthernetRL accepts, see below |

Other properties:

- `an-delay-ms` (100): how long auto-negotiation takes.
- `x-tcam-done` (on): whether MAC OCP 0xc33e bit 6 self-clears.

## What is modelled

- **PCI:** BAR0 is the first 256 registers as I/O. BAR2 is the register file, 64-bit MMIO and 256 KiB, because
  Apple's driver writes up to 0x30e88. BAR4 holds MSI-X with 32 vectors (table at 0, PBA at 0x800). Capabilities:
  PM@0x40, MSI@0x50 (64-bit, maskable), PCIe@0x70, MSI-X@0xb0, AER@0x100, DSN@0x148.
- **Registers:** the MAC address is held in both MAC0 and 0x19e0. Also modelled:
  - ChipCmd: reset, StopReq, TX/RX enable.
  - TxConfig, with read-only revision bits; RxConfig; Config0-5; CPlusCmd.
  - MCU 0xd3: FIFO-empty and link-list-ready always set. IntrMitigate reads `& 0x0103`.
  - PHYstatus 0x6c, including bit 0x400 for 2.5G. RXDV gate (0xf2 bit 3). RxMaxSize. FCS drop (0xd8 bit 0).
  - Timer TCTR 0x48 / TimerInt 0x58, counting at 125 MHz and raising ISR bit 14.
  - The tally counter dump (0x10/0x14), with the 0xc0-byte 8125 layout once MAC OCP 0xea84 asks for it.
- **Indirect windows:** MAC OCP 0xb0 is a 64 KiB space of 16-bit registers; MAC OCP 0xe00e bit 13 always reads low.
  PHY OCP 0xb8, EPHY 0x80 and CSI 0x64/0x68 work as follows:
  - CSI reads PCI config; writes reach the extended space only.
  - ERI 0x70/0x74, eFuse 0xdc, and the 8168-style PHYAR 0x60 onto the standard PHY registers.
  - For every window with a bit-31 flag: a write completes at once, and a read sets the flag together with the data.
- **PHY** (ID 0x001cc800, the internal NBASE-T PHY):
  - Standard MII registers at OCP 0xa400 + 2N; paged registers at page·16 + (reg−16)·2.
  - BMCR handles reset, auto-negotiation restart and power-down. The BMSR link bit is latched low.
  - The partner advertises everything up to 2.5GBASE-T full duplex. After `an-delay-ms` the best common mode wins,
    or a forced mode applies; the result shows in BMSR, LPA, STAT1000, 10GBT_STAT 0xa5d6 and PHYSR 0xa434. Link
    changes raise ISR LinkChg.
  - OCP 0xa616 = 0x2070 (2.5G capable). MMD reads through regs 13/14 return 0, so Linux picks "Realtek Internal
    NBASE-T PHY".
  - 0xa420 & 7 = 3 when powered and 5 when powered down. 0xb800 bit 6 follows 0xb820 bit 4 (the MCU patch
    handshake). The parameter windows 0xa436/0xa438 and 0xb87c/0xb87e are stored, with auto-increment on writes.
- **Interrupts:**
  - IMR 0x38 / ISR 0x3c, 32-bit, ISR write-1-to-clear. INTx is level-triggered.
  - MSI and MSI-X vector 0 fire on the rising edge of ISR & IMR, and again after an ack that leaves bits pending.
  - Multi-vector mode (INT_CFG0 bit 0 with MSI-X): ISR 0xd04, IMR set 0xd0c and clear 0xd00; vector N = bit N. The
    layout follows the revision:
    - RX queue 0 is bit 0 on every revision.
    - TX queue 0 and link are bits 16/21 on the 8125A/B, 16/18 on the 8125D, (RX)/29 on the 8125BP and 27/29 on the
      8125CP.
- **TX:** one queue. The doorbell 0x90 bit 0 schedules a bottom half.
  - Descriptors are 16 bytes, or 32 bytes when MAC OCP 0xeb58 bit 0 is set (OpenBSD).
  - Only complete chains (OWN through LS) are sent, and OWN is cleared on every descriptor of the chain.
  - Offloads: IPv4 header checksum, TCP/UDP checksums (v4/v6), TSO with GTSENV4/6 and the MSS in opts2, and VLAN
    insertion. All go through QEMU's `net_tx_pkt` in software.
  - ISR TxOK/TxErr; TDU when the ring is empty.
- **RX:** one queue. Descriptors are 16 bytes (Linux), or 32 bytes when RxConfig bit 24 is set (OpenBSD, Apple):
  cmdsts at +28, extsts at +24, buffer at +16.
  - Filters: unicast, broadcast, multicast hash (MAR byte 7−h/8), promiscuous.
  - Frames are padded to 60 bytes and get an FCS unless 0xd8 bit 0 is set. Frames larger than one buffer span
    several descriptors (FS/LS or SOF/EOF).
  - IPv4 header and TCP/UDP checksums (v4/v6) are verified and reported in each format's bits. VLAN strip is
    controlled by RxConfig bits 22-23 or CPlusCmd bit 6.
  - When no descriptor is free: ISR RDU, the packet stays in QEMU's queue, and the ring is polled every 500 µs and
    after every ISR/IMR write.
- **Ring length:** a ring wraps on EOR, or at the length in MAC OCP 0xeb8e (RX) / 0xeb90 (TX), counted in units of
  4 descriptors, once 0xeb8c bit 0 is set.
  - This is an inference from Apple's driver on the 8125CP, and no public source documents it. Apple writes
    0xeb8c=1, 0xeb8e=0x20 and 0xeb90=0x40, never sets EOR on its 128-entry RX ring, and sets EOR at TX entry 255.
  - Without this rule the model ran off the RX ring into kernel memory.
- **Trace events:** `rtl8125_*`, covering MMIO, PHY/MAC OCP, interrupts, link, TX/RX, descriptors and DMA writes.

## Not modelled

- RSS and the extra queues. Apple's driver programs RX queues 16/17 (0x4078/0x4080) and TX rings at 0x2200/0x2208
  on the 8125CP, but nothing is delivered there.
- TX "no close" mode (tail pointers 0x2800 / 0x0d30).
- Hardware interrupt moderation (0x0a00..), EEE, wake-on-LAN, ASPM, DASH, PTP.
- What the MAC/PHY microcode does: it is stored and ignored.
- What lives at BAR offsets 0xc000-0xc020 and 0x30000-0x30e88 (Apple polls and clears them): stored only.

## Linux results

Guest: `linux-guest/`, run with `run-linux.sh` (a static busybox initramfs; `init` runs the test; the host side is
`hostserver.py`). Kernel: the shared Linux 7.3.8 bzImage, with r8169 and the Realtek PHY driver built in. The
download is 32 MiB of random data; the upload is the same data as base64, 43 MiB, because busybox wget stops
`--post-file` at the first NUL byte.

| run | result |
|---|---|
| RTL8125B, no firmware, MSI-X (17:36) | Probe: "RTL8125B, XID 641"; "Realtek Internal NBASE-T PHY" attached; "Link is Up - 2.5Gbps/Full - flow control rx/tx"; DHCP 10.0.2.15; ping 10.0.2.2. Download sha256 OK at 2236-3834 Mbit/s; upload sha256 OK at ~1000 Mbit/s. 1518 interrupts on PCI-MSIX eth0. Down/up ×3 and traffic again; statistics move (55993 rx / 10961 tx packets: TSO in use); no warnings. "Unable to load firmware rtl_nic/rtl8125b-2.fw (-2)" is the only complaint. |
| RTL8125B with rtl8125b-2.fw (FW=1) | Same, with no firmware warning: the firmware loads and is applied (PHY pages, the patch handshake). |
| RTL8125B, `pci=nomsi` | Same over INTx (IO-APIC 22-fasteoi eth0). |
| RTL8125CP (`hwrev=0x708`) | Same: "RTL8125CP, XID 708". |
| final model (19:31) | RTL8125B: all of the above again. Download 766/1579 Mbit/s, upload 625/1066 Mbit/s (host load average 13-16), 2141 MSI-X interrupts, no rx/tx errors. |

The throughput numbers depend on the load on this shared computer. With a load average of 44, the same model gave
64-103 Mbit/s.

## macOS results

### Apple's AppleEthernetRL: tested as a black box, does not work

The driver ships in the 27.3 KDK, a plugin of IONetworkingFamily (`com.apple.driver.AppleEthernetRL`, Skywalk
based). It is already in every stick built with `M27_NET=1`. Its log lines start with `rl::`; it looks like a port
of Realtek's FreeBSD driver, with `re_type` being Realtek's MACFG number.

- **It refuses every revision the open drivers support.** 8125A (0x609, type 0x51), 8125B (0x641, 0x53), 8125BP
  (0x681, 0x55) and 8125D (0x688/0x689, 0x56/0x57) all end with:
  - `rl::initializePtpOffsetMapping(1153): sc.re_type 0x53 not supported`
  - `rl::initializeIrqMapping(150): sc.re_type 0x53 not supported`
  - `rl::start(270): err 0xe00002c7`

  The card then has no driver (`ioreg`: `ethernet@5`, no child).
- **It attaches only to the RTL8125CP (0x708).** It logs `detectMSI`, then `Assigned MAC address`,
  `start(270): err 0x0`, `re_ifmedia_upd_8125: set to 20`, `Enabling Interrupts` and `link state up`. en0 comes up
  with media 2500Base-T full-duplex. What it needed, found from its register trace and panics:
  - A BAR2 of at least 0x31000 bytes. With 64 KiB, the first boot panicked with a page fault at the BAR mapping +
    0x30000, in AppleEthernetRL+3247 called from IOService::startCandidate.
  - Multi-vector MSI-X with the V7 bit layout.
  - The ring-length rule above.
  - Self-clearing MAC OCP 0xc33e bit 6: it polls that bit 1000 times.
  - 32-byte RX descriptors and FCS drop.
- **It never worked even with all of that.**
  - DHCP succeeded only sometimes.
  - The driver handed every received frame up: en0 Ipkts equalled the frames QEMU's `filter-dump` showed going to
    the guest. The stack still dropped most of them (`ping` 1 of 10; IP "total packets received" +1 for 10 replies),
    and IPConfiguration stayed in SELECT although QEMU's pcap showed slirp's DHCP ACKs.
  - Within 1-3 minutes the kernel panicked in Skywalk RX paths (`kern_buflet_set_data_length`,
    `kern_buflet_get_object_segment`, `fsw_ethernet_setup` under AppleEthernetRL+150553) or with corruption
    elsewhere (APFS vnode lists, `pmap_pv_remove ... pv not on hash`, a ticket-lock timeout).
  - Fixing the model's wrong TX/link vector numbers (the vendor driver's V7 layout: TX q0 = 27, link = 29) and
    running TX asynchronously did not change this.
  - The likely gap is the 8125CP features the model does not have: the extra RX queues 16/17, PTP descriptors
    and timestamps, the 0x30000 block. Without disassembling Apple's driver, which is not allowed here, I could not
    find what it expects.

### AnathemaRGE: port of OpenBSD rge(4), works

Branch `agent/net-rtl8125`, commit 9cc3335, `tools/m27/kext/AnathemaRGE/`. The stick switch is `M27_NET_RGE=1`
(it needs `M27_NET=1`). The default model (RTL8125B), machine `t` (headless, 4 GiB, 2 CPUs),
`anthem stick t build` (40 s), boot:

- `AnathemaRGE: RTL8125B (rev 0x64100000), 52:54:00:12:34:56, MSI`, then `enabled`, then
  `link up, 2500 Mbit/s full duplex`.
- `ioreg`: IOClass AnathemaRGE, IOModel "RTL8125B", IOVendor Realtek, IOLinkSpeed 2500000000, IOLinkStatus 3.
- `ifconfig en0`: UP, RUNNING, inet 10.0.2.15, media autoselect (2500Base-T <full-duplex>). `ipconfig getifaddr en0`
  gives 10.0.2.15. `ping -c 5 10.0.2.2`: 5/5, 0.32 ms.
- `curl` download of 32 MiB: sha256 matches, 92-105 MB/s (735-840 Mbit/s). Upload of 32 MiB with
  `curl --data-binary`: the server saw the same sha256, at 19.6-21 MB/s (157-169 Mbit/s).
- `ifconfig en0 down/up` ×3: active again after 1 s each time. Then DHCP, ping and the download and upload again,
  with checksums OK.
- `reboot`: adb back after 11 s, uptime 32 s; driver lines again, 10.0.2.15, ping, and the download and upload
  with checksums OK. No panic in any of these runs.

The rings are 256 × 32-byte descriptors, each slot with a fixed 2 KB buffer that frames are copied through. The
driver uses MSI with rge(4)'s timer-based interrupt moderation, and reports RX checksums. TX checksums, TSO, jumbo
frames, VLAN and WoL are not supported. On a revision it does not know (8125CP, 8125BP), `start()` fails and IOKit
moves on to AppleEthernetRL.
