# rtl8168: a QEMU model of the Realtek RTL8111/8168 (RTL8168F/8111F revision)

`-device rtl8168,netdev=...` (Anthem `nic=rtl8111`). Source: `hw/net/rtl8168.c` (patch `0004-hw-net-rtl8111.patch`
against `anthem-base`: the model, its Kconfig `RTL8168_PCI_EXPRESS`, its meson line and `rtl8168_*` trace events).
GPL-2.0-or-later. Written from what Realtek's public RTL8111/8168 datasheets describe and from what the Linux r8169
and OpenBSD re(4) drivers do with the chip; QEMU's `rtl8139` is a different, older chip and nothing is taken from it.

## Which chip

The 8168 family has dozens of revisions, told apart by TxConfig bits 31..20. The model is one of them:
**RTL8168F/8111F**, TxConfig = 0x48000000 | written bits, so Linux sees XID 0x480 (`RTL_GIGA_MAC_VER_35`,
"RTL8168f/8111f") and OpenBSD `RL_HWREV_8168F`. Chosen because it is a common desktop part that still reaches its
PHY through PHYAR (0x60) and its extra registers through ERI/EPHY, rather than the MAC-OCP/PHY-OCP space of the
8168G/H and 8125 (which the RTL8125 model covers). Linux asks for `rtl_nic/rtl8168f-1.fw`; without it r8169 prints
"Unable to load firmware" and carries on; with linux-firmware's file it loads it and writes the PHY pages, which the
model accepts.

PCI: 10ec:8168 rev 0x07, subsystem 10ec:0123, class Ethernet. BAR0 = 256 bytes I/O, BAR2 = 4 KB 64-bit memory (the
real chip's layout; both reach the same register file). Capabilities: PM (0x40), MSI 64-bit single vector (0x50),
PCIe endpoint (0x70), device serial number (0x100). On a conventional PCI bus the PCIe ones are left out.

## What is modelled

- **Registers** (byte-granular, any access width): IDR0-5, MAR0-7, DTCCR, normal/high-priority TX ring addresses,
  ChipCmd (reset self-clears; StopReq completes at once), TxPoll (NPQ/HPQ/FSWInt), IMR/ISR (W1C), TxConfig (revision
  bits read-only, TX-queue-empty bit 11 always set), RxConfig, TCTR/TimerInt, missed-packet counter, Cfg9346 and
  Config0-5 (plain storage), PHYAR, CSIAR/CSIDR, PHYstatus (0x6c), ERIAR/ERIDR, EPHYAR, MCU (0xd3, FIFOs always empty,
  link list ready), RxMaxSize, EFUSEAR, C+ command, IntrMitigate, RX ring address, MaxTxPacketSize, MISC.
- **Indirect registers** (PHYAR, ERIAR, EPHYAR, CSIAR, EFUSEAR): bit 31 = write command (cleared when done) or, when
  written as 0, read command (set when the data is ready), completed synchronously. ERI is a 4 KB EXGMAC space with
  the MAC address preloaded at 0xe0/0xe4 (and 0xf0/0xf4), where r8169 reads it for this revision; the MSI-X and OOB
  ERI spaces read 0. EPHY is 32 plain registers. CSI reads/writes the function's own PCI config space. eFuse reads
  0xff.
- **PHY**: an internal gigabit PHY, ID 0x001c/0xc800 (Realtek OUI, model 0: Linux's "Generic FE-GE Realtek PHY",
  OpenBSD rgephy's "RTL8251"), page select at reg 0x1f; page 0 holds the standard registers, other pages read 0 and
  ignore writes. BMCR reset/restart/power-down/isolate, ANAR and 1000BASE-T control writable; auto-negotiation takes
  500 ms of virtual time and resolves against a link partner that offers 10/100/1000 FD/HD and pause, so the default
  result is 1000 Mbit/s full duplex (forced modes work too). Link partner ability, 1000BASE-T status, the RTL8211-style
  status (reg 0x11) and the generic status (reg 0x1a, what Linux reads) follow the link. A link change sets ISR
  LinkChg (r8169 relies on it, PHY_MAC_INTERRUPT). The netdev's link_down is honoured.
- **TX**: 16-byte descriptors (opts1/opts2/64-bit address), normal and high-priority rings, frames gathered over
  FS..LS, up to 64 KB; descriptor v2 checksum insertion (IPv4 header; TCP/UDP over IPv4 and IPv6, at TCPHO when the
  driver gives it, else after the IP header, as OpenBSD expects); VLAN tag insertion; padding to 60 bytes; OWN cleared
  on write-back; ISR TxOK (TDU when a poll finds nothing).
- **RX**: filters for unicast (IDR), broadcast, multicast through the 64-bit hash (byte-reversed in MAR, as on all
  PCIe parts) and promiscuous; VLAN stripping when C+ RxVlan is on; frames padded to 60 bytes, the FCS appended and
  counted in the length (as both drivers expect); frames spread over several descriptors (FS/LS) when one buffer is
  too small; checksum verification when C+ RxChkSum is on (PID bits, IP/TCP/UDP fail bits, opts2 IPv4/IPv6 bits).
  With no free descriptor the frame is queued in QEMU (and ISR RDU set) until the driver writes IMR/ISR/RxConfig/the
  ring address or turns RX or bus mastering on.
- **Interrupts**: level = ISR & IMR; with MSI one message on each 0-to-1 edge of that level (both drivers mask, ack
  and rewrite IMR, so a pending cause re-fires), else INTx. The TCTR timer counts at 125 MHz from its last write;
  when it reaches TimerInt, ISR bit 14 sets (OpenBSD's simulated interrupt moderation uses this).
- **Tally counters**: DTCCR dump (bit 3) writes the 64-byte 8168 counter block (TX/RX OK, errors, missed, alignment,
  collisions, unicast/broadcast/multicast, aborts, underruns); bit 0 resets them.
- vmstate for the register file, PHY, ERI/EPHY, timers and counters.

## What is not modelled

Large send (GTSENV4/6, LGSEND): such frames are dropped with a LOG_UNIMP message; neither r8169 (for this revision,
by default) nor re(4) enables it. EEPROM bit-banging (the 8168F's drivers read the MAC from IDR or ERI; a PCI 8169
driven by re(4) would want it). Wake-on-LAN, MSI-X, DASH/OOB, ASPM/L1 behaviour, flow control frames, RxMaxSize
enforcement, loopback modes, the 8168's real FIFO timing. PHY pages other than 0 keep nothing.

## Linux results (shared bzImage 7.3.8, r8169 and realtek PHY built in)

`deliver/guest/run.sh full` (q35, KVM, 512 MB, `-netdev user`); guest `init` and `make-initramfs.sh` in
`deliver/guest/`, `hostserver.py` serves the 32 MiB blob and answers POSTs with "md5 bytes". Seen, with QEMU's
stderr empty:

- `r8169 0000:00:02.0 eth0: RTL8168f/8111f, 52:54:00:12:34:56, XID 480, IRQ 25`; "Generic FE-GE Realtek PHY ...
  attached PHY driver"; `Link is Up - 1Gbps/Full - flow control rx/tx`; sysfs speed 1000 duplex full.
- DHCP 10.0.2.15 from slirp; `ping -c 5 10.0.2.2`: 0% loss, ~0.15 ms.
- 32 MiB HTTP download, md5 matches: 0.7-4.4 Gbit/s across runs (/proc/uptime's 10 ms resolution makes this noisy);
  24 MiB upload (base64 of random data: busybox wget posts its file as a C string), host md5 matches: 0.8-1.5 Gbit/s.
- Interrupts on MSI: `25: ... PCI-MSI-0000:00:02.0 0-edge eth0`, ~4000-4900 per run; with `pci=nomsi`:
  `22: ... IO-APIC 22-fasteoi eth0` and every test still passes.
- `ip link set eth0 down/up` three times: carrier back at 1000/full each time, ping and the 32 MiB download (md5 OK).
- /sys/class/net/eth0/statistics move (~130k RX / ~41k TX packets per run, no errors); reading them makes r8169 dump
  the tally counters (40 DTCCR dumps traced in one run).
- With `rtl8168f-1.fw` in the initramfs (`run.sh full --fw`): firmware loads, everything above passes again.

## macOS results (AnathemaRE in an Anthem headless machine, nic=rtl8111)

AnathemaRE, a port of OpenBSD's re(4), on branch `agent/net-rtl8111` (`tools/m27/kext/AnathemaRE/`, stick switch
`M27_NET_RE=1`). Machine: `anthem create t disk=.../anthem-headless.target.qcow2 stick=... kind=headless
disk_writes=discard nic=rtl8111 memory=4G cpus=2`, `anthem stick t build` (52 s), `anthem start t`, adb after
~30 s. Seen, with no panic (serial log has none; state stayed "running"):

- dmesg: `AnathemaRE: RTL8168F/8111F (0x4800), msi, address 52:54:00:12:34:56`, `AnathemaRE: PHY RTL8251, rev. 0
  (id 001c:c800)`, `AnathemaRE: RTL8168F/8111F (10ec:8168), PCIe, MSI`, `AnathemaRE: enabled (timer interrupt
  moderation)`, `AnathemaRE: link up, 1000 Mbit/s full duplex, master`.
- ioreg: `AnathemaRE` with IOModel "RTL8168F/8111F", IOVendor "Realtek", IOLinkSpeed 1000000000, IOLinkStatus 3,
  child `en0`. ifconfig en0: `media: autoselect (1000baseT <full-duplex>)`, `status: active`.
- `ipconfig getifaddr en0` = 10.0.2.15 (and SLAAC IPv6 from slirp); `ping -c 5 10.0.2.2`: 0% loss, ~0.24 ms.
- 32 MiB `curl` download, md5 matches: 58-145 MB/s (0.47-1.15 Gbit/s; it varies with the other VMs on the host);
  24 MiB `curl --data-binary` upload, host md5 matches: 12-18 MB/s (100-150 Mbit/s).
- `ifconfig en0 down/up` three times: "disabled"/"enabled"/"link up" each time, address back within 1 s, ping and the
  download (md5 OK) after each.
- `reboot` from adb, adb back after 17-18 s, DHCP, ping, download md5 OK again.
- The driver's IONetworkStats counted the traffic (40740 packets in, 29182 out in one run).

Open points on the macOS side: uploads run at about a tenth of downloads; it is not the timer moderation (same with
`RL_IMTYPE_NONE`, tried and reverted), and the same model gives Linux 0.8-1.5 Gbit/s up, so it is something in the
macOS output path (one TxPoll doorbell per frame, the gated output queue, or macOS's TCP sender), not yet found.
BSD `netstat -I en0` shows Ipkts 0 while the driver's IONetworkStats has the input count; output is counted.

**Later:** patch 0014 adds the RTL8168G and RTL8168H revisions (`hwrev=`) and large send (TSO) on every revision; see [MODEL-rtl8168h.md](MODEL-rtl8168h.md). What this page says about a single revision and no large send describes 0004 alone.
