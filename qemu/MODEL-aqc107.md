# QEMU model: Aquantia (Marvell) AQC107, `-device aqc107`

Patch: `0008-hw-net-aqc107.patch` (`hw/net/aqc107.c`, Kconfig `AQC107_PCI_EXPRESS`, meson, trace events), against
QEMU 11.1.4 + Anthem's patches (tag `anthem-base`). GPL-2.0-or-later. Written from what Linux's `atlantic`
(hw_atl_b0, hw_atl_utils, hw_atl_utils_fw2x) and OpenBSD's `aq(4)` (`if_aq_pci.c` 1.42) ask of the chip; no code was
copied from either.

## What the guest sees

- PCI 1d6a:07b1 rev 2, subsystem 1d6a:0001, class 0x020000. Linux binds it with its B1 ops (`AQ_DEVICE_ID_AQC107`,
  any revision); Apple's AQC107 personality matches `pci1d6a,7b1`; OpenBSD lists it as AQC107.
- BAR0: 64 KiB registers (64-bit MMIO). BAR2: 4 KiB, MSI-X table (32 vectors) at 0, PBA at 0x200. BAR4: 4 MiB,
  reads 0 (traced: `aqc107_bar4`), as on the real card where nothing the drivers use lives there.
- Capabilities: PCIe endpoint (0x40), PM (0x80), MSI-X (0x90), MSI 1 vector 64-bit (0xa0), AER (0x100), device serial
  number (0x150, from the MAC).

## The firmware

The real chip runs Marvell's firmware on its MCP; drivers only talk to that firmware for anything PHY-related. The
model does not run firmware: it answers the **FW 2.x/3.x host interface** (reported version 3.1.121, `0x03010079`;
property `fw-version`), which both Linux (`aq_fw_2x_ops`, used for majors 2, 3 and 4) and OpenBSD (`aq_fw2x_ops`,
majors 2 and 3) use. FW 1.x was not modelled: it is an older, different API (MPI state machine in 0x368/0x36c, RPC
messages), and production AQC107 boards ship 2.x/3.x.

- Boot: flash loader by default (boot exit code 0x388 = 0, daisy-chain status 0x704 bit 4 = MAC kickstart done);
  `rbl=on` reports the ROM loader with firmware from flash (0x388 = 0xabba after the driver writes 0xdead). Host
  bootload (0xf1a7) is not offered: neither open driver implements it.
- Global soft reset (0x0 bit 15) resets every block whose reset-disable bit (bit 29 of 0x2300, 0x5000, 0x7000,
  0x4000, 0x1000) is clear, restarts the firmware (control registers cleared, link down), and is self-clearing. The
  interrupt block reset (0x2300 bit 31) is self-clearing too.
- MCP memory, 16 KiB at 0x1fb00000: RPC/config area (0x334), mailbox (0x360), settings (mailbox `setting_address`),
  efuse shadow (0x364; MAC at dword 40, byte-swapped). Read through MIF 0x200/0x208/0x20c (execute bit 15; the
  address auto-increments, which B1 drivers poll; busy bit 8 always clear for B0 drivers); written by B0-style MIF
  writes (0xc000) or the B1 path 0x328 (data) / 0x32c (area | offset) + uP force interrupt (0x404 bit 1, self-
  clearing; the area nibble of 0x32c clears when done). The mailbox and efuse shadow refuse host writes.
- Semaphores 0x3a0 + 4n: a read returns 1 and takes a free semaphore, 0 if taken; writing 1 frees it.
- Mailbox: header (version, transaction id, error), the 16 MSM statistics counters, PHY info (40 C, 3 m cable),
  caps_lo (100M/1G/2.5G/5G/10G full duplex, autoneg), caps_hi (pause, asymmetric pause, EEE 1G-10G, FW request,
  temperature, downshift, link drop, sleep proxy, WoL, statistics), settings address and length, caps_ex (LED
  control). No PTP, MACsec, SMBus or cable-diagnostic capability is reported.
- 0x368 (rate mask) -> link: the fastest rate both the host asks for and the partner offers (property `speed`,
  default 10000; 5000, 2500, 1000, 100), after `link-delay-ms` (100). Link drop (0x36c bit 22), an empty mask or a
  netdev link-down take it down. State in 0x370; a change raises the vector of general interrupt map 3 (0x218c).
- 0x36c is mirrored into 0x374: every toggle handshake (statistics refresh, temperature, FW request, link drop, WoL)
  is acknowledged at once; a statistics toggle refreshes the mailbox counters and bumps the transaction id.
  0x378 is mirrored into 0x37c. RPCs (0x338) are answered at once with no payload.

## Data path

- 32 TX rings (0x7c00 + 0x40 n) and 32 RX rings (0x5b00 + 0x20 n), 16-byte descriptors, size = (len field) * 8, head
  read-only, the RX ring reset bit (25) zeroes its head. TX runs when the ring and TX buffer (0x7900 bit 0) are
  enabled; a frame is sent only once its EOP descriptor is before the tail. Descriptors with WB get DD (bit 20)
  written back; completion raises the ring's vector. Context descriptors (type 2, two per ring): VLAN insertion,
  LSO (MSS in len2 31:16). TX checksum (IPv4 header, TCP/UDP) and TSO through QEMU's `net_tx_pkt`.
- RX: unicast filters (38), promiscuous, broadcast, all-multicast; any enabled multicast hash filter accepts all
  multicast (the hash is not modelled). RSS when 0x54c0 bit 31: Toeplitz over the key (0x54d0/0x54d4) and the
  64 x 3-bit redirection table (0x54e0/0x54e4), ring = entry masked to the index bits in 0x54c0. Frames shorter than
  60 bytes are padded. Write-back: RSS type and hash, packet type (L3: IPv4 0, IPv6 1, other 3; L4: TCP 0, UDP 1,
  SCTP 2, other 3), VLAN strip (ring bit 29) with the tag, checksum checked/OK/bad bits when 0x5580 enables them,
  DD/EOP, length. Frames larger than one buffer (0x5b18, KiB) span descriptors; every one carries the total length.
  A full ring holds the frame in QEMU's queue until the tail moves.
- TX runs from a bottom half after the tail write (as a chip's DMA does), not inside the MMIO write. TX ring reset
  (control bit 25) zeroes the head; TX head write-back: with control bit 28 set, the head index is written as a
  32-bit word to the address in 0x7c1c/0x7c20 after each batch (Linux lists both registers in its register dump and
  keeps a 4 KiB `txhwb` alignment; Apple's driver uses them and takes no TX interrupts). 0x7c24 is stored only.
- Interrupts: status 0x2000 (write 1 clears, as 0x2050), mask set 0x2060 / clear 0x2070, auto-mask 0x2090. Per-ring
  vector maps 0x2100.. (Linux and OpenBSD layout). An auto-masked vector is held until a mask-set or status-clear
  write for it (Linux re-enables with mask-set, OpenBSD only clears status). MSI-X: one message per vector; MSI: one
  message for any; INTx: level = status & mask & !auto-masked.
- Moderation: 0x5a30 (RX) / 0x7b40 (TX): write-back interrupts or moderation; per-ring 0x5a40 / 0x8980: enable bit 1,
  min timer 15:8, max timer 24:16, in 2 us steps. The min timer restarts with each event, the max bounds the wait.
- Counters: DMA good packets/octets RX 0x6800/0x6808, TX 0x8800/0x8808 (64-bit), RX DMA drops 0x6818.

## Not modelled

LRO/RSC, header split, DCA, traffic-class scheduling and rate limiting (stored only), the per-vector interrupt
throttle registers 0x2800 + 4 n (stored only; Apple's driver writes them), the bit-banged interface Apple's driver
pokes at 0x3200/0x3334 before its reset (no answer; it carries on), PTP, MACsec, wake-on-LAN (only
acknowledged), MDIO and the PHY, SMBus/SFP, the MSM indirect window (reads 0), FW 1.x and 4.x APIs, host-loaded
firmware, UDP segmentation offload (QEMU's `net_tx_pkt` turns UDP GSO into IP fragments).

## Linux results (`deliver/guest/`, shared bzImage 7.3.8 with atlantic built in)

`deliver/guest/run-linux-test.sh` (host server `hostsrv.py`, `init`, `make-initramfs.sh`), 2026-12-14:

- `atlantic 0000:00:02.0` binds `0x1d6a:0x07b1 rev 0x02`; MAC 52:54:00:12:34:56 from the efuse shadow.
- carrier up, 10000 Mb/s full (`speed=2500`: 2500 Mb/s full); `link change old 0 new 10000` in dmesg.
- DHCP 10.0.2.15/24, ping 10.0.2.2 (0.14-0.25 ms).
- 32 MiB download, sha256 match: 1278-2982 Mbit/s; 24 MiB upload (nc POST), sha256 match: 347-1118 Mbit/s
  (spread from host load: four other agents' VMs and builds share the machine).
- MSI-X: 3 vectors in /proc/interrupts (two queue vectors + link), 2448-8446 interrupts during the transfers.
  INTx (`pci=nomsi`): IO-APIC 22, 1313 interrupts, all transfers pass.
- `ip link set down/up` x3: carrier back at 10000 each time (Linux soft-resets the chip on every up), ping, download
  and upload again with matching checksums.
- statistics: rx_bytes 35.9 MB / tx_bytes 25.3 MB after the first transfers (the driver refreshes them each second).
- no QEMU warnings; no driver errors in dmesg.

The Linux test was run again after the phase 2 model changes (bottom-half TX, head write-back): 0 failures.

## macOS results (Anthem headless machine, macOS 27.3 26C5056a, `nic=aqc107`, 3 GB, 2 CPUs, slirp)

### Apple's AppleEthernetAquantiaAqtion: attaches, cannot work on this platform

`M27_NET=1` (every Anthem stick) already roots `com.apple.driver.AppleEthernetAquantiaAqtion`; kcbuild pulls in its
libraries (mDNSOffloadUserClient, IOTimeSyncFamily) but not `AppleEthernetAquantiaAqtionFirmware` (a plug-in that
depends on the driver, not the other way round; matched on `AppleEthernetAquantiaAqtionFirmwareInterface`, which the
driver did not publish here). `...PortMonitor` matches `AppleARMIODevice`: ARM only. Black box only (Info.plist,
its log lines, ioreg, the model's trace, a packet capture, a RAM dump).

What it does on the model: matches as `pci1d6a,1` (the subsystem id), `IOModel` "AQC107-B0", reads
`IOFirmwareVersion` "3.1.121", resets the chip (FLB path), reads the MAC from the efuse shadow, sets a 1024-entry TX
and RX ring, TX head write-back (0x7c1c/0x7c20, control bit 28), per-vector throttling (0x2800), RX on vector 0, link
on 4, TX vector 6 masked; asks for 100M-10G in 0x368, statistics and pause in 0x36c; en0 comes up at
"10Gbase-T <full-duplex,flow-control>", IPv6 autoconfigures, DHCP sometimes completes. Then it breaks: every frame it
transmits past a point is zeros or another frame's bytes, and received unicast frames never reach the stack.

Why: it treats a multi-page DMA buffer pool as one contiguous range (slot k = base + 2 KiB x k). That holds only
behind an IOMapper (VT-d); Anathema has none (`dart=0` in the boot-args, AnathemaACPIPlatform hides DMAR), so device
addresses are physical and the pool's pages are scattered. Evidence: the zeros start on a 4 KiB boundary that moved
between boots (+0x3000, +0x15000, +0x1e000 into the TX pool), every frame after it is wrong, and a guest RAM dump
(QMP `pmemsave`) showed the transmitted frames in other physical pages. With QEMU's `intel-iommu` and an opt-in stick
that keeps DMAR visible and drops `dart=0` (`M27_VTD=1`, branch commit aa09ad7) AppleVTD loads but never becomes the
system mapper ("AppleVTD is not yet installed as gSystem", no AppleVTDDeviceMapper), so the result is the same, and
boot took 189 s instead of 30 s. Making VT-d work in Anathema is platform work, outside this card.

### AnathemaAQ (OpenBSD aq(4) port, `M27_NET_AQ=1`): passes

`deliver/macos/macos-test.sh t --reboot`, final run without tracing, 0 failures:

    AnathemaAQ: AQC107 (1d6a:07b1 rev 2), Atlantic B1, F/W 3.1.121, MAC 52:54:00:12:34:56, MSI-X
    AnathemaAQ: link up, 10000 Mbit/s full duplex
    PASS: AnathemaAQ attached; en0 media: autoselect (10Gbase-T <full-duplex>); DHCP 10.0.2.15
    PASS: ping 10.0.2.2 (0% loss, ~0.2 ms)
    PASS: download 33554432 bytes sha256 match, 716 Mbit/s (697 after down/up, 187 after the reboot)
    PASS: upload 25165824 bytes sha256 match, 138 Mbit/s (140, 124); 400 MB through nc: 479 Mbit/s
    PASS: ifconfig en0 down/up x3, address back, traffic again
    PASS: rebooted, adb back, DHCP, traffic again
    netstat -I en0 -b counts both directions (Ipkts via ifnet_stat_increment_in)

An earlier run with the model's full trace on (150 MB of log) also passed everything, at 174-284 Mbit/s down. The
upload ceiling is the one every driver sees with macOS over slirp (QUEUE.md). No panic in any AnathemaAQ run; one
unrelated boot panic in devfs (`devfs_dntovn: DN_DELETE set`, systemstats) on a stick with Apple's driver.
