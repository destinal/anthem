# QEMU model: Intel X550 / X540 10 gigabit Ethernet (`-device x550`)

Patch: `0012-hw-net-x550.patch` (`git -C qemu-src diff anthem-base`): `hw/net/x550.c` (new, ~2000 lines),
`hw/net/Kconfig` (`X550_PCI_EXPRESS`), `hw/net/meson.build`, `hw/net/trace-events` (`x550_*`). Anthem: `nic=x550`.

## What it is

A standalone PCIe device, not a wrapper around `igb_core`: the 82599/X540/X550 register map, interrupt block, NVM
access and PHY differ too much from the 82576. It uses QEMU's `net_tx_pkt` (checksum offload, TSO in software) and
`net_rx_pkt` (header parsing, checksum checks, RSS hash), and follows `igb_core.c` for the advanced descriptors the
families share. Written from Intel's public datasheets and from what Linux ixgbe and OpenBSD ix(4) do.

Properties: `device-id` (default 0x1563 X550-T; 0x15d1 X550-T1, 0x1528 X540-T2, 0x1560 X540-T1), `revision` (1),
`speed` (PHY maximum in Mb/s: 10000 default, 5000, 2500, 1000, 100), `mac`, `netdev`. Through Anthem:
`anthem set ID qemu_args="-global x550.speed=1000"` (or `x550.device-id=0x1528`).

## Modelled

- PCI: 8086:1563 class 0x0200, BAR0 64-bit 128 KiB registers, BAR4 64-bit 16 KiB MSI-X (64 vectors, table 0, PBA
  0x2000). Capabilities where the 82599 family has them, because the drivers read them at fixed offsets: PM 0x40,
  MSI 0x50 (1 vector, maskable), MSI-X 0x70 (Linux reads the table size at 0x72), PCIe 0xa0 (Linux reads
  DevCtl2/LinkSta at 0xa0 + n), AER 0x100, DSN 0x140 (the MAC as EUI-64), FLR.
- Reset: CTRL.RST (self-clearing; registers to defaults, RAL0/RAH0 loaded with the MAC), CTRL.LNK_RST, the GIO
  master disable handshake (STATUS.GIO follows CTRL bit 2), RDRXCTL.DMAIDONE, SECRXSTAT/SECTXSTAT ready.
- Semaphores: SWSM.SMBI set-on-read (driver semaphore); SW_FW_SYNC plain storage (no firmware ever holds a bit).
- NVM: a 2048-word shadow RAM with all section pointers 0xffff, a legacy PBA number, an eTrack ID and a checksum
  that makes words 0x00-0x41 (X550) and 0x00-0x3e (X540) sum to 0xBABA. Read by the X550 through the firmware host
  interface (FLEX_MNG 0x15800 + HICR 0x15F00: command 0x31 "read shadow RAM", answered in place with data from
  byte 12 and HICR.SV), by the X540 through EERD (0x10014). Other host commands (driver info 0xDD, disable RXEN 0xDE:
  clears RXCTRL.RXEN as the firmware would) answer "success". FWSM.FW_VAL (bit 15) set; no manageability mode, no
  NVM recovery mode. EEC reports a present, auto-read-done NVM.
- PHY: clause-45 MDIO through MSCA/MSRWD (address cycle, write, read, read-increment), a PHY at address 0 (others
  read 0xffff) with ID 0x0154/0x0201 (both drivers map it to their "aq" X540/X550 internal PHY), MMDs 1/3/4/7 (+30)
  with STAT2 "device present" and the devices-in-package registers Linux's `mdio45_probe` wants, speed and extended
  ability (10G/1G/100M; the X550's 2.5G/5G come from the MAC type), the advertisement registers (AN 0x10 100M,
  0x20 10G, 0xC400 1G/2.5G/5G), AN restart (self-clearing), PHY XS reset, the vendor low-power bit (powers the link
  down). Autonegotiation takes 300 ms and picks the best speed both the advertisement and the `speed` property
  allow; LINKS reports up and speed (with the NON_STD bit for 2.5G/5G); a change raises EICR.LSC. QEMU's
  `set_link off` drops the link.
- Queues: 64 RX and 64 TX queues (registers for the rest exist as storage), RDBAL..RXDCTL at 0x1000 + 0x40 n with
  the SRRCTL alias at 0x2100, TDBAL..TXDCTL at 0x6000 + 0x40 n, TDWBAL head write-back. RXCTRL.RXEN, DMATXCTL.TE and
  the per-queue enable bits gate the engines. Advanced RX descriptors (one buffer, BSIZEPKT from SRRCTL; frames
  span descriptors when longer) and legacy RX descriptors; advanced TX data and context descriptors (2 contexts per
  queue) and legacy TX descriptors; DD written back on RS.
- Receive: unicast filter on the 128 RAR entries (also through the RAR(0..15) alias at 0x5400 that drivers use),
  multicast hash (MTA, MCSTCTRL.MO/MFE), broadcast (FCTRL.BAM), promiscuous (UPE/MPE), VLAN filter (VFTA when
  VLNCTRL.VFE), VLAN strip (RXDCTL.VME), CRC strip or not (HLREG0.RXCRCSTRP), MAC loopback (HLREG0.LPBK). RSS:
  MRQC hash types, the 40-byte key, RETA (+ERETA on the X550: 512 entries). Write-back: packet type, RSS type and
  hash, IPCS/L4CS/UDPCS with IPE/TCPE, VP and the tag. A queue without free descriptors makes QEMU hold the frame
  until the driver writes RDT (no drop).
- Transmit: IP header checksum (IXSM), TCP/UDP checksum (TXSM), SCTP CRC, TSO (TSE, MSS from the context), VLAN
  insertion (VLE, ether type from DMATXCTL.VT).
- Interrupts: EICR/EICS/EIMS/EIMC/EIAC/EIAM, the 64-vector `_EX` registers, GPIE (MSI-X mode, EIAME), IVAR/IVAR_MISC
  (6-bit vectors), EITR moderation per vector (interval bits 11:3 x 2.048 us, i.e. register x 256 ns). MSI-X queue
  causes clear as their message goes out (OpenBSD ix(4) never clears them itself); other causes clear by EIAC or by
  write. Reading EICS returns causes without clearing (both drivers' MSI-X link handlers); reading EICR clears.
  MSI (edge on the first unmasked cause, moderated by EITR 0; not exercised: Linux goes from MSI-X straight to
  INTx with `pci=nomsi`, and AnathemaIX got MSI-X) and INTx (level).
- Statistics the drivers read, clear on read: good/total packets and octets (64-bit pairs clear on the high half),
  broadcast/multicast, size buckets, per-queue QPRC/QBRC/QPTC/QBTC (queues 0-15), missed/no-buffer counts.

## Not modelled

SR-IOV/VMDq pools and mailboxes, DCB, flow director, RSC (frames are never coalesced; RSC registers are storage),
header split, IPsec, FCoE, PTP/timestamps, flow-control frames, MACsec, the I2C/SFP+/backplane side (X550EM, 82599),
the E610, NVM writes (write commands answer "success" and change nothing), Wake-on-LAN, EEE, thermal sensor events,
migration (the device is marked unmigratable).

## Linux test (phase 1)

Guest: `guest/` (`init`, `make-initramfs.sh`, `hostsrv.py`, `run-linux-test.sh`, which takes a `vmslot.sh` slot).
Shared kernel Linux 7.3.8 with ixgbe built in, `-M q35 -accel kvm -smp 2 -m 384`, `-netdev user`.

Run: `deliver/guest/run-linux-test.sh [device properties]` (env `APPEND`, `SMP`, `QEMU_EXTRA`).

| Variant | Command | Result |
|---|---|---|
| X550-T, MSI-X, 2 CPUs | `run-linux-test.sh` | 0 failures: "ixgbe 0000:00:02.0: Intel(R) 10 Gigabit Network Connection", MAC: 4, NIC Link is Up 10 Gbps, DHCP 10.0.2.15, ping, 32 MiB down 1074-2237 Mbit/s / 24 MiB up 720-746 Mbit/s sha256 match, MSI-X eth0-TxRx-0/1 + eth0 (link) vectors (3272-4356 interrupts during the transfers), 3x down/up with traffic after, /sys statistics moved; no QEMU warnings |
| INTx | `APPEND=pci=nomsi` | traffic passes (1074/419 Mbit/s, after down/up 839/491) on IO-APIC 22; the script's "MSI" check fails by design |
| X540-T2 | `,device-id=0x1528` | 0 failures, MAC: 3, 10 Gbps, 1678-1917 down / 915 up Mbit/s |
| 1 Gb/s PHY | `,speed=1000` + `APPEND=speed=1000` | 0 failures, Link is Up 1 Gbps |
| 2.5 Gb/s PHY, 1 CPU | `,speed=2500`, `SMP=1` | single queue passes all traffic; links at 1 Gbps because Linux leaves 2.5G/5G out of its default advertisement on purpose ("broken network switches"); busybox has no ethtool to ask for them |

The hardware statistics registers move as the driver reads them (trace of an INTx run: GPRC up to 0x30ae, GORCL up
to 0xbca1af, GOTCL up to 0x1057692 per 2-second read).

## macOS test (phase 2)

AnathemaIX (OpenBSD ix(4) port) in an Anthem headless machine (`nic=x550 memory=3G cpus=2`, stick built with
`M27_NET_IX=1`). Script: `macos/macos-test.sh ID [--reboot]`.

| Variant | Result |
|---|---|
| X550-T, default | 0 failures: "AnathemaIX: X550-T2 (8086:1563 rev 1), MAC 52:54:00:12:34:56, PHY id 01540200, MSI-X (queue and link vectors)", en0 10Gbase-T full duplex, DHCP 10.0.2.15, ping, 32 MiB down 349-800 Mbit/s / 24 MiB up 97-133 Mbit/s sha256 match, 400 MB nc upload 160 Mbit/s, 3x ifconfig down/up, reboot and traffic again, no panic |
| X550-T, traced | 32 MiB download at 900 Mbit/s with 1053 queue-vector MSI-X messages; the link vector fired on link up |
| `-global x550.speed=5000` | en0 5000Base-T (OpenBSD's code advertises NBASE-T by default), download sha256 match |
| `-global x550.device-id=0x1528` | "X540-T2", 10Gbase-T, 0 failures (517/375 down, 123/126 up, nc 305 Mbit/s) |

Uploads from macOS stay around 100-300 Mbit/s: the shared issue in `QUEUE.md` (macOS TCP against slirp; Apple's
VirtIO driver shows the same), not this model or driver.

## Debugging

`-msg timestamp=on -trace 'x550_*' -D file` logs every register access, PHY write, host command, link change and
interrupt; gaps in the timestamps show where a driver waits.
