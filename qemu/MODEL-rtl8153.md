# usb-rtl8153: Realtek RTL8153 USB 3 gigabit Ethernet in QEMU

`qemu-src/hw/usb/dev-rtl8153.c` (patch `0015-hw-usb-rtl8153.patch`, on top of `anthem-base`). A USB device for
QEMU's xHCI: `-device qemu-xhci,id=xhci -netdev user,id=n0 -device usb-rtl8153,bus=xhci.0,netdev=n0`. Anthem's
`nic=rtl8153` builds that command line already.

## Properties

| property | default | meaning |
|---|---|---|
| `vendorid`, `productid` | `0x0bda`, `0x8153` | USB IDs, so any brand's ID can be tried (e.g. TP-Link UE300 `0x2357`/`0x0601`) |
| `bcddevice` | `0x3000` | bcdDevice |
| `chipver` | `0x5c20` | PLA_TCR1 version bits: `0x5c00`..`0x5c30` RTL8153 (Linux RTL_VER_03..06), `0x6000`/`0x6010` RTL8153B |
| `ecm` | `on` | offer configuration 2 (CDC ECM); `off` leaves only the vendor configuration |
| `mac`, `netdev` | | as for any NIC |

In Anthem: `anthem set t qemu_args="-global usb-rtl8153.vendorid=0x2357 -global usb-rtl8153.productid=0x0601"`.

## What is modelled

- **USB**: SuperSpeed (bcdUSB 3.00, 1024-byte bulk, burst 3), high speed and full speed descriptor sets; strings
  "Realtek" / "USB 10/100/1000 LAN" / MAC (iMACAddress) / serial. Device class 0, two configurations:
  1. **vendor** (class ff/ff/00): bulk IN 0x81, bulk OUT 0x02, interrupt IN 0x83 (2 bytes, bInterval 8).
  2. **CDC ECM**: interface 0 (2/6/0, header + union + Ethernet functional descriptors, interrupt 0x83, 16 bytes),
     interface 1 alt 0 (no endpoints) / alt 1 (bulk 0x81, 0x02).
  Standard requests desc.c does not answer are handled (endpoint CLEAR_FEATURE(halt), interface/endpoint GET_STATUS,
  U1/U2/LTM SET/CLEAR_FEATURE, function suspend).
- **Vendor protocol**: control request 5 (0xc0 read / 0x40 write), wValue = OCP address, wIndex bit 8 = PLA (MAC)
  space, else the USB space, low byte = byte enables. Both 64 KB spaces are storage, with the bits drivers poll or that
  change the data path modelled: version in PLA 0xe612, TCR0 TX_EMPTY, BOOT_CTRL AUTOLOAD_DONE, OOB_CTRL
  LINK_LIST_READY/FIFO empty, PLA 0xe000 bit 8, SFF_STS_7 RE_INIT_LL self-clearing, CR (RST self-clearing, RE/TE gate
  the receiver and transmitter), MISC_1 RXDY_GATED_EN, RCR filter bits, MAR multicast hash (byte 7 - h/8), RMS,
  CPCR RX VLAN stripping, PHYSTATUS (1000/full/link/flow control), EXTRA_STATUS CUR_LINK_OK, RSTTALLY and the tally
  counters at 0xe890, USB_USB_CTRL RX_AGG_DISABLE. MAC address in IDR (0xc000) and BACKUP (0xd000).
- **PHY**: the OCP space behind the PLA window 0xb000-0xbfff (base nibble from PLA_OCP_GPHY_BASE 0xe86c): MII
  registers at 0xa400 + 2*reg (BMCR reset/restart complete at once, power down takes the link down, BMSR/ANLPAR/
  STAT1000 report a 1000/full partner), OCP_PHY_STATUS = LAN_ON, SRAM and SRAM2 indirect windows, the PHY patch
  request/ready handshake (0xb820 bit 4 -> 0xb800 bit 6).
- **Data path, vendor**: bulk IN packs as many queued frames as the host buffer holds, each `rx_desc` (24 bytes:
  length incl. FCS, IPv4/IPv6/TCP/UDP checksum-checked bits and fail bits computed from the frame, VLAN tag) + frame +
  4-byte FCS (zeros), 8-byte aligned; one frame per transfer when RX_AGG_DISABLE. Bulk OUT parses `tx_desc` (8
  bytes) + frame, 4-byte aligned, across packets of one transfer; FS/LS segments are joined; TCP/UDP/IPv4 checksum
  offload, large send (GTSENDV4/V6 with MSS) and VLAN insertion through QEMU's net_tx_pkt. Interrupt IN answers every
  poll with the link bit (0x0004), paced by the xHCI's bInterval handling.
- **Data path, ECM**: one frame per bulk IN transfer (a frame larger than the host buffer continues in the next
  transfer, a ZLP follows an exact fit), bulk OUT frames end at a short packet. SET_ETHERNET_PACKET_FILTER is honoured
  (promiscuous/broadcast/directed/multicast); multicast filter lists are accepted and all multicast passes.
  ConnectionSpeedChange (1 Gbit/s) then NetworkConnection after SET_CONFIGURATION, after the data interface's alt 1 is
  selected, and on every link change.
- Receive queue of 64 frames; while the receiver is off frames are dropped, while it is full they stay in QEMU's queue.
- Trace events `usb_rtl8153_*` (configuration and interface changes, every register access, ECM notifications and
  filter, bulk transfers, drops, unhandled requests).

## What is not modelled

- The chip's MCU: code written to 0xf800.. and the break-point registers is stored and ignored (Apple's patcher
  writes there, see below). No firmware is needed or loaded.
- NCM configuration (later chips), power management (U1/U2, UPS, ALDPS, runtime suspend: registers are storage),
  EEE, WOL, flow control frames, speeds other than 1000/full, jumbo frames above 9 KB, rx early timeout/size
  (frames are returned as soon as they are queued), statistics beyond the tally counters.
- Migration (`unmigratable`, like usb-net).

## Linux results (shared bzImage, `deliver/linux-guest/run-linux-test.sh`, guest `-m 384`)

Vendor mode, r8152 (`run-linux-test.sh`), 2026-12-14, 0 failures:
- r8152-cfgselector picks configuration 1, r8152 binds `2-1:1.0` on 0bda:8153 at 5000M (SuperSpeed); missing
  `rtl_nic/rtl8153a-3.fw` is only a warning; `carrier on`.
- link 1000 Mb/s full; DHCP 10.0.2.15; ping 10.0.2.2 0.18-0.47 ms.
- 32 MiB download sha256 OK at 571 Mbit/s (655 after down/up), 24 MiB upload sha256 OK at 438 Mbit/s (419).
  A traced run showed 3834 of 6338 transmits were TSO (GTSENDV4) frames.
- xHCI MSI-X interrupts counted (6555 during the transfers; the adapter's completions are xHCI interrupts).
- `ip link set down/up` x3: carrier back each time at 1000 Mb/s, traffic again; statistics moved.
- No QEMU warnings (the only stderr lines were the traced configuration changes).

ECM, cdc_ether (`APPEND=drv=cdc_ether run-linux-test.sh ,vendorid=0x1234,productid=0x5678`: an ID r8152's
cfgselector does not claim, so Linux's generic chooser takes the CDC configuration), 0 failures:
- cdc_ether binds `2-1:2.0` as usb0 on configuration 2; speed 1000 from ConnectionSpeedChange; DHCP; ping;
  32 MiB down 455 / 389 Mbit/s, 24 MiB up 123 / 122 Mbit/s, sha256 OK; down/up x3; packet filter requests seen.

## macOS results (Anthem headless machine, `memory=3G cpus=2`, `nic=rtl8153`, stick with `M27_NET_URE=1`)

Apple's own path works; no driver of ours. `deliver/macos-test.sh t PORT BLOB`, 2026-12-14:

| IDs | result |
|---|---|
| 0bda:8153 (generic) | all checks passed, also after a guest reboot |
| 2357:0601 (TP-Link UE300, in the patcher's list) | all checks passed, also after a guest reboot |
| 045e:07c6 (Microsoft, an RTL8153 ID not in the patcher's list) | en0 up with DHCP; no patcher (not run through the full list) |
| 0bda:8153, `chipver=0x6010` (RTL8153B) | patcher loaded its code (result 0x0), en0 up with DHCP (not run through the full list) |
| 0bda:8153, `chipver=0x1234` (unknown version) | patcher "finished submitting code with result: 0xe00002bc", en0 up anyway (not run through the full list) |

What happens (seen in the model's trace and the serial log): the host sets configuration 1; the patcher
("AppleUSBRealtek8153Patcher starting probe", "opened device.") reads PLA 0xe610 (the version), writes a few USB/PLA
registers, clears the MCU break points, writes MCU code to 0xf800.. of both spaces and sets break points ("finished
submitting code with result: 0x0."); then AppleUSBCDCCompositeDevice selects configuration 2 (`kUSBCurrentConfiguration`
= `kUSBPreferredConfiguration` = 2), AppleUSBECMControl ("allocateResources: returning 1, INT EP 0x83") and
AppleUSBECMData attach, en0 (IOLinkSpeed 1 Gbit/s, media autoselect 1000baseT full-duplex).

Per run (0bda:8153): en0 DHCP 10.0.2.15; ping -c 5 0% loss (0.24-0.30 ms); 32 MiB curl download sha256 OK at 152 Mbit/s,
24 MiB upload sha256 OK at 71 Mbit/s; ifconfig en0 down/up x3 (the ECM driver switches the data interface to alt 0
and back), status active and 10.0.2.15 each time; traffic again (137 / 61 Mbit/s); `anthem adb t reboot` then the
same list again: 156 / 53 Mbit/s and 101 / 61 after down/up. TP-Link ID: 93-117 down / 41-56 up. No panic.

Notes:
- `netstat -I en0` counts input on this driver (unlike the IONetworkingFamily drivers in NOTES.md).
- Oerrs ~2100 per test run. Counted during one 24 MiB upload: the model received 17320 frames, Opkts rose 17319,
  Oerrs 992: the drops are above the device (the ECM driver's output queue while its bulk OUT pipe is busy); TCP
  recovers and the hashes match.
- Throughput with AppleUSBECM (90-156 down, 40-71 up) is well below cdc_ether on the same model (390-455 / 122). One
  frame per USB transfer in ECM; not investigated further.
