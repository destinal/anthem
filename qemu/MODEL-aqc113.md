# QEMU model: Aquantia (Marvell) AQC113 family (Atlantic 2), `-device aqc113`

Patch: `0020-hw-net-aqc113.patch` = `git -C qemu-src diff anthem-base` (on top of 0008, the AQC107 model). It changes
only `hw/net/aqc107.c` and `hw/net/trace-events`: the AQ2 chips are the AQC107 model with an AQ2 device id, not a
fork. GPL-2.0-or-later. Written from what Linux's `atlantic` (`hw_atl2*`) and OpenBSD's `aq(4)` (`if_aq_pci.c` 1.42,
AQ2 paths) ask of the chip; no code was copied from either. `deliver/PROVENANCE.md` lists what was read.

## Selecting a chip

| QEMU | PCI id | Chip | Rates (chip limit) |
|---|---|---|---|
| `-device aqc113` (or `aqc107,device-id=0x04c0`) | 1d6a:04c0 | AQC113 | 10G 5G 2.5G 1G 100M 10M |
| `aqc113,device-id=0x14c0` | 1d6a:14c0 | AQC113C | same |
| `aqc113,device-id=0x34c0` | 1d6a:34c0 | AQC113CA | same |
| `aqc113,device-id=0x94c0` | 1d6a:94c0 | AQC113CS | same |
| `aqc113,device-id=0x93c0` | 1d6a:93c0 | AQC114CS | up to 5G |
| `aqc113,device-id=0x12c0` | 1d6a:12c0 | AQC115C | up to 2.5G |
| `aqc113,device-id=0x11c0` | 1d6a:11c0 | AQC116C | up to 1G |
| `aqc113,device-id=0x00c0` | 1d6a:00c0 | AQC113 development id (Linux and Apple match it, OpenBSD not) | 10G |
| `-device aqc107` | 1d6a:07b1 | AQC107, unchanged | 10G |

Any id whose low byte is 0xc0 is an AQ2. Anthem without a change: `nic=aqc107` plus
`anthem set ID qemu_args="-global aqc107.device-id=0x04c0"` (a `-global` for `aqc107` also reaches `aqc113`).
Properties: `device-id`, `subsystem-id` (default: 1d6a:0001 on the AQ1, the device id on the AQ2, because Apple's
AQC107 personality matches `pci1d6a,1` and would otherwise claim an AQ2 too), `fw-version` (default A2 FW 1.3.31 on the
AQ2, `major << 24 | minor << 16 | build`), `speed` (link partner: 10000, 5000, 2500, 1000, 100, 10), `link-delay-ms`.
PCI revision 3 on the AQ2 (assumed; drivers ignore it). BAR0 is 128 KiB on the AQ2 (the firmware buffers and the action
resolver sit at 0x12000-0x147ff), 64 KiB on the AQ1; BAR2 (MSI-X, 32 vectors) and BAR4 as on the AQC107.

## What the AQ2 adds

### The A2 firmware interface (replaces FW 2.x/3.x on these ids)

- Boot: 0x3040 reads `BOOT_STARTED | FW_INIT_COMP_SUCCESS` (bits 24, 31) plus bit 30: firmware from flash, booted.
  Bit 30's meaning is unknown (neither open driver reads it); Apple's AQC113 class waits for 0xc1000000 after its
  reboot request and gives up without it. Writing bit 0
  (reboot request) restarts the firmware, which resets the interrupt, RX, TX and MPI blocks whatever their
  reset-disable bits say: Linux's AQ2 code resets the chip only this way (never through 0x0) on every interface up
  and expects ring heads at 0 afterwards. 0xf00 (host request: "load me") stays 0. 0x0 bit 15 works as on the AQ1 and
  restarts the A2 firmware.
- Input buffer 0x12000-0x12fff (host writes): the firmware fills the permanent MAC address at +0x8 at boot (both
  drivers read it there). The host hands the buffer over by writing 1 to 0xe00; the model takes it at once and 0xe04
  stays 0 (both drivers poll 0xe04 for 0). What it acts on: link control +0x10 (mode 1 = active; 4 = shutdown takes
  the link down) and link options +0x18 (link up bit 0, renegotiate bit 1, rates bits 8-15 with N2.5G/N5G, pause
  bits 24/25). MTU (+0x0) and request policy (+0xa58) are kept, not enforced.
- Output buffer 0x13000-0x13fff (firmware writes, read-only to the host): transaction counters A/B (+0x0, bumped
  together on every change), bundle/MAC/PHY version (+0x4/8/c: major, minor, build16), interface version B0 (+0x10),
  link status (+0x14: rate code 10M=1 .. 10G=6 in bits 7:4, pause tx/rx bits 8/9, full duplex bit 11), MAC and PHY
  health (+0x610/+0x620: ready, 40 C), device link caps (+0x648, from the chip's rates, pause), link partner caps
  (+0x660, from `speed`), the B0 statistics block (+0x700: good/unicast/multicast/broadcast frames and octets in u64s,
  read live, main loop counter), filter caps (+0x774: L2 filters from 0 (38), ethertype 16, VLAN 16, L3 v4/v6 8, L4 8,
  action resolver entries from 8 to 127). Offsets are those of Linux's `struct fw_interface_out` (computed, not copied)
  and agree with OpenBSD's register names (`AQ2_FW_INTERFACE_OUT_FILTER_CAPS_REG` 0x13774 etc.).
- Link: the fastest rate that the host asks for, the partner offers and the chip has, after `link-delay-ms`; the
  status changes raise the general interrupt map 3 vector as on the AQ1 (OpenBSD polls the AQ2 link every second
  anyway).

### Receive filtering: tags and the action resolver (ART)

Once 0x5104 bit 11 (new RPF) is set, a frame's tag decides: unicast filter tag (0x5114 + 8n bits 27:22, for the
filter that matched, multicast list entries included) or the broadcast tag (0x50f0 bits 5:0) in bits 5:0,
all-multicast bit 6 (accept-all mask 0x5270 bit 14 or an enabled multicast filter), untagged bit 14 (0x5280 bit 2),
VLAN priority bits 31:29. The ART (0x14000 + 16 n: tag, mask, action; 128 entries, sections of 8 enabled in 0x6ff0)
is searched in order; the first enabled entry (action bit 0) whose masked tag matches wins: act 0 drops, act 1 sends
to queue `idx` (action bits 6:2), or, with the RSS bit (7), to traffic class `idx`, whose queue is the AQ2
redirection table entry (0x6200 + 0x100 (tc > 3) + 4 i, 5 bits per TC) for `hash & 63` (index 0 with RSS off). No
match, or an unknown action: the AQ1 address filters and RSS decide, as before. Not modelled: ethertype, VLAN filter,
L3/L4 and flexible filter tags (always 0), so entries that need them never match (Linux's PTP filters, for one).
Verified with `-trace 'aqc107_a2_*'`: under Linux every received frame (81627 of them) had tag 0x4001 and hit entry 64
(base 8 + Linux's PCP-to-TC entry 56), action 0x181 (TC 0 through the redirection table).

### Other AQ2 registers

TX interrupt moderation per ring at 0x7c28 + 0x40 n (the AQ1's 0x8980 is not used on the AQ2). FPGA version 0xf4
reads 0 (launch-time ratio "full" in both drivers). Queue-to-TC maps (0x5900, 0x799c), launch time (0x7a1c), the
PTP clock registers, L3/L4 filter registers are stored only.

## Not modelled (AQ2)

Everything in the AQC107's list (LRO, PTP timestamps, MACsec, WoL, ...), plus: the A0 statistics layout (interface B0
only), host-loaded firmware (0xf00 ready), sleep proxy and cable diagnostics, the request policy and MTU (stored),
EEE (never reported), half duplex, the ethertype/VLAN/L3/L4/flexible filter tags, the AQ2 PTP time stamp descriptors.
The link_state nibble of the link status is 0 (its values are not documented in either driver).

## Linux results (`deliver/guest/`, shared bzImage 7.3.8, atlantic built in)

`deliver/guest/run-linux-test.sh DEVICE` (the AQC107 agent's guest, device and expected speed made parameters;
`SPEED=` for the slower parts), 2026-12-14, -smp 2, -m 384. Every configuration: 0 failures, no QEMU warnings.

| device | driver sees | link | 32 MiB down / 24 MiB up (sha256 OK), Mbit/s |
|---|---|---|---|
| `aqc113` | 0x1d6a:0x04c0 rev 3, "Detect ATL2FW 103001f", PTP enabled | 10000 full | 1118-2684 / 1006-2013 |
| `aqc113,device-id=0x14c0` | AQC113C | 10000 | 2065-2983 / 1548-1830 |
| `aqc113,device-id=0x34c0` | AQC113CA | 10000 | 959-2440 / 1438-1548 |
| `aqc113,device-id=0x94c0` | AQC113CS | 10000 | 1413-2983 / 1184-2237 |
| `aqc113,device-id=0x93c0` | AQC114CS | 5000 | 2065-2440 / 1342-1548 |
| `aqc113,device-id=0x12c0` | AQC115C | 2500 | 895-2065 / 839-1342 |
| `aqc113,device-id=0x11c0` | AQC116C | 1000 | 125-2237 / 559-1438 |
| `aqc113,device-id=0x00c0` | AQC113 development id | 10000 | 292-1167 / 183-1184 |
| `aqc107` (regression) | 0x07b1 rev 2 | 10000 | 1579-2983 / 1438-1830 |

Each run: eth0 bound by atlantic, carrier, DHCP 10.0.2.15, ping 10.0.2.2, download + upload, MSI-X (4 vectors: two
queue vectors, link, PTP), interrupts counted, statistics moved (rx_bytes 35.9 MB / tx_bytes 25.3 MB), `ip link set
down/up` x3 (each one is an A2 reboot request; carrier back at the chip's speed each time), ping, download and upload
again. INTx (`APPEND=pci=nomsi`, IO-APIC 22): all transfers pass; the guest's own "expects MSI" check is the one
failure, as intended. The model does not throttle to the link rate (the AQC116C moves 1-2 Gbit/s); spread is host load.

## macOS results (Anthem headless machine, macOS 27.3 26C5056a, `nic=aqc107`, 3 GB, 2 CPUs, slirp)

`anthem set t qemu_args="-global aqc107.device-id=<id>"`, stick with `M27_NET_AQ=1` (Anthem passes it for
`nic=aqc107`), `deliver/macos/macos-test.sh t [--reboot]`. AnathemaAQ (branch `agent/net-aqc113`):

| id | AnathemaAQ log | link | down / up / 400 MB nc up, Mbit/s | result |
|---|---|---|---|---|
| 0x04c0 | `AQC113 (1d6a:04c0 rev 3), Atlantic2 B0, F/W 1.3.31, ..., MSI-X` | 10Gbase-T | 548-976 / 105-144 / 197-373 | 0 failures, reboot included (twice) |
| 0x14c0 | AQC113C | 10000 | 608-614 / 92-130 / 336 | 0 failures |
| 0x34c0 | AQC113CA | 10000 | 551-572 / 117-131 / 373 | 0 failures |
| 0x94c0 | AQC113CS | 10000 | 264-448 / 119-130 / 336 | 0 failures |
| 0x93c0 | AQC114CS | 5000 | 481-764 / 140-144 / 280 | 0 failures |
| 0x12c0 | AQC115C | 2500 | 621-646 / 131-138 / 373 | 0 failures |
| 0x11c0 | AQC116C | 1000 | 421-909 / 93-136 / 258 | 0 failures |
| 0x07b1 (AQC107 regression) | `AQC107 ..., Atlantic B1, F/W 3.1.121` | 10000 | 327-790 / 107-135 / 373 | 0 failures, reboot included |

Each run: AnathemaAQ attached, en0 active at the chip's speed, DHCP 10.0.2.15, ping 10.0.2.2 0% loss, 32 MiB curl
download and 24 MiB upload with matching sha256, a 400 MB upload through nc, `ifconfig en0 down/up` x3 and traffic
again, `netstat -I en0` counting both directions; no panic. The upload ceiling (~140 Mbit/s with curl) is macOS over
slirp (QUEUE.md), the same with every driver.

### Apple's AppleEthernetAquantiaAqtion113 (black box)

Tested with id 0x00c0 (Apple's AQC113 personality matches `pci1d6a,c0`, AnathemaAQ does not), same stick, MMIO trace.
First try: `waitResetStatus() ... mask/value 0xc1000000/0xc1000000, reset_status 0x81000000`, `reset_enet_hw:618:
error`, no en0. With the model reporting bit 30 (now the default) it attaches: `IOModel` AQC113, `IOFirmwareVersion`
1.3.31, en0 "10Gbase-T <full-duplex,flow-control>", options RXCSUM TXCSUM TSO4 TSO6, `readXgmiiResolution() fw
link_status a60`, but DHCP never completes (169.254 address, ping "No route to host"). The trace shows why it does
not get further on this model: it programs action resolver entries (tag 2 or tag 1 -> queue 0) and the broadcast tag,
but never sets the new-RPF enable (0x5104 bit 11), the broadcast enable (0x5100) or any unicast filter, so the model
filtered the two frames that came (broadcast, IPv6 all-nodes) by the AQ1 rules; presumably real firmware or reset
values set what it leaves out, which neither open driver documents. Its TX buffers sit at base + 2 KiB x k
(0x127b0c000, ...0c800, ...), the pool layout that needs an IOMapper on the AQC107 (see MODEL-aqc107.md), so it
would most likely fail the same way after that. Not pursued further, as briefed.
