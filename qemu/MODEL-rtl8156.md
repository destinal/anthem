# usb-rtl8156: Realtek RTL8156/8156B USB 3 2.5 gigabit Ethernet in QEMU

`qemu-src/hw/usb/dev-rtl8153.c`, the RTL8153 agent's file, extended rather than forked: both chips are now concrete
types under one abstract type `usb-rtl815x`, with one state struct and one set of functions; each type has its own
properties and defaults. Patches, both on top of `anthem-base` (0015):

- `0018-hw-usb-rtl8156.patch`: the model (`hw/usb/dev-rtl8153.c`, `hw/usb/trace-events`).
- `0018b-hw-usb-xhci-mid-td-short-packet.patch`: a fix to QEMU's own xHCI (`hw/usb/hcd-xhci.c`). **macOS needs it
  for NCM** (see below). It is outside the model, so it is a separate patch. A human should decide where it goes
  (Anthem's QEMU patch series, upstream QEMU, or both).

Command line: `-device qemu-xhci,id=xhci -netdev user,id=n0 -device usb-rtl8156,bus=xhci.0,netdev=n0`. Anthem has no
`nic=` for it yet. On an Anthem machine (whose xHCI is `xhci`), I used `nic=rtl8153` (so the stick gets
`M27_NET_URE=1`), `network=none`, and
`qemu_args="-netdev user,id=n0 -device usb-rtl8156,bus=xhci.0,port=2,netdev=n0"`.

## Properties

| property | default | meaning |
|---|---|---|
| `vendorid`, `productid` | `0x0bda`, `0x8156` | USB IDs (any brand's can be tried) |
| `bcddevice` | `0x3100` | bcdDevice |
| `chipver` | `0x7030` | PLA_TCR1 version: `0x7020`/`0x7030` RTL8156 (Linux RTL_VER_10/11), `0x7400`/`0x7410` RTL8156B (VER_12/13), `0x7420` (VER_15, which r8152 drives at 1G only) |
| `ncm` | `on` | offer configuration 2 (CDC NCM); `off` leaves only the vendor configuration |
| `speed` | `2500` | what the link partner offers: `2500`, or `1000` (a gigabit switch) |
| `mac`, `netdev` | | as for any NIC |

`usb-rtl8153` keeps its own properties and defaults (`productid=0x8153`, `chipver=0x5c20`, `ecm=on`, ...).

## What is modelled (beyond the RTL8153 model, MODEL-rtl8153.md)

- **USB**: the same SuperSpeed/high/full-speed descriptor sets. Product string "USB 10/100/1G/2.5G LAN". Two
  configurations:
  1. **vendor** (class ff/ff/00), exactly as on the RTL8153: same register protocol, rx_desc/tx_desc framing,
     aggregation, checksum and TSO offload.
  2. **CDC NCM 1.0**: interface 0 (2/0x0d/0) with header, union, Ethernet (wMaxSegmentSize 1514) and NCM functional
     descriptors (bcdNcmVersion 1.00, bmNetworkCapabilities 0x0b: packet filter, net address, max datagram size);
     interrupt 0x83. Interface 1 alt 0 (no endpoints) and alt 1 (bulk 0x81/0x02), protocol 1 (NTB).
- **Chip and PHY**: version from `chipver`. Autonegotiation settles at 2500 when `speed=2500` and the host advertises
  2.5G (PHY OCP 0xa5d4 bit 7, set at reset, as r8152 leaves it), otherwise at 1000. PHYSTATUS reports 0x0463
  (2500, flow control, link, full) or 0x0073. OCP 0xa5d6 shows the partner's 2.5G ability and local/remote OK.
  r8152's RTL8156 paths (nic_reset without CR_RST, flash-load wait, PHY patch request, firmware writes) work against the
  RTL8153 model's register storage unchanged.
- **NCM requests**: GET_NTB_PARAMETERS (NTB16 only; dwNtbIn/OutMaxSize 32768; divisor and alignment 4, remainder 0;
  no datagram limit), GET/SET_NET_ADDRESS, GET/SET_NTB_FORMAT (16 only), GET/SET_NTB_INPUT_SIZE (4 or 8 bytes,
  clamped to 2048..32768), GET/SET_MAX_DATAGRAM_SIZE, GET/SET_CRC_MODE (off only), SET_ETHERNET_PACKET_FILTER
  (honoured), the multicast and power filters (accepted). ConnectionSpeedChange (2.5 or 1 Gbit/s) is followed by
  NetworkConnection, as for ECM.
- **NCM data path**: bulk IN carries one NTB16 per transfer: NTH16, the NDP16 right after it, then the datagrams,
  each placed so that its payload after the Ethernet header is 4-byte aligned. This is the layout AppleUSBNCM and
  Linux cdc_ncm write themselves. Frames are packed until the host's buffer, its dwNtbInMaxSize or its
  wNtbInMaxDatagrams is reached. Bulk OUT reassembles an NTB until wBlockLength bytes are in (or a short packet
  ends the transfer), then walks the NDP16 chain (NCM0, or NCM1 with the 4-byte CRC dropped). A malformed table is
  counted as a transmit error.
- Trace events: `usb_rtl8156_ncm_control` (request, value, data) and `usb_rtl8156_ntb` (the first 32 bytes of each
  NTB, `in 1` device to host), besides the RTL8153 model's `usb_rtl8153_*`.

## Changes that also affect usb-rtl8153 (re-tested, see below)

- **Bulk IN wakes from a bottom half**, not from `NetClientInfo.receive`, so a burst from the backend shares one
  transfer. Before: 96% of NTBs carried one frame. After: ~10 frames per 16 KB NTB. The AX88179 agent described the
  same effect in NOTES.md.
- **A zero-length bulk IN packet completes at once.** Linux's xHCI driver turns a cancelled URB's TD into no-ops
  (after `ip link set down`), and QEMU then hands the device a zero-length IN packet. The model NAKed it whenever its
  queue was empty, so the controller retried that TD for ever and nothing more was received. This hit the r8152 test
  in 2 runs out of 4 after the bottom-half change; it was latent in the RTL8153 model too.

## The xHCI fix (0018b)

AppleUSBNCM posts four 32764-byte bulk IN reads (`InputRecordCount` 4, `InputSize` 32764). Without an IOMapper the
buffers are not physically contiguous, so a read can be a TD of several TRBs (seen: 12 KB + 16 KB + 4 KB, with
CH|ISP on the first two and IOC on the last). For an NTB shorter than the first TRB, QEMU's xHCI raised one Short Packet
event on that first TRB and nothing more. xHCI 1.0 (4.10.1.1) also requires an event for the TD's last TRB when it
has IOC. Linux handles both and drops the second one (its "spurious success" quirk, which it applies to every
controller of version 1.0 or later). macOS completes the read only on that second event. So the read never completed,
AppleUSBNCM recycles its records in order, and receive stopped for good after the first four NTBs: DHCP offers
arrived (inputPackets 3), but the ACK never did. With the fix: DHCP, and every check below. The fix adds that event
(Completion Code Success, on the TD's last TRB) for Normal and Isoch TDs. It changes nothing for single-TRB TDs or
control transfers.

## Linux results (shared bzImage, `deliver/linux-guest/run-linux-test.sh`, guest `-m 384`, 2026-12-14)

All with 0 failures, no QEMU warnings (stderr empty), on the final build (model + xHCI fix):

| run | driver, link | throughput (down / up, Mbit/s) |
|---|---|---|
| `usb-rtl8156` (chipver 0x7030) | r8152 binds `2-1:1.0` on 0bda:8156, cfg 1, 5000M; **link 2500 Mb/s full**; `rtl8156a-2.fw` missing = warning only | 516-2065 / 437-746 (several runs; the host's load average was 10-27) |
| chipver 0x7410, 0x7400, 0x7020 (earlier build, same vendor path) | r8152, 2500 full (0x7410 asks for `rtl8156b-2.fw`, warning) | 335-2237 / 158-479 |
| chipver 0x7420 | r8152, 1000 full (r8152 gives VER_15 no 2.5G) | 597-671 / 172-262 |
| `,speed=1000` | r8152, 1000 full | not timed |
| NCM: `APPEND=drv=cdc_ncm ... ,vendorid=0x1234,productid=0x5678` | cdc_ncm binds `2-1:2.0` (usb0), cfg 2, rx_max/tx_max 16384; speed 2500 from ConnectionSpeedChange | 316-327 / 719-774 |
| NCM `,speed=1000` | cdc_ncm, 1000 | not timed |
| `DEV=usb-rtl8153 APPEND=speed=1000` (regression) | r8152 on 0bda:8153, 1000 full | 926-2237 / 447-468 |
| `DEV=usb-rtl8153`, cdc_ether (regression) | cdc_ether on cfg 2, 1000 | 56-584 / 18-142 (load average 23-27 during the slow runs) |

Each run: DHCP 10.0.2.15, ping 10.0.2.2, a 32 MiB download and a 24 MiB upload with sha256 match, xHCI MSI-X interrupts
counted, statistics moving, `ip link set down/up` three times with carrier back at the right speed, then traffic and
both transfers again.

Test fix: the guest now waits up to 5 s for `/sys/class/net/*/speed` to reach the expected value. cdc_ether and
cdc_ncm have carrier before the first ConnectionSpeedChange comes in on the interrupt endpoint (polled every 16 ms),
so an immediate read could see -1. The RTL8153 agent's cdc_ether run passed by timing; here it failed 3 times in a
row before the wait.

## macOS results (Anthem headless machine, `memory=3G cpus=2`, stick with `M27_NET_URE=1`, `deliver/macos-test.sh`)

**Apple's own path drives the RTL8156 on the model. No driver of ours is needed, but the QEMU xHCI fix is.**

- Boot: `AppleUSB30XHCIPort: enumerated 0x0bda/8156/3100 (USB 10/100/1G/2.5G LAN / 1) at 5 Gbps`;
  `AppleUSBRealtek8153Patcher ... finished submitting code with result: 0x0` (0bda:8156 is in its Realtek personality;
  it loads its MCU code for 0x7030 and 0x7410). Then `AppleUSBCDCCompositeDevice selected configuration 2`,
  `AppleUSBNCMControl::allocateResources: returning 1, INT EP 0x83` and `AppleUSBNCMData::start: result 1`; en0 has
  IOLinkSpeed 2500000000 and `media: autoselect (2500Base-T <full-duplex>)`.
- Requests seen: GET_NTB_PARAMETERS, SET_MAX_DATAGRAM_SIZE 1514, SET_NTB_INPUT_SIZE 32764, SET_INTERFACE 1/1, packet
  filter 0x1e/0x1c. Apple's own NTBs: NDP right after the NTH, datagrams payload-aligned, several datagrams per NTB.
- chipver 0x7030, 2026-12-14: **all checks passed** (en0 DHCP 10.0.2.15, ping -c 5 0% loss, 32 MiB download sha256 OK
  at 260 Mbit/s and 691 after down/up, 24 MiB upload sha256 OK at 159 / 159, ifconfig en0 down/up ×3 with status
  active and 10.0.2.15 each time). After `anthem adb t reboot` and `anthem wait t adb`, the same list passed again:
  1050 / 969 down, 172 / 169 up. No panic.
- chipver 0x7410 (RTL8156B): all checks passed (260 / 856 down, 160 / 166 up), no reboot run.
- `netstat -I en0` counts input on AppleUSBNCM (82755 Ipkts, 0 Ierrs after one run).
- Without 0018b: three boots in a row, en0 up at 2500 with a 169.254 address. Exactly four NTBs were taken per
  `setupDataTransfers` (at boot and after each ifconfig down/up), then no bulk IN TD was ever queued again.
- Throughput on macOS: 260-1050 Mbit/s down, 159-172 Mbit/s up. Downloads are above the RTL8153's ECM path (90-156);
  uploads are at the ~165 Mbit/s ceiling the coordinator measured for every macOS NIC on slirp.

## Not modelled

- An ECM configuration (my understanding is that the RTL8156 offers vendor + NCM; `ecm` exists only on usb-rtl8153).
  NTB32, CRC mode, encapsulated commands, NCM statistics.
- The repeated (every 32 ms) notifications of RTL8156s shipped before 2021 (Linux cdc_ncm mentions them): the model
  notifies on changes only, as the specification asks.
- Speeds below 1000, 5G, EEE, power management, the MCU and PHY firmware (writes are stored and ignored), as for the
  RTL8153 model.
- Migration (`unmigratable`).
