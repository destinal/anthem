# QEMU model: Intel I210 / I211 (`-device i210`)

Files: `hw/net/i210.c`, plus `CONFIG_I210_PCI_EXPRESS` in `hw/net/Kconfig` (selects `IGB_PCI_EXPRESS`), a `meson.build`
line and one trace event (`i210_phy`); and one change to QEMU's igb core, `hw/net/igb_core.c` + `igb_regs.h` (below).
Patch: `0007-hw-net-i210.patch` (against `anthem-base`).

**The one core change: legacy Rx descriptors.** QEMU's `igb_core.c` always wrote advanced Rx descriptors; its
`igb_rx_use_legacy_descriptor()` was a stub returning false, with a TODO "If SRRCTL[n].DESCTYPE = 000b, the 82576
uses the legacy Rx descriptor". OpenBSD's em(4) leaves DESCTYPE at 000b on the I210 and reads the legacy layout
(status at byte 12, which in the advanced write-back is the low byte of the length), so with the stub it never saw a
received frame. The predicate now takes the queue and checks its SRRCTL; the legacy read/write code the core already
had does the rest. RSS and the descriptor length are decided on queue 0's type (both layouts are 16 bytes), and an
`assert(!rss_info->enabled)` in the legacy write path became a comment (a guest could otherwise abort QEMU by mixing
RSS with a legacy queue). This also changes `-device igb` for a guest that leaves DESCTYPE at 000b: it now gets
legacy descriptors, as on a real 82576; Linux igb and igbvf set the advanced type and are not affected.

## What it is

A PCI device around QEMU's own igb (82576) core, `igb_core.c`, which it does not change. The I210/I211 keep the 82576's
advanced descriptors, per-queue registers, RCTL/TCTL/SRRCTL/RXCSUM/MRQC/RETA, the EICR/EIMS/GPIE/EITR interrupt
scheme, filters, offloads (checksum, TSO, VLAN), RSS and statistics, so all of that is the core's. `i210.c` catches the
registers where the I210 differs before the core sees them:

| Area | Model |
|---|---|
| PCI | 8086:1533 rev 3 (I210 copper, with flash) by default; `device-id=0x1539` = I211, `device-id=0x157b` = I210 flashless (other IDs are refused); `revision` property. Subsystem 8086:0000. BAR 0 = 128 KiB registers, BAR 2 = 32-byte I/O window (IOADDR/IODATA), BAR 3 = 16 KiB MSI-X. Caps: PM, MSI (1 vector), MSI-X (5 vectors), PCIe endpoint, AER, DSN (MAC as EUI-64), FLR. No SR-IOV, no ARI (the 82576's are not exposed) |
| NVM, flash part (0x1533) | EECD reports FLASH_DETECTED (bit 19; OpenBSD calls it FLUPD) and AUTO_RD (bit 9, em(4) polls it); EERD at 0x14 reads a 64-word shadow RAM: MAC (0-2), subsystem (0x0B/0x0C), device ID (0x0D), init control words, no alternate MAC (0x37 = 0xFFFF), checksum (0x3F, sum 0xBABA) |
| NVM, I211 / flashless I210 | EECD bit 19 clear; the iNVM (OTP) at 0x12120, 64 dwords: word-autoload records for MAC words 0-2, then uninitialised. Everything else reads as the drivers' documented defaults |
| EEMNGCTL | 0x12030 reads CFG_DONE0 (bit 18); writes ignored |
| PHY | internal PHY at MDIO address 1, ID 0x01410C00 (Marvell-style register map). Clause-22 regs 0, 1, 4-10, 15 of page 0 are the igb core's (its autonegotiation timer, link, flow-control resolution); IDs 2/3, page select (22), copper status (17: speed, duplex, resolved, link, computed from STATUS) and every other register of every page are storage in `i210.c`. Other MDIO addresses answer with MDIC.ERROR. CTRL.PHY_RST resets the PHY storage |
| IVAR | 82580/I210 layout (IVAR0 + (q >> 1); bytes Rx(2n), Tx(2n), Rx(2n+1), Tx(2n+1)) translated to and from the core's 82576 layout on every access (no state of its own) |
| Interrupt moderation | EITR interval = raw register value x 256 ns (bits 14:2 in 1.024 us steps), set on the core's timers after realize; the core's own 1024 ns is 4x too slow. MSI/INTx: no moderation (as the core) |
| Extra registers kept as storage | ITR 0xC4, MDICNFG, PHPM 0xE14, EEER/EEE_SU/IPCNFG, LTRC, DMACR, DMCTXTH, DTXMXPKTSZ, TQAVCTRL, EEARBC, FLA, FLSWCTL, TSSDP, PCIEMISC, SAQF/DAQF/SPQF/FTQF 0x5980-0x59FC, TSAUXC, TSIM |
| Statistics | the core's counters, plus I210-only counters that read as zero (CBTMPC, SEC, HTDPMC, CBRMPC, RPTHC, ICRX*/ICTX*, HGPTC, RXDMTC, HGORC/HGOTC, LENERRS); RQDPC and TSICR writes accepted |

What differs between the members, as modelled:

| | I210 (0x1533) | I210 flashless (0x157b) | I211 (0x1539) |
|---|---|---|---|
| MAC address and settings from | SPI flash, shadow RAM through EERD | iNVM (OTP) | iNVM (OTP) |
| EECD bit 19 | set | clear | clear |
| Queues on the real part | 4 Tx / 4 Rx | 4 / 4 | 2 / 2 |

The queue count is not enforced by the model (the core has 16): drivers choose by device ID (Linux igb uses 2 on the
I211). Real I211s also lack the I210's PCIe time sync and AVB/TSN shapers; the model has neither for any member.

## Limits

- No flash write-back (EEWR/flash update are not modelled), no I210 PTP clock beyond the core's SYSTIM, no AVB/TSN
  (Qav) shaping, no EEE/LTR/DMA coalescing behaviour, no Wake on LAN, no SerDes/SGMII media (copper only).
- The flashless PLL workaround Linux runs on 0x157b reads PHY page 0xFC reg 0x0E: storage, reads 0, which Linux takes
  as "PLL configured".
- The I210-only counters read as 0; the core's GPRC/GORC/etc. count.
- PCIe link status reads "unknown" when the device sits on the q35 root bus (as Anthem places it); cosmetic.

## Linux results (shared kernel 7.3.8, built-in igb)

`guest/run-linux-test.sh [device properties]` (QEMU `-M q35 -accel kvm -cpu host -smp 2`, `-netdev user`, host server
`guest/hostsrv.py` on 127.0.0.1; first runs at `-m 512`, later ones at `-m 384` through a VM slot). No QEMU warnings,
and `-trace enable=e1000e_wrn_regs_read_unknown -trace enable=e1000e_wrn_regs_write_unknown` empty after the storage
above was added.

I210 (0x1533), 0 failures:

    PASS: driver igb on 0x8086:0x1533 rev 0x03
    igb: Intel(R) Gigabit Ethernet Network Connection / eth0: PBA No: 1040FF-0FF
    igb: Using MSI-X interrupts. 2 rx queue(s), 2 tx queue(s)
    PASS: carrier up / link speed 1000 Mb/s full / dhcp 10.0.2.15/24 / ping 10.0.2.2 (0.15 ms)
    PASS: first download 33554432 bytes sha256 match, 1789.6 Mbit/s   (other runs 2983, 3355)
    PASS: first upload 25165824 bytes sha256 match, 958.7 Mbit/s      (other runs 746, 839)
    PASS: interrupts on MSI/MSI-X, 7931 during transfers (eth0, eth0-rx-0/1, eth0-tx-0/1 on PCI-MSIX)
    PASS: statistics moved: rx_bytes 35910385 tx_bytes 26213552
    PASS: down/up 1..3: carrier back, 1000 Mb/s; ping after down/up
    PASS: after-updown download ... 3355.4 Mbit/s; upload ... 1184.3 Mbit/s

I211 (`,device-id=0x1539`) and flashless I210 (`,device-id=0x157b`): 0 failures each, same lines (downloads 2.1-3.4
Gbit/s, uploads 0.45-1.2 Gbit/s). With dynamic debug on `e1000_i210.c` Linux logs "NVM word 0x43 is not mapped",
i.e. it took the iNVM path; `mac=52:54:00:aa:bb:cc` came through.

Legacy INTx (`APPEND=pci=nomsi`): everything passes on IO-APIC 22 (3746 interrupts) except the MSI check, as it must.

After the igb_core change (legacy Rx descriptors), again 0 failures for `-device i210` (downloads 1.2 / 3.0 Gbit/s,
uploads 0.7 / 1.1 Gbit/s, 8442 MSI-X interrupts, no unknown registers) and for QEMU's own `-device igb` (82576,
`DEV=igb run-linux-test.sh`: 0.5-0.8 Gbit/s down, 1.2 Gbit/s up; the unknown-register reads it logs are the 82576
model's own, unchanged). The 82576 takes 2611 interrupts for the same transfers: the EITR scaling the i210 corrects.

## macOS results (Anthem headless machine, macOS 27.3 26C5056a, AnathemaEM)

`macos/macos-test.sh t [--reboot]` (machine: headless, nic=i210, 3 GB, 2 CPUs, slirp, disk_writes=discard; stick
built with `M27_NET_EM=1` by `anthem stick t build`). The host was heavily loaded during these runs (load average
43-45 on 20 threads, five VMs), so the throughput numbers are low and vary.

I210 (8086:1533, flash NVM), `--reboot`, 0 failures:

    AnathemaEM: I210 (8086:1533 rev 3), flash NVM, phy 0x01410c00, MAC 52:54:00:12:34:56, MSI-X
    AnathemaEM: link up, 1000 Mbit/s full duplex
    PASS: AnathemaEM attached; en0 link: media: autoselect (1000baseT <full-duplex>); DHCP: en0 10.0.2.15
    PASS: ping 10.0.2.2 (0.0% loss)
    PASS: download 33554432 bytes sha256 match, 99 Mbit/s (68 after down/up, 119 after reboot)
    PASS: upload 25165824 bytes sha256 match, 60 Mbit/s (69, 60)
    PASS: bulk upload 400 MB through nc in 38s, 88 Mbit/s
    PASS: down/up 1..3: address back; traffic again
    PASS: rebooted, adb back; DHCP 10.0.2.15; traffic again
    netstat -I en0 -b after the run: Ipkts 40870 Ibytes 35975168 Opkts 29581 Obytes 26820608

Three curl downloads of the same 32 MB right after, with the load still at 45: 319, 420, 407 Mbit/s.

I211 (`anthem set t qemu_args="-global i210.device-id=0x1539 -global i210.mac=52:54:00:21:10:11"`), 0 failures:

    AnathemaEM: I211 (8086:1539 rev 3), iNVM, phy 0x01410c00, MAC 52:54:00:21:10:11, MSI-X
    PASS: attach (IOModel "I211"), 1000baseT full-duplex, DHCP 10.0.2.15, ping
    PASS: download 420 / 607 Mbit/s, upload 133 / 124 Mbit/s (sha256 match), bulk nc upload 305 Mbit/s
    PASS: down/up 1..3: address back; traffic again

The I211's MAC address came from the model's iNVM records through OpenBSD's `em_read_invm_i210`.

What the first macOS run found in the model: with QEMU's igb core writing advanced Rx descriptors whatever SRRCTL
said, AnathemaEM (em(4)'s legacy Rx descriptors) transmitted but never saw a frame (DHCP fell back to 169.254, Ipkts
0). `-trace e1000e_rx_*` through `anthem qmp t human-monitor-command` showed the frames written to the guest; the core
change above fixed it.

Uploads are slow on every driver and Apple's own VirtIO (the shared ~145 Mbit/s issue, QUEUE.md); not chased here.
