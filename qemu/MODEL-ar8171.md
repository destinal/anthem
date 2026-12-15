# QEMU model: Qualcomm Atheros AR8171 / AR8161 / Killer E2200 family (`-device ar8171`)

`hw/net/ar8171.c` (patch `0010-hw-net-ar8171.patch` against `anthem-base`), GPL-2.0-or-later, written from scratch
from what Linux alx and FreeBSD alc(4) do with the chip (no public datasheet). Anthem: `nic=ar8171`.

## Identity

| Property | Default | Notes |
|---|---|---|
| PCI ID | 1969:10a1 (AR8171) | `device-id=0x1091` AR8161, `0xe091` Killer E2200, `0xe0a1` E2400, `0xe0b1` E2500; anything else is refused at realize |
| Subsystem | 1969:<device id> | not 1969:0091 rev 0, so neither driver turns on the AR8161 "link workaround" |
| Revision | 0x10 | AR816x rev B0 (`revision >> 3 == 2`): Linux max 4 DMA channels, B0 oscillator path in both drivers |
| BAR0 | 256 KiB, 64-bit memory | registers 0x0000-0x1fff, MSI-X table 0x2000, PBA 0x3000 (the real layout) |
| Capabilities | PM 0x40, MSI 0x48 (1 vector, 64-bit), PCIe v1 0x58, MSI-X 0x70 (16 vectors), DSN 0x100 | offsets matter: both drivers read the PCIe device control through the BAR0 mirror of config space |
| MAC | QEMU's `mac=` | the "OTP" |

On an Anthem machine: `anthem set ID qemu_args="-global ar8171.device-id=0xe091"`.

## What is modelled

- **Config-space mirror**: BAR0 0x000-0x1ff reads PCI config space; writes go through `pci_default_write_config`
  (Linux writes UE_SVRT 0x10c and MSIX_MASK 0x90 there; FreeBSD reads DEVICE_CTL at expcap+8). 0x200-0x2ff are the
  vendor registers (EFLD 0x204, SLD 0x218).
- **Station address**: PAR0/PAR1 (STAD0/1) loaded from the OTP at power-on and on MAC reset; an SLD (TWSI/eFuse)
  reload request (bit 11) reloads them and completes at once. EFLD reports no EEPROM and no flash.
- **MAC reset** (MASTER bit 0): self-clearing; clears the RFD producer (the AR816x reset handshake polls it), TPD
  producers, consumers, queue/MAC/DMA enables, ISR/IMR, statistics; keeps the PHY, the PCIe side, ring bases, MSI map
  and moderation registers (Linux does not rewrite MSI_MAP_TBL after its link-down reset). IDLE_STATUS always idle.
- **PHY** (internal Atheros gigabit PHY, ID 0x004d/0xd074, FreeBSD atphy "F1" model 7): MDIO register with
  EXECUTE/BUSY completing at once, clause-22 registers, vendor debug registers through 0x1d/0x1e (64 stored), MMD
  registers through EXT_MDIO (stored; DEVS1 reports PCS and AN). GPHY_CFG.EXT_RESET 0->1 is a PHY power-on;
  IDDQ/PWDOWN take the link down. Autonegotiation takes 300 ms and links at 1000/full against a partner that offers
  everything with pause; BMSR, ANLPAR, ANER, 1000BASE-T status, the PHY-specific status 0x11 (speed/duplex/resolved/
  link) follow it. PHY interrupt: IER 0x12, ISR 0x13 (read-to-clear, link up 0x400 / down 0x800) feeding ISR bit 12
  (GPHY), which follows the PHY's pending causes. QEMU `set_link` off/on is seen as a link change.
- **TX**: four priority rings of 16-byte TPDs (PRI0-3 base registers, shared high address, one ring count), 16-bit
  producer mailboxes (0x15f0/0x15f2/0x1618/0x161a, written with byte-lane masks so a 16-bit write only kicks its
  queue), consumer mailboxes written back; frames gathered up to EOP (an incomplete frame waits for the rest);
  LSOv2's length-only first TPD is skipped. Offloads: VLAN insertion (tag in TPD bits 31:16, wire order); custom
  checksum (Linux: start/offset in 2-byte units, sum from start including the seeded field); the AR816x IP/TCP/UDP
  flags with the L4 offset (FreeBSD: IPv4 header checksum recomputed; TCP/UDP summed from the L4 offset including
  the pseudo-header seed the driver leaves, as FreeBSD expects of the chip); TSO (LSOv1 IPv4, LSOv2 IPv6, MSS in bits
  30:18) through QEMU's `net_tx_pkt`. Short frames are padded when MAC_CFG.TX_AUTO_PAD is set. Optional CMB write of
  the TX consumer index when DMA_CFG.CMB_ENB.
- **RX**: RFD ring of 8-byte buffer addresses with a 16-bit producer mailbox (0x15e0; buffers [consumer, producer)
  are the chip's), RRD ring of 16-byte return descriptors the chip fills in order (word0 first RFD index and count,
  word2 VLAN tag and protocol id, word3 length with FCS, error/cast bits and the "updated" bit 31, written last).
  Buffer size from RX_BUF_SIZE; a frame larger than one buffer spans several RFDs (count in RRD); the FCS is stored
  and counted. Frames over FRAME_SIZE are dropped. Unicast (PAR), broadcast, multicast hash (64 bits, CRC32-BE,
  `crc >> 31` selects MAR0/MAR1, bits 30:26 the bit), ALLMULTI, PROMISC. VLAN stripping on MAC_CFG.VLAN_TAG_STRIP.
  RX checksum check always on (IPv4 header, TCP/UDP over IPv4/IPv6): RRD protocol id and the L4/IPv4 error bits. No
  free buffer: ISR RD0_UNDERRUN and the frame waits in QEMU's queue until the producer moves.
- **Interrupts**: ISR (bits 30:0 write-1-to-clear, bit 31 the disable switch written as a value; read-to-clear with
  MASTER.INTR_RD_CLR) and IMR. INTx level; MSI on the 0->1 edge of (ISR & IMR & !DIS); MSI-X per vector, causes
  mapped by MSI_MAP_TBL1/2 (RX queues, TX queues), everything else vector 0; a cause raised while a vector is masked
  is left in the PBA by QEMU and delivered on unmask (how Linux "acks"). Moderation: MASTER bits 10/11 enable the two
  halves of IM_TIMER (2 us ticks); RX/TX completion causes are held until the timer expires.
- **Statistics**: the 49 MIB counters at 0x1700 (struct smb order), read-to-clear; the SMB block (the same 49 words
  plus "updated" = 1) DMA'd to SMB_BASE_ADDR on the SMB timer (DMA_CFG.SMB_ENB, !SMB_DIS) or DMA_CFG.SMB_NOW, raising
  ISR bit 0.
- Everything else (PM_CFG, MISC*, SERDES, LPI, DRV, RSS keys, ...) is stored and read back.

## Not modelled

RSS and the RX queues 1-7 (one RX ring), header split, wake-on-LAN, ASPM and the oscillator/serdes behaviour, EEPROM
and flash, MSI_RETRANS (MSI is edge-only), pause frames, half-duplex collisions, the AR813x/AR815x (L1C/L2C) chips.

## Linux test (alx, Linux 7.3.8 `linux-test/bzImage`)

Guest: `guest/init`, `guest/make-initramfs.sh`, `guest/run.sh` (takes and binds a VM slot, runs QEMU under
`timeout 300`), `guest/hostserver.py`, `guest/monitor.py`. `run.sh full`, `run.sh flap`, `DEVID=0xe091 APPEND=pci=nomsi
run.sh full`. `-m 384`, no QEMU warnings in any run.

| Run | Result |
|---|---|
| probe | `alx 0000:00:02.0 eth0: Qualcomm Atheros AR816x/AR817x Ethernet [52:54:00:12:34:56]` |
| full, AR8171, MSI-X | carrier 1000/full, DHCP 10.0.2.15, ping 5/5, 32 MiB download md5 OK 839 Mbit/s, 24 MiB upload md5 OK 360 Mbit/s; 3x `ip link set down/up` each followed by DHCP, ping, download (1579 / 1118 / 866 Mbit/s); upload again 341 Mbit/s; `/proc/interrupts` PCI-MSIX vector 0 (misc) and vector 1 (`eth0-TxRx-0`, 2364 after the transfers); statistics rx 82074 pkts / tx 36606 pkts, 0 errors |
| full, E2200 (0xe091), INTx (`pci=nomsi`) | same list passes; IO-APIC 22 fasteoi 4833 interrupts; downloads 178-1342 Mbit/s, uploads 129-347 Mbit/s |
| flap, AR8171, MSI-X | `set_link n0 off/on` through the monitor: alx "Link Down" (its MAC reset and ring reload path), "NIC Up: 1 Gbps Full", the misc vector counted the 2 PHY interrupts, DHCP, ping and a 32 MiB download (1491 Mbit/s) after |

Linux alx turns TSO and checksum offload off by default (only `hw_features` set) and busybox has no ethtool, so the
TSO, custom-checksum and RX-checksum paths were not exercised by Linux.

## macOS test (AnathemaALC, Anthem headless machine, `nic=ar8171`, memory=3G cpus=2)

Script: `macos/macos-test.sh ID [--reboot]`.

| Run | Result |
|---|---|
| AR8171 (default), MSI-X, `--reboot` (final, no tracing) | AnathemaALC attached ("Atheros AR8171 PCIe Gigabit Ethernet (1969:10a1 rev 0x10), MAC 52:54:00:12:34:56, MSI-X"), en0 `autoselect (1000baseT <full-duplex>)` active, DHCP 10.0.2.15, ping 5/5, 32 MiB curl download md5 OK 548 Mbit/s, 24 MiB upload md5 OK 111 Mbit/s; 3x `ifconfig en0 down/up` (inactive while down, address back) then ping/download 469 / upload 82 Mbit/s; `reboot`, adb back, DHCP, ping, download 606 / upload 101 Mbit/s; `netstat -I en0` Ipkts 40853 Opkts 29361, 0 errors; no panic. 0 failures |
| AR8171, MSI-X, `--reboot` (first run) | same list, 0 failures; downloads 102-655 Mbit/s, uploads 109-135 Mbit/s |
| Killer E2200 (`-global ar8171.device-id=0xe091`), MSI (alc(4) leaves MSI-X off on Killer parts) | same list without reboot, 0 failures ("Killer E2200 Gigabit Ethernet (1969:e091 rev 0x10) ... MSI"); downloads 475-545, uploads 106-125 Mbit/s (with `-trace ar8171_tx -trace ar8171_irq` on). Oerrs 2: frames macOS sent during the down/up windows, dropped by the driver while the link was down |
| E2200, link flap with `anthem qmp t set_link` | `AnathemaALC: link down`, en0 inactive; on again `link up, 1000 Mbit/s full duplex, flow control`, en0 active, address kept, ping 3/3 |

The upload rate (~80-135 Mbit/s) is the macOS-over-slirp ceiling the coordinator measured with Apple's own VirtIO
driver too (QUEUE.md), not this driver. The TX trace of the E2200 run showed all 59531 TPDs with flags 0x80000000
(EOP only): macOS 27 never requested checksum offload, although AnathemaALC offers IP/TCP/UDP TX checksums (en0
shows `options=400<CHANNEL_IO>`, no TXCSUM).

## Not tested by anything

TSO (LSOv1/LSOv2), the custom checksum, the AR816x IP/TCP/UDP checksum flags, the RX checksum report, VLAN insertion/stripping, the SMB DMA and the CMB:
neither driver turns them on here (Linux alx leaves offloads off, AnathemaALC and FreeBSD use the MIB registers and
the consumer mailbox, and macOS 27 never asked AnathemaALC for TX checksum offload). Multi-RFD frames (jumbo) were not
sent.
