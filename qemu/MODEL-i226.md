# QEMU model: Intel I226-V / I225-V (`-device igc`)

Files: `hw/net/igc.c`, `hw/net/igc_core.c`, `hw/net/igc_core.h`, plus `CONFIG_IGC_PCI_EXPRESS` in `hw/net/Kconfig`,
a `meson.build` line and two trace events (`igc_mmd_read/write`). Patch: `0006-hw-net-i226.patch` (against
`anthem-base`); `0006-delta-eitr.patch` is the one change made after the coordinator re-made the patch (EITR timing,
below).

## What it is

A fork of QEMU's igb (82576) model. The igc family keeps the 82576's advanced descriptors, per-queue registers
(0xC000/0xE000 + 0x40·n), RCTL/TCTL/SRRCTL/RXCSUM/MRQC/RETA, statistics block and MSI-X scheme, so the descriptor,
DMA, offload (checksum, TSO, VLAN), filtering, RSS, statistics and interrupt-moderation code is igb's. Changed for
the I225/I226:

| Area | Model |
|---|---|
| PCI | 8086:125c rev 4 (I226-V) by default; properties `device-id` and `revision` (`device-id=0x15f3,revision=3` = I225-V). Subsystem 8086:0000. BAR 0 = 1 MiB registers (32-bit), BAR 3 = 16 KiB MSI-X. No I/O or flash BAR. Caps: PM, MSI (1 vector), MSI-X (5 vectors), PCIe endpoint, AER, DSN (MAC as EUI-64), FLR |
| Queues | 4 Tx + 4 Rx; SR-IOV, VMDq pools, mailboxes removed |
| Registers moved vs 82576 | ICR/ICS/IMS/IMC/IAM at 0x1500..0x1510, EERD at 0x12014 (EEWR/SRWR 0x12018 ignored); the old 0xC0..0xE0/0x14 offsets read as unknown |
| IVAR | I225 layout: IVAR0 + (q >> 1), bytes Rx(2n), Tx(2n), Rx(2n+1), Tx(2n+1); IVAR_MISC for link/other |
| Reset | CTRL.RST (Linux) and CTRL.DEV_RST bit 29 (OpenBSD) both reset the device; CTRL.PHY_RST sets PHPM (0xE14) RST_COMPL bit 8 |
| NVM | flash with shadow RAM: EECD FLASH_DETECTED_I225 (bit 19), AUTO_RD, FLUDONE; FLUPD completes at once; 64-word image with MAC (0-2), IDs (0x0B-0x0D), no alternate MAC (0x37 = 0xFFFF), checksum (0x3F, sum 0xBABA) |
| PHY | internal GPY 2.5G PHY at any MDIO address (drivers use 0), ID 0x67C9DC00 rev 3; clause-22 regs 0-15 + vendor regs 16-31 stored; MMD access through regs 13/14 to MMD 7 reg 0x20 (2.5G advertisement, writable) and 0x21 (link partner 2.5G); GPHY version reg 0x1E |
| Link | autonegotiation completes 500 ms after restart (igb's timer); speed = best common of our advertisement and an always-willing partner: 2500 (STATUS SPEED_1000 + bit 22), 1000, 100, 10; full duplex; flow control RX/TX |
| Extra registers kept as storage | EEER, EEE_SU, IPCNFG, LTRC/LTRMINV/LTRMAXV, DMACR, DMCTLX, DMCTXTH, DMCRTRH, FCRTC, PCIEMISC, TSN (TQAVCTRL, TXQCTL, BASET, QBVCYCLET, STQT, ENDQT, TXARB, GTXOFFSET, DTXMXPKTSZ), PSRTYPE, VLANPQF, FHFTSL, WUFC_EXT, TSAUXC, TSIM, TSICR (w1c), TSSDP, RETX_CTL, PTM_CYCLE_CTRL, PCIE_DIG/PHY_DELAY, FLSWCTL (DONE set), FLSECU |
| PTM | no PTM capability is exposed; PTM_STAT reads VALID if a driver enables PTM anyway |
| Statistics | igb's counters, plus I225-only counters that read as zero (RERC, HTDPMC, RPTHC, HGPTC, RXDMTC, HGORC/HGOTC, LENERRS, TLPIC, RLPIC); RQDPC writable |
| Interrupt moderation | EITR interval = register value x 256 ns (bits 14:2 in 1.024 us). igb's code used x 1024 ns, 4x too slow |
| SYSTIM | reading SYSTIMR latches SYSTIML/H (igb's 64-bit counter semantics, not the I225's ns/s format) |

## Limits

- No real I225 PTP clock semantics (SYSTIM is igb's counter), no TSN/launch-time scheduling, no EEE/LTR behaviour,
  no PCIe PTM, no flash write-back (NVM updates are accepted and forgotten), no Wake on LAN.
- The link partner always accepts 2500 full duplex; `set_link` off/on from the monitor works as on igb.
- The PCIe link status reads "Unknown x255" when the device sits on the q35 root bus (as Anthem places it); cosmetic.

## Linux results (shared kernel 7.3.8, built-in igc)

`deliver/guest/run-linux-test.sh` (QEMU `-M q35 -accel kvm -cpu host -smp 2 -m 512`, `-netdev user`, host server
`hostsrv.py` on 127.0.0.1). Final run, after the EITR fix, 0 failures:

    PASS: driver igc on 0x8086:0x125c rev 0x04
    PASS: carrier up / link speed 2500 Mb/s full / dhcp 10.0.2.15/24 / ping 10.0.2.2
    PASS: first download 33554432 bytes sha256 match, 2064.9 Mbit/s
    PASS: first upload 25165824 bytes sha256 match, 1184.3 Mbit/s
    PASS: interrupts on MSI/MSI-X, 6597 during transfers   (eth0, eth0-rx-0/1, eth0-tx-0/1 on PCI-MSIX)
    PASS: statistics moved: rx_bytes 35879305 tx_bytes 26192956
    PASS: down/up 1..3: carrier back, 2500 Mb/s; ping after down/up
    PASS: after-updown download ... 3834.8 Mbit/s; upload ... 1258.3 Mbit/s

Before the EITR fix: download 0.8-1.2 Gbit/s, upload 0.8-1.7 Gbit/s. Also passed (before the fix): as I225-V
(`,device-id=0x15f3,revision=3`), and with `pci=nomsi` (legacy INTx on IO-APIC 22; only the MSI check fails, as it
must). No QEMU warnings; `-trace e1000e_wrn_regs_*` shows no unknown register reads or writes from Linux igc.

## macOS results (Anthem headless machine, macOS 27.3 26C5056a, AnathemaIGC)

`deliver/macos/macos-test.sh t --reboot` (machine: headless, nic=i226, 4 GB, 2 CPUs, slirp; stick built with
`M27_NET_IGC=1`). Final run, 0 failures:

    AnathemaIGC: I226-V (8086:125c rev 4), MAC 52:54:00:12:34:56, MSI-X
    AnathemaIGC: link up, 2500 Mbit/s full duplex
    PASS: en0 link: media: autoselect (2500Base-T <full-duplex>) / DHCP: en0 10.0.2.15
    PASS: ping 10.0.2.2 (0.0% loss, ~0.15 ms)
    PASS: download 33554432 bytes sha256 match, 1144 Mbit/s (1170, 1241 in the later rounds)
    PASS: upload 25165824 bytes sha256 match, 148 Mbit/s (curl --data-binary from a file)
    PASS: bulk upload 400 MB through nc in 6s, 559 Mbit/s (12-14 s, 240-280 Mbit/s in earlier runs)
    PASS: down/up 1..3: address back; traffic again
    PASS: rebooted, adb back; DHCP; traffic again

Upload is far below download: no TSO, one TDT write (a VM exit) per frame, and curl reading a file adds more.
`netstat -I en0 -b` counts both directions (Ipkts via `ifnet_stat_increment_in`, see the kext's README).
