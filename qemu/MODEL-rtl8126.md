# QEMU model: Realtek RTL8126A 5 GbE (`-device rtl8126`)

Patch `0011-hw-net-rtl8126.patch` (`git -C qemu-src diff anthem-base`): `hw/net/rtl8126.c`, a `RTL8126_PCI_EXPRESS`
Kconfig entry, one meson line, the `rtl8126_*` trace events. It applies on anthem-base (patches 0001-0006 without 0005)
and also after the RTL8125's 0005 (its hunks sit next to the rtl8168/i219 entries, away from 0005's).

## How it is made: generated from the RTL8125 model

The RTL8126 keeps the RTL8125's register map, OCP windows, descriptors and interrupt design; what differs is the PCI id,
the TxConfig revision and a PHY that also does 5GBASE-T. So `rtl8126.c` is not a hand-kept fork of the RTL8125 agent's
`rtl8125.c`: `sync-from-8125.sh` takes the current `rtl8125.c`, renames identifiers only (`rtl8125` -> `rtl8126`,
`RTL8125State`, `TYPE_RTL8125`, `RTL8125_*`; comments untouched) and applies `rtl8126-delta.patch` (224 lines). It also
copies the 8125's trace events, renamed. Run it again whenever the 8125 model changes. `synced-8125.sha256` records
which `rtl8125.c` the current file came from (78863ae0078b..., the RTL8125 agent's final committed model). It has already been re-run once,
across the 8125's TX bottom half and per-revision vector layout changes, and the delta applied with offsets only.

The delta:
- PCI 10ec:8126, revision 1, subsystem 10ec:0123, description "Realtek RTL8126A 5GbE".
- `hwrev` (TxConfig bits 30..20) defaults to 0x649: Linux `RTL_GIGA_MAC_VER_70` "RTL8126A" (asks for rtl8126a-2.fw),
  OpenBSD rge(4) `MAC_R26_1`. `hwrev=0x64a` gives the other RTL8126A (VER_70 with rtl8126a-3.fw, rge `MAC_R26_2`).
- PHY (internal, ID 0x001cc800 as on the 8125): PMA speed ability 0xa616 = 0x6070 (bit 14 5G, bit 13 2.5G), default
  advertisement 0xa5d4 = 0x0180 (5G + 2.5G), partner status 0xa5d6 = 0x3060 (5G + 2.5G capable, local/remote OK),
  PHYSR (page 0xa43 reg 0x1a) speed field 0x0220 for 5000. MAC PHYstatus 0x6c bit 0x1000 for 5000 (rge's
  `RGE_PHYSTAT_5000MBPS`). Auto-negotiation picks 5000 when 0xa5d4 bit 8 is set, otherwise falls back as on the 8125.
  After reset the link comes up at 5000/full.
- The RTL8126 "v2" RX descriptor that OpenBSD rge(4) selects on MAC_R26_* (RGE_FLAG_DESCV2): 16 bytes {buffer
  address @0, extsts @8, cmdsts @12}, chosen by RXDESC_TYPE_CTRL 0xd8 bit 1 with RxConfig bit 24 clear. cmdsts: SOF 29,
  EOF 28, RXERRSUM 22, UDP 19, TCP 18, IP/UDP/TCP checksum bad 17/16/15. extsts: IPv6 31, IPv4 30, VLAN 16. qword 0
  keeps the buffer address (a real chip writes RSS info there; with no RSS modelled, keeping it is the safe choice).
  The TX v2 descriptor (MAC OCP 0xeb58 bits 1:0 = 2) has the field order and checksum bits of the 16-byte format the
  8125 model already does. Its TSO bits (extsts bit 16, MSS in extsts 28..18) are not modelled. Linux never selects
  v2, so only an rge-based driver exercises this path; AnathemaRGE does, see below.

Everything else (and its limits: one TX and one RX queue, no RSS, PHY/MAC microcode stored and ignored, no EEE/WoL/PTP,
the 256 KiB BAR2, multi-vector interrupt mode with the 8125A/B "V2" layout: RX q0 bit 0, TX q0 bit 16, link bit 21) is
the RTL8125 model. See the RTL8125 agent's MODEL file. OpenBSD rge(4) puts the 8126's link on vector 21 and enables
TX queue i on vector i, reaping TX completions in the RX handler, which fits that layout.

## Linux r8169 results (shared bzImage 7.3.8, `linux-guest/`)

`guest/run-linux.sh [initramfs] [kernel args]` takes a VM slot, binds it to the QEMU pid and releases it after.
`-m 384 -smp 2`, `-netdev user`, host server `hostserver.py` on 127.0.0.1:18126 (32 MiB random blob, sha256 of uploads).

| Run | Probe | Link | DHCP / ping | 32 MiB down (sha256) | 43 MiB base64 up (sha256) | IRQ | 3x down/up |
|---|---|---|---|---|---|---|---|
| no firmware (default) | `RTL8126A, XID 649`, "Realtek Internal NBASE-T PHY" | 5Gbps/Full, flow control rx/tx | ok / ok | ok, 2982 and 3355 Mbit/s | ok, 805 and 788 Mbit/s | MSI-X 0-edge, 736 then 1160 | ok, traffic again ok |
| FW=1 (rtl8126a-2.fw loaded, no "Unable to load") | XID 649 | 5Gbps/Full | ok / ok | ok, 308 / 1167 (host busy) | ok, 381 / 755 | MSI-X | ok |
| `hwrev=0x64a` FW=1 | `RTL8126A, XID 64a` | 5Gbps/Full | ok / ok | ok | ok | MSI-X | ok |
| `pci=nomsi` | XID 649, IRQ 22 | 5Gbps/Full | ok / ok | ok, 2982 | ok | INTx | ok |
| re-synced model (19:19) | XID 649 | 5Gbps/Full | ok / ok | ok, 624 / 2440 | ok, 863 / 1098 | MSI-X | ok |

Repeat runs with and without firmware gave 1.0-3.8 Gbit/s down and 0.5-1.0 Gbit/s up. The spread follows the host's
load (load average 10-12 from the other agents), not the firmware. Statistics move (`rx_packets` 8 -> 55861 -> 112386,
no errors or drops). There were no QEMU warnings and no kernel warnings. Missing firmware is only a warning
(`Unable to load firmware rtl_nic/rtl8126a-2.fw (-2)`, at every `ip link set up`). Logs: `linux-work/run-*.log`.

Firmware used with FW=1: this computer's linux-firmware-realtek 1:20261019-1, `rtl_nic/rtl8126a-2.fw` (version 0.0.2)
and `rtl8126a-3.fw` (0.0.5). WHENCE: "Licence: Redistributable. See LICENSE.r8169 for details.",
SPDX LicenseRef-LICENSE.r8169. It goes only into the local test initramfs and is never committed.

## macOS results

**Apple's AppleEthernetRL does not drive the RTL8126.** It matches it (`IOPCIMatch 0x812410ec&0xfffcffff`) and is in
every Anthem stick (`M27_NET=1`), but refuses every real RTL8126 revision:

    0x648: rl::re_check_mac_version(3090): txcfg 0x64800700 -> sc.re_type 0x5a not supported
    0x649: txcfg 0x64900700 -> re_type 0x5b      0x64a: txcfg 0x64a00700 -> re_type 0x5c
    rl::initializePtpOffsetMapping(1153): sc.re_type 0x5b not supported
    rl::initializeIrqMapping(150): sc.re_type 0x5b not supported
    rl::start(270): err 0xe00002c7          (no en interface: ifconfig -l = lo0 gif0 stf0)

The register trace up to the refusal (`macos/trace-649.log`) shows that before deciding, the driver reads only:
0xc020 (polled), MAC OCP 0xe610/0xe612, TxConfig 0x40, 0xd8, MAC OCP 0xe6d4 and CSI config bytes 0x99 and 0x22c. It
writes 0xc00c/0xc020, RxConfig, 0xd8 bit 0, 0xe6d4 and then clears 0x30000..0x30e88. The decision follows TxConfig,
which a real chip has fixed in silicon, so no model change could make it accept a real RTL8126. For comparison on the
same model, it attaches when TxConfig claims to be an RTL8127A (0x6c9: enable, "link state up") or an RTL8125CP
(0x708: this snapshot then panicked "corrupt list"; the RTL8125 agent is working on that revision).

The macOS driver is therefore OpenBSD rge(4): the RTL8125 agent's `AnathemaRGE` (9cc3335), extended for the
RTL8126 on `agent/net-rtl8126` (ac2e2c4, e96d643), all inside `tools/m27/kext/AnathemaRGE/`, behind `M27_NET_RGE=1`.

## macOS results with AnathemaRGE (Anthem headless machine, nic=rtl8126, memory=3G cpus=2)

Stick built with `anthem stick t build` (`M27_NET=1 M27_NET_RGE=1`). Host: `hostserver.py 18126 32`. Guest script:
`macos/macos-test.sh` (curl download and upload with sha256).

| Check | 0x649 (MAC_R26_1) | 0x64a (MAC_R26_2) |
|---|---|---|
| attach | `AnathemaRGE: RTL8126 (rev 0x64900000), 52:54:00:12:34:56, MSI` | `RTL8126 (rev 0x64a00000)` |
| link | `link up, 5000 Mbit/s full duplex`, ifconfig `autoselect (5000Base-T <full-duplex>)`, active | same |
| DHCP | `ipconfig getifaddr en0` = 10.0.2.15 | 10.0.2.15 |
| ping -c 5 10.0.2.2 | 0% loss | 0% loss (3 sent) |
| 32 MiB download / upload, sha256 | match / match (315 and 429 Mbit/s down, 120 and 151 up) | match / match (424 down, 114 up) |
| ifconfig en0 down/up x3 | 5000Base-T active each time, ping and transfers match after | not run |
| guest reboot | attaches again, 10.0.2.15, ping, transfers match (744 down, 173 up) | not run |
| panic | none (serial) | none |

The first boot found a filter in AnathemaRGE.cpp's start() that let only the 8125 revisions through (`revision
0x64900000 is not one rge(4) handles, leaving the card`); e96d643 adds 0x649/0x64a. The upload being slower than the
download is the known slirp/macOS TCP effect that the shared-issues agent is looking at. `netstat -I en0` shows Ipkts 0
while Opkts count: the same known IONetworkingFamily input counter issue, which AnathemaRGE has not fixed yet
(`ifnet_stat_increment_in`, as AnathemaIGC does).

The RX v2 descriptor path of the model is now exercised by AnathemaRGE on both revisions.

Regression check of the shared code: the same stick on the RTL8125 agent's QEMU with `nic=rtl8125` (8125B):
`AnathemaRGE: RTL8125B (rev 0x64100000)`, link 2500 full, 10.0.2.15, ping, 32 MiB down/up sha256 match, no panic.
