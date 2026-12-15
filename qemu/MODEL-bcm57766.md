# QEMU `bcm57766`: Broadcom BCM57766 / BCM57765 / BCM57762 gigabit Ethernet

`hw/net/bcm57766.c` (patch `0009-hw-net-bcm57766.patch`, against QEMU 11.1.4 + Anthem's `anthem-base`). GPL-2.0-or-later.
Written from what Linux `tg3` and OpenBSD `bge(4)` do with the 57765-class Tigon3 parts, and tuned so that Apple's
`AppleBCM5701Ethernet` (tested as a black box only) gets as far as it can. QEMU had no Broadcom Ethernet model.

    -device bcm57766,netdev=n0                      # 14e4:1686, BCM57766 A1 (chip id 0x57766001)
    -device bcm57766,netdev=n0,device-id=0x1682     # BCM57762 (Thunderbolt adapters), chip id 0x57785100
    -device bcm57766,netdev=n0,device-id=0x16b4     # BCM57765, chip id 0x57785100
    anthem set ID qemu_args="-global bcm57766.device-id=0x1682"   # the same on an Anthem machine (nic=bcm57766)

Properties: `device-id` (above), `link-delay-ms` (auto-negotiation time, default 100), the usual NIC properties.

## What is modelled

- **PCI**: BAR0 64-bit prefetchable 64 KiB; capabilities where the real parts have them: PM 0x48, MSI 0x58 (64-bit, one
  vector, no masking), PCIe 0xac, device serial number. Broadcom config registers: MISC_HOST_CTRL 0x68 (chip rev field
  0xf000 = "use the product id register"; mask/clear interrupt, tagged status), DMA_RW_CTRL 0x6c, PCISTATE 0x70 (with
  INT_NOT_ACTIVE live), CLOCK_CTRL 0x74, the indirect register (0x78/0x80) and memory (0x7c/0x84) windows, MISC_LOCAL
  0x90 (= GRC_LOCAL_CTRL), the old mailbox shortcuts 0x98/0xa0, and the chip id at 0xfc (and 0xf4).
- **BAR0**: registers 0x0000-0x7fff as storage plus side effects; config space shadowed at 0x00-0xff; low-priority
  mailboxes 0x5800 aliased to 0x200; 0x8000-0xffff = NIC SRAM window. Byte/word accesses supported.
- **NIC SRAM** 128 KiB; indirect addresses 0x30000-0x3ffff = RX CPU scratchpad (storage).
- **Bootcode**: after power-on at once, after a core reset (GRC_MISC_CFG bit 0) 5 ms later: firmware mailbox 0xb50 =
  ~0x4b657654, NIC SRAM data area (signature 0xb54, config 0xb58 = copper/LED PHY1/not write-protected, version, PHY id
  0xb74), MAC address mailbox 0xc14/0xc18 ("HK" signature), MAC_ADDR_0 from NVRAM. A core reset clears registers
  (except the CPMU 0x3600-0x37ff and PCIe 0x7c00+ blocks), SRAM, ring indices and statistics, not the PHY.
- **RX CPU handshake (Apple)**: when the RX CPU (0x5000) leaves halt and the ASF status mailbox 0xc00 holds the magic,
  the model answers ~magic 1 ms later. The CPU's code is not executed.
- **NVRAM**: 256 KiB ST M45PE20 flash (NVRAM_CFG1 0x02400002): arbitration (SWARB), access enable, read/write/erase
  commands, and the serial-EEPROM interface (GRC_EEPROM_ADDR/DATA) onto the same image. The image is legacy format with
  valid CRCs: magic 0x669955aa, bootcode header and version string ("57766a-v1.39"), MAC at 0x7c, VPD at 0x100 (id
  string, PN "BCM957766A1"/"BCM957762A1"/"BCM957765B0", RV checksum).
- **PHY** (MDIO address 1 via MI_COM): BCM57765 internal GPHY, ID 0x0362/0x5e40 (tg3 "57765", brgphy "BCM57765");
  BMCR/BMSR/ANAR/ANLPAR/1000T, aux control shadows (reg 0x18), misc shadow (0x1c), DSP port (0x15/0x17), clause-45 MMD
  through regs 13/14 (storage), aux status 0x19 with the resolved speed, interrupt status/mask 0x1a/0x1b. Reset or
  auto-negotiation restart drops the link for `link-delay-ms`; link follows QEMU's netdev link state too.
- **Link change**: MAC_STATUS LNKSTATE_CHANGED (+ MI_INTERRUPT when the PHY interrupt is unmasked), with MAC_EVENT ->
  status block LINK_CHG and an interrupt (also when MAC_EVENT enables an already pending change).
- **Rings**: host send ring 0 (RCB at SRAM 0x100), standard receive producer ring (RCB 0x2450, 57765 layout: ring size
  high, buffer size << 2 low), receive return ring 0 (RCB at SRAM 0x200). Producer/consumer mailboxes 0x26c, 0x284,
  0x304. Frames longer than the buffer are dropped; the frame length includes 4 FCS bytes (a real CRC is written).
- **Status block** at HOSTCC_STATUS_BLK_HOST_ADDR, 32/64/80 bytes per HOSTCC_MODE, with status word, tag, std ring
  consumer, return producer and send consumer. Non-frame byte/word swap bits of GRC_MODE apply to descriptors and the
  status block (Linux and OpenBSD little-endian settings are the identity).
- **Interrupts**: interrupt mailbox 0x204 (non-zero low bits mask; tagged-status unmask re-signals when the tag moved),
  one-shot MSI unless MSGINT_MODE ONE_SHOT_DISABLE, INTx with MASK_PCI_INT/CLEAR_INT, GRC_LOCAL_CTRL SETINT/CLEARINT,
  HOSTCC_MODE NOW. Host coalescing: RX/TX tick timers and frame counts (the during-interrupt counts while masked).
- **TX**: gathers BDs to TXD_FLAG_END; TCP/UDP checksum (IPv4 and IPv6), IPv4 header checksum, TSO (MSS in the BD's
  high half with CPU_PRE/POST_DMA set; headers parsed from the frame, IPv4 and IPv6), VLAN insertion, COAL_NOW.
- **RX**: promiscuous, broadcast, 4 + 12 perfect MAC addresses, 128-bit multicast hash; VLAN stripping unless
  KEEP_VLAN_TAG; checksum results that satisfy both drivers: tg3 reads the 0xffff values, bge(4) (which treats these
  chips like the 5717) reads the TCP/UDP flag as "good" and IP_CSUM_NOK in the error flags, so the TCP/UDP flag is set
  only for a good sum.
- **Statistics**: clear-on-read MAC TX/RX octets and unicast/multicast/broadcast counters (0x800-0x8ff), MAC_MODE
  stats-clear bits; RCVLPC counters read as 0.
- **Trace events** `bcm57766_*`: every register/config/SRAM access, mailboxes, PHY, NVRAM, status blocks, interrupts,
  link, frames, resets. That is how Apple's driver was watched (`-trace 'bcm57766_*' -D file`).

## Not modelled

Jumbo and mini rings, extra send/return rings, RSS, MSI-X, the RX/TX CPUs (storage only), APE/ASF/NC-SI, WoL, PTP,
the internal DMA test engines, loopback data paths, EEE behaviour (its registers are storage), migration (unmigratable).

## Linux (tg3, shared `linux-test/bzImage` 7.3.8)

Guest: `guest/` (`run.sh [full|probe]`, `init`, `make-initramfs.sh`, `hostserver.py`). Runs seen (all no QEMU warnings):

    Tigon3 [partno(BCM957766A1) rev 57766001] (PCI Express) MAC address 52:54:00:12:34:56
    attached PHY is 57765 (10/100/1000Base-T Ethernet) (WireSpeed[1], EEE[1])
    RXcsums[1] LinkChgREG[0] MIirq[0] ASF[0] TSOcap[1]

- `run.sh full` (MSI): link 1000/full, DHCP 10.0.2.15, ping 10.0.2.2, 32 MiB download md5 OK (0.8-3.0 Gbit/s), 24 MiB
  upload md5 OK (0.27-1.1 Gbit/s), MSI interrupts counted in /proc/interrupts, 3x `ip link set down/up` + traffic,
  /sys statistics move (113227 rx / 38633 tx packets at the end of the final run).
- `APPEND=pci=nomsi run.sh full`: the same on INTx (IO-APIC 22).
- `DEVOPTS=,device-id=0x1682` and `0x16b4`: the same ("rev 57785100"); a TX trace showed 8603 of 25875 frames sent as
  TSO (MSS 1460).
- Firmware: tg3 requests `tigon/tg357766.bin` (an EEE patch) only for a 57766 **without NVRAM**; with the model's
  flash it requests nothing.

## macOS 27.3

### Apple's AppleBCM5701Ethernet (black box): does not work on Anathema

In every stick (`M27_NET=1` roots `com.apple.iokit.AppleBCM5701Ethernet`). Seen on 14e4:1686 with the model:
1. It writes the 0x4b657654 magic to SRAM 0xb50 and 0xc00, core-resets, writes the magic again, loads ~32 KB of its own
   code into the RX CPU scratchpad (indirect writes at 0xc0031xxx), sets the RX CPU PC to 0x08008000, releases it and
   polls 0xc00 for the complement ("WaitForFirmwareInit"). With the bootcode delay and the 0xc00 answer it passes.
2. Then `start()` fails: "MyAllocIOBuffer - failed to get physical address" for its 384 KB RX buffer block (256 x
   1536), and, with its Configuration Data edited in a build-local copy to shrink the buffers, for its 16 KB jumbo BD
   ring next. It allocates with IOBufferMemoryDescriptor::withOptions and maps through IODMACommand with
   IOMapper::copyMapperForDevice: it needs one device address per buffer, which VT-d gives it on Macs. Anathema hides
   the DMAR table (AnathemaACPIPlatform), so there is no IOMapper and anything bigger than a page works only by luck.
   Same result with 2 GiB of guest memory, so it is not an address-range limit. Not fixable in the model.

### AnathemaBGE (port of OpenBSD bge(4), `M27_NET_BGE=1`): passes

Branch `agent/net-bcm57766` (commit f537366), `tools/m27/kext/AnathemaBGE/`. Test: `macos/macos-test.sh ID [--reboot]`
on an Anthem headless machine (nic=bcm57766, 3 GiB, 2 CPUs).

- 14e4:1686: "AnathemaBGE: BCM57766 A1 (14e4:1686, chip id 0x57766001), PCIe, MSI", en0 1000baseT full-duplex, DHCP
  10.0.2.15, ping 0% loss, 32 MiB curl download sha256 OK (373-902 Mbit/s), 24 MiB curl upload sha256 OK (116-144
  Mbit/s), 400 MB nc upload OK (240 Mbit/s), 3x `ifconfig en0 down/up` + traffic, guest reboot + traffic, 0 failures,
  no panic, no watchdog. netstat -I en0 counts input (40793 Ipkts) and output.
- 14e4:1682 (BCM57762): the same, 0 failures ("BCM57765 B0 ... chip id 0x57785100").
- Uploads are slow for the reason in QUEUE.md (macOS TCP against slirp; Apple's virtio-net shows the same).
