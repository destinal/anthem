# QEMU `yukon`: Marvell Yukon-2 88E8057 (and 88E8040, 88E8056)

`hw/net/yukon.c` in patch `0017-hw-net-yukon.patch` (on top of QEMU 11.1.4 + Anthem's patches, tag `anthem-base`),
written from scratch: QEMU has no Yukon model and no close relative. References: what Linux's sky2 and OpenBSD's msk(4)
do with the chip, and their register headers (`sky2.h`, `if_skreg.h`). GPL-2.0-or-later like QEMU.

    -device yukon,netdev=n0                      88E8057 Yukon Ultra 2, 11ab:4380, chip id 0xBA rev 0 (default)
    -device yukon,netdev=n0,device-id=0x4364     88E8056 Yukon EC Ultra, chip id 0xB4 rev 3 (B0)
    -device yukon,netdev=n0,device-id=0x4354     88E8040 Yukon FE+, chip id 0xB8 rev 0 (A0), 10/100 PHY
    Anthem: nic=yukon; variants with  anthem set ID qemu_args="-global yukon.device-id=0x4354"

## What is modelled

- **PCI**: BAR0 64-bit memory, 16 KiB (the whole register file; sky2 maps exactly 0x4000), BAR2 256-byte I/O onto the
  same registers. Capabilities where the real chip has them, around the chip registers in config space: PM 0x48, MSI
  (one vector, 64-bit) 0x5c, PCIe v1 0xe0, AER 0x100. PCI_DEV_REG1/2 (0x40-0x47) and REG3-5/CFG_REG_0/1/PSM (0x80-0x9f)
  are writable storage. The **config-space mirror at BAR0 0x1c00** (0x1d00 = AER) reads and writes the real config
  space; sky2 uses it for every config access.
- **Block 0 interrupts**: B0_ISRC (raw), B0_IMSK, B0_HWE_ISRC (always 0), and the Yukon-2 "special" set: reading
  B0_Y2_SP_ISRC2 (0x1c) or EISR (0x24) returns ISR & IMSK and **masks the interrupt**; ICR (0x2c) = 2 or a LISR (0x28)
  read unmasks it (re-raising if anything is pending). SW interrupt through B0_CTST bits 7/6 (sky2's MSI self-test).
  MSI on the rising edge of (ISR & IMSK & !masked), else INTx level.
- **Identification** (loaded "from the EEPROM" on every software reset): B2_MAC_1/2/3 (0x100/0x108/0x110), PMD type
  'T' (copper), B2_MAC_CFG rev<<4, chip id, B2_E_0 = 0 (no RAM buffer, so sky2 skips its RAM-buffer and rx-hung paths),
  B2_Y2_HW_RES = 1 link. B0_CTST CS_RST_SET resets the chip's registers and state (not PCI config space).
- **GMAC** (0x2800): GM_GP_STAT follows the PHY; GP_CTRL TX/RX enable; RX control (unicast filter on the two source
  addresses, 64-bit multicast hash = low 6 bits of the big-endian CRC, promiscuous when both filters are off, CRC strip;
  without strip the model appends a computed FCS); SMI port (GM_SMI_CTRL/DATA, read-valid and busy bits complete at
  once); **MIB counters** at 0x2900-0x2a5f as 32-bit values in two 16-bit halves (64-bit octet counters as two of
  those), clear-on-read while GM_PAR_MIB_CLR is set: unicast/broadcast/multicast frames and good octets for both
  directions plus the frame-size buckets.
- **PHY at SMI address 0** (others answer 0xffff): an 88E1149-style gigabit PHY (ID 0x0141/0x0cb1; FE+: 88E3016-style
  10/100, 0x0141/0x0e61). IEEE registers 0-15, Marvell specific control/status (16/17), interrupt mask/status (18/19,
  status clear-on-read, drives ISR bit 4 PHY1 as a level), extended control (20), page select at 22 on the gigabit PHY
  (pages 0-7 for registers 16-31; on the FE+ register 22 is LED control, no paging). Autonegotiation completes 20 ms
  (virtual) after a reset, restart, power-up or GPHY reset release, against a partner that advertises everything with
  symmetric pause; result 1000/full (FE+ 100/full) resolved against our ANAR/1000T control. Link follows the netdev
  (`set_link`), the PHY power-down bit and GPHY_CTRL reset.
- **RX queue 1 and async TX queue 1 through their prefetch units** (0x450 / 0x6d0: control, last index, list address,
  get index (chip), put index (driver)). List elements: ADDR64 (sticky high address), PACKET, BUFFER (a frame spills
  over several), TCPSTART (RX checksum start), TCPxxx (TX checksum start/write offsets), VLAN (TCI for insertion),
  LRGLEN (old-LE chips: MSS + headers) / MSS (FE+), LARGESEND / LSOV2 (TCP segmentation, IPv4 and IPv6 headers
  rebuilt per segment), EOP. TX checksum: CALSUM with the driver's offsets on the 88E8057/8056; on the FE+ (sky2's
  AUTO_TX_SUM) the chip finds the L3/L4 headers itself. VLAN insertion with INS_VLAN; VLAN stripping when RX_GMF_CTRL_T
  turns it on (an RXVLAN status LE then precedes RXSTAT).
- **Status list** (0xe80..): RXSTAT (GMAC status word with length, RX_OK, broadcast/multicast/VLAN bits), RXCHKS
  (88E8057/8056 with BMU_ENA_RX_CHKSUM: both halves = 16-bit ones'-complement sum from the TCPSTART offset, default
  14, as little-endian words, written *before* its RXSTAT), FE+ css checksum bits on RXSTAT (IPv4/IPv6, TCP/UDP,
  checksum OK, fragment), TXINDEXLE after each batch of transmitted LEs. OWN bit set, STAT_PUT_IDX advanced after the
  LE is in memory. Interrupt moderation with the ISR timer (STAT_ISR_TIMER_INI ticks at 125 MHz, FE+ 50 MHz).
  Status-interrupt race: STAT_CTRL "clear IRQ" leaves Y2_IS_STAT_BMU set when an LE was posted after the driver last
  read STAT_PUT_IDX (sky2) or ISRC2 (msk), standing in for the chip's level timer.
- Everything else in the register file (RAM-buffer, transmit arbiter, FIFO, LED, timer, ASF, TWSI registers) is plain
  storage; the command registers drivers poll (BMU Q_CSR reads idle, prefetch control, status control, GMAC/GPHY
  control) keep their state as the drivers expect.

## Not modelled

The second port (dual-port parts), the RAM buffer, ASF/IPMI, wake-on-LAN, VPD (sky2 reads it only for `ethtool -e`),
TWSI, the descriptor-poll and timestamp timers, RSS hashing (sky2 enables RXHASH but never needs a hash LE), jumbo
frames beyond ~9 KiB, MSI-X (the chips have none), link speed throttling (an FE+ at "100 Mbit/s" moves frames as fast
as slirp does), migration (the device is marked unmigratable).

## Linux (sky2, shared bzImage 7.3.8), `deliver/guest/run.sh`

Guest: `deliver/guest/init` + `make-initramfs.sh` (busybox), host side `hostserver.py`; `run.sh` takes a VM slot, boots
`-m 384 -smp 2`, 32 MiB random blob download (md5), 24 MiB base64 upload (md5 from the host), 3x `ip link set
down/up` with ping + download after each, statistics, /proc/interrupts.

| Run | Result |
|---|---|
| 88E8057, MSI | "Yukon-2 UL 2 chip revision 0", "Link is up at 1000 Mbps, full duplex, flow control both", DHCP 10.0.2.15, ping, download 671/895/813/959 Mbit/s md5 OK, upload 371/567 Mbit/s md5 OK, 3x down/up, rx_packets 128322 / tx_packets 5181 (TSO), 27018 interrupts on PCI-MSI, rx/tx errors 0, no QEMU warnings |
| 88E8057, `pci=nomsi` | same; interrupts on IO-APIC 22-fasteoi; download 639-1790 Mbit/s, upload 464/927 Mbit/s |
| 88E8056 EC Ultra | "Yukon-2 EC Ultra chip revision 3", 1000/full, all transfers md5 OK (154-1790 Mbit/s down, 162/498 up) |
| 88E8040 FE+ | "Yukon-2 FE+ chip revision 0", "Link is up at 100 Mbps", all transfers md5 OK (1.3-1.9 Gbit/s down: no speed throttling) |

All runs with `-d guest_errors`: QEMU printed nothing. No "receive checksum problem" or hw csum warnings: sky2's
default TSO, TX checksum and RX checksum (CHECKSUM_COMPLETE) all work against the model.

## macOS 27.3 (AnathemaMSK, port of OpenBSD msk(4)), Anthem headless machine, `nic=yukon`, 3G / 2 CPUs

Stick: `anthem stick t build` (M27_NET=1 M27_NET_MSK=1, kext built on Linux with kextld, ~60 s). Guest script
`deliver/guest/mac-test.sh` (curl download/upload against `hostserver.py`, md5).

| Check | Seen |
|---|---|
| attach | `AnathemaMSK: Yukon-2 Ultra 2 (0x0), 11ab:4380, MSI`, `eephy at phy 0: 88E1149, rev. 1`, `address 52:54:00:12:34:56` |
| link | `AnathemaMSK: link up, 1000 Mbit/s full duplex`; `ifconfig en0`: `media: autoselect (1000baseT <full-duplex>)`, `status: active` |
| DHCP | `ipconfig getifaddr en0` = 10.0.2.15 |
| ping | `ping -c 5 10.0.2.2`: 5/5, 0.18-0.36 ms |
| download | 32 MiB, md5 OK, 0.38-1.26 Gbit/s over several runs (host shared with other VMs) |
| upload | 24 MiB, md5 OK on the host, 116-152 Mbit/s (the known macOS-over-slirp upload ceiling, see NOTES) |
| down/up | `ifconfig en0 down/up` x3: inactive, then active, ping + md5-checked download after each |
| reboot | `reboot`, `anthem wait t adb`: uptime 16 s, driver attaches again, ping + download + upload OK |
| link flap | QMP `set_link n0 off/on`: `link down`, `link up, 1000 Mbit/s full duplex`, ping after |
| netstat | `netstat -I en0` Ipkts/Ibytes count (129354 packets / 142 MB after 4x32 MiB down), not doubled |
| variants | 0x4364: `Yukon-2 EC Ultra rev. B0 (0x3)`, 1000/full; 0x4354: `Yukon-2 FE+ rev. A0 (0x0)`, `88E3016`, 100/full: DHCP, ping, download/upload md5 OK, down/up |
| panics | none (`anthem logs t serial`: 0 panic lines) |
