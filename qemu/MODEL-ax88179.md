# usb-ax88179: ASIX AX88179 (and AX88178A) USB gigabit Ethernet in QEMU

Patch `0016-hw-net-ax88179.patch` (on `anthem-base`): `hw/usb/dev-ax88179.c`, `CONFIG_USB_AX88179` in `hw/usb/Kconfig`,
its `meson.build` line and trace events. A USB device, not PCI:

    -device qemu-xhci,id=xhci -netdev user,id=n0 -device usb-ax88179,bus=xhci.0,netdev=n0
    -global usb-ax88179.product-id=0x178a      # the AX88178A instead (USB 2.0 only)

Anthem's `nic=ax88179` already gives `-device usb-ax88179,bus=xhci.0,netdev=n0`.

A second, separate patch, `0016-xhci-short-packet-ioc.patch`, fixes QEMU's xHCI controller (not my model): without it
**macOS's bulk-in transfers stall** on any USB device that sends short packets (see below). It needs a human decision,
since it changes a QEMU device every machine uses.

## What is modelled

- **USB identity**: 0b95:1790, bcdDevice 0x0100 (0x0200 would be the AX88179A, 0x0300 the AX88772D, which the drivers
  tell apart by it), "ASIX Elec. Corp." / "AX88179", serial = the MAC. One configuration, interface 0 class
  ff/ff/00, three endpoints: 0x81 interrupt (16 bytes, bInterval 11 = 128 ms), 0x82 bulk in, 0x03 bulk out.
  Full-, high- and SuperSpeed descriptor sets (SS: bcdUSB 0x0300, ep0 2^9, bulk 1024 with burst 3, companion
  descriptors, bMaxPower in 8 mA units); on qemu-xhci it attaches at 5 Gbit/s. AX88178A: 0b95:178a, full and high
  speed only.
- **Vendor control requests** (`bmRequestType` 0xc0 / 0x40): bRequest 1 = the 256-byte MAC register file (wValue =
  first register, wLength = bytes); 2 = the PHY (wValue = PHY address, wIndex = register); 4 = one EEPROM word per
  2 bytes (wValue = word); 5 = the 64-byte eFuse; 6 = reload node ID; 0x81 (Linux's TX-FIFO poll) reads zero. Other
  vendor reads answer zeros, writes are accepted (both traced).
- **MAC registers with behaviour**: 0x02 USB uplink (1 FS, 2 HS, 4 SS, from the speed the device is attached at); 0x03
  general status bit 2 (UA2 silicon); 0x07..0x0a EEPROM access through SROM_ADDR/DATA/CMD (read and write, never
  busy); 0x0b RX_CTL (START, PRO, AMALL, AB, AM: Linux's bit names, which OpenBSD's writes also satisfy); 0x10 node
  ID (loaded from the EEPROM/eFuse MAC at reset); 0x16 multicast hash (CRC-32 big-endian >> 26); 0x22 medium status
  (RECV_EN gates reception); 0x26 PHYPWR_RSTCTL (IPRL low holds the PHY in reset, its rising edge resets and
  restarts it); 0x2e bulk-in queue control (byte 3 = buffer KiB - 1 limits aggregation); 0x34 RX_COE, 0x35
  TX_COE. Everything else is plain storage.
- **EEPROM** (256 words): MAC in words 0..2, a valid Linux checksum (bytes 6..10), LED word 0x42, auto-detach word
  0x43 = 0. **eFuse** (64 bytes): MAC and a valid folded checksum. Linux finds the EEPROM valid; OpenBSD reads 0x43.
- **PHY** at MDIO address 3, RTL8211-style (ID 0x001c/0xc915: OpenBSD would attach rgephy): BMCR reset/restart AN/power
  down, BMSR, ANAR/ANLPAR, 1000BASE-T control/status, extended status, MMD access (regs 13/14, storage, EEE
  capability 0 so Linux leaves EEE off), PHY-specific status 0x11 (speed, duplex, resolved, link), page select 0x1f
  (pages 1..7 are storage: the LED and EEE pokes of both drivers land there). Autonegotiation completes 300 ms after a
  restart; always 1000/full with a partner advertising 10/100 and 1000. `set_link off` drops it.
- **Bulk in**: frames queued from the netdev (up to 128 frames / 96 KiB, then the netdev queue holds them) and
  aggregated into one transfer as the chip does it: per frame `ee ee` + frame (padded to 60) + 4-byte FCS, padded to
  8 bytes; then one header per frame (length << 16, RX_OK, L3 type IPv4/IPv6 in bits 5..6, L4 type UDP/TCP in bits
  2..4, multicast bit 15, L3/L4 checksum error bits when RX_COE asks for checking: the model really verifies them);
  then the trailer (header offset << 16 | count). No frames: NAK, and `usb_wakeup` from a bottom half when frames
  arrive, so a burst goes up in one transfer (typically 12 frames per 19 KiB transfer during a download).
- **Bulk out**: a stream of 8-byte headers (length, then MSS | padding flags 0x80008000) and frames; a zero-length
  header with the padding flag ends the transfer (OpenBSD), a short transfer drops trailing filler (Linux's extra
  byte). MSS != 0 is TCP segmentation offload: the model cuts the frame into MSS-sized segments (IPv4 and IPv6,
  IP ID, sequence numbers, FIN/PSH on the last, CWR on the first). TX_COE: IPv4 header and TCP/UDP checksums
  recomputed from scratch (whatever the driver left in the field).
- **Interrupt endpoint**: 8 bytes, bit 16 of the first word = link; sent on every link change and every 128 ms (Linux's
  usbnet only reacts when it differs from the carrier, so periodic reports are harmless and catch a missed change).

Not modelled: statistics counters (neither driver reads any), wake-on-LAN/monitor mode behaviour (stored only),
jumbo frames beyond 9216 bytes, the AX88179A/AX88772D framing differences (filler headers), pause frames, EEE,
USB suspend/LPM, real aggregation timers (the model sends what it has when polled).

## Linux (ax88179_178a, shared bzImage 7.3.8), guest in `guest/`

`guest/run.sh full` (takes a VM slot, `-m 384`, qemu-xhci + usb-ax88179, `-netdev user`). No QEMU warnings in any run.

| | AX88179 (default) | AX88178A (`product-id=0x178a`) |
|---|---|---|
| probe | `ax88179_178a 2-1:1.0 eth0: register ... ASIX AX88179 USB 3.0 Gigabit Ethernet`, 5000 Mb/s, USB 3.00 | `... ASIX AX88178A USB 2.0 Gigabit Ethernet`, 480 Mb/s, USB 2.10 |
| link | carrier after ~1 s, speed 1000 duplex full ("Link status is: 1") | same |
| DHCP / ping | 10.0.2.15 / 5 of 5 | same |
| 32 MiB download (md5) | OK, 0.9-1.0 Gbit/s on a quiet host (106-426 Mbit/s while the host was at load 24) | OK, 548-706 Mbit/s |
| 24 MiB upload (md5) | OK, 250-275 Mbit/s (TSO frames, MSS 1460, segmented by the model) | OK, 283-523 Mbit/s |
| 3x `ip link set down/up` + ping + download | OK | OK |
| statistics | rx_packets 130619, tx_packets 25419, 0 errors, 0 dropped | 129033 / 17119, 0 errors |
| interrupts | the xHCI's MSI-X vector counts (46476 for the run) | same |

Same results with the xHCI patch applied (Linux ignores the extra IOC events: XHCI_SPURIOUS_SUCCESS).

## macOS 27.3 (AnathemaAXEN, port of OpenBSD axen(4)), Anthem headless machine, nic=ax88179, memory=3G cpus=2

With `0016-xhci-short-packet-ioc.patch`. Test script: `macos/mactest.sh` (curl against `guest/hostserver.py`).

- Attach: `AnathemaAXEN: AX88179 (bcdDevice 0100) at SuperSpeed, MAC 52:54:00:12:34:56`; `en0` with
  `media: autoselect (1000baseT <full-duplex>)`, `status: active`; `AnathemaAXEN: link up, 1000 Mbit/s full duplex`.
- DHCP 10.0.2.15; ping 10.0.2.2 5/5; 32 MiB download md5 OK, 214-274 Mbit/s; 24 MiB upload (curl --data-binary)
  md5 OK, 63-88 Mbit/s (TX checksum offload through the model); 3x `ifconfig en0 down/up` then ping and download OK;
  `reboot` five times, traffic OK after each; no panic.
- AX88178A (`qemu_args="-global usb-ax88179.product-id=0x178a"`): `AnathemaAXEN: AX88178A (bcdDevice 0100) at high
  speed`, link 1000/full, DHCP, ping 5/5, 32 MiB download md5 OK (132 Mbit/s), 24 MiB upload md5 OK (51 Mbit/s).
- netstat counts input (the driver calls `ifnet_stat_increment_in`): Ipkts 199324, Ierrs 0, Opkts 119287, Oerrs 2
  (frames offered while the link was coming back after a down/up).
- Without the xHCI patch: receive stalls after 0-3 bulk-in transfers on every untraced boot (DHCP falls back to
  169.254); transmit and the interrupt pipe keep working.

## The QEMU xHCI bug (patch `0016-xhci-short-packet-ioc.patch`)

macOS queues a bulk-in TD of several TRBs when the receive buffer is not physically contiguous: first TRB `CH|ISP`,
last TRB `IOC`. When the device's short packet ends inside the first TRB, QEMU's `xhci_xfer_report` raises the
Short Packet event for it (ISP) and then marks the TD reported, so the IOC TRB gets no event. QEMU advertises
xHCI 1.0; a 1.0 controller still raises the IOC event (Linux knows it as `XHCI_SPURIOUS_SUCCESS`, a quirk set for
every host newer than 0.96, and drops it). macOS waits for it, never completes the transfer, and the pipe stays
wedged (even `IOUSBHostPipe::abort` does not return it). The patch raises that IOC event, with the residual of the
whole TD as its length. Found with `-trace usb_xhci_fetch_trb -trace usb_xhci_queue_event` (TRB control 0x415 then
0x421; tracing slows QEMU enough that the buffers sometimes came out contiguous and the bug hid).
