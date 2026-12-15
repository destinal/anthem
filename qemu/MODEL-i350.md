# QEMU model: Intel I350 (`-device i210,device-id=0x1521`) and the 82576 (`-device igb`)

Patch: `0019-hw-net-i350.patch` (`git -C qemu-src diff anthem-base`; anthem-base already carries the I210 agent's
0007, so 0019 is only the I350 delta, all in `hw/net/i210.c`). No change to `igb_core.c`, `igb.c`, Kconfig or meson.

## The 82576: QEMU's own `-device igb`, as it is

By the owner's rule the 82576 is not modelled: QEMU's `igb` is an 82576 (8086:10c9 rev 1, IGP03 PHY ID 0x02A80390,
10 MSI-X vectors, EEPROM through EERD). Tested unchanged. The only igb-core change in this tree is the I210 agent's
legacy Rx descriptors (0007), which OpenBSD em(4), and so AnathemaEM, needs on the 82576 as well.

Known model limits seen on the way (not fixed, per the rule): the core counts EITR in 1024 ns units, 4x too slow (the
I210 wrapper corrects this for itself; on `-device igb` an OpenBSD-style EITR of 500 gives ~2000 interrupts/s instead
of 8000); the 82576 core does not know the statistics registers 0x4038-0x4124 Linux reads (541 "unknown register"
reads per Linux run, also before any change here); EEMNGCTL never shows CFG_DONE (Linux and em(4) wait 100 ms and go
on).

## The I350: the I210 model with an I350 device ID

The I350 is the 82576's successor and the I210's elder sibling: the 82580-generation register map (row-major IVAR,
MDICNFG, EEE, DMA coalescing) on the 82576's descriptors, queues, interrupt scheme and offloads. So it is a fourth
`device-id` of the I210 agent's wrapper around the unchanged igb core, and every I210 fix (IVAR translation, EITR at
256 ns, the extra storage registers and zero counters, PHY storage, AUTO_RD) applies to it. What differs from the
I210, as modelled:

| Area | I350 (0x1521) |
|---|---|
| PCI | 8086:1521 rev 1 (the `revision` default is now per part: 3 for I210/I211, 1 for the I350; an explicit `revision=` still wins). LAN function 0 only. 10 MSI-X vectors (I210: 5). Same BARs and capabilities as the I210 model; no SR-IOV, ARI, ACS, TPH or LTR (the real I350 has them) |
| NVM | an EEPROM, not the I210's flash: EECD bit 19 clear, AUTO_RD set, EECD.SIZE_EX = 3 (512 words; both drivers bound EERD reads by it and the sections below reach word 0x13F). One 64-word section per LAN function at 0x00, 0x80, 0xC0, 0x100, each with its MAC address and its own 0xBABA checksum (Linux `igb_validate_nvm_checksum_i350` checks all four; OpenBSD reads the MAC at the function's offset). Function 0 is the model's MAC, functions 1-3 the next three addresses. The rest of section 0 is the I210 template (no alternate MAC, no ETS thermal config word) |
| EEMNGCTL | at 0x1010, where the 82576 has it (I210: 0x12030): reads the core's value with CFG_DONE0 (bit 18) set |
| PHY | 82580-family internal PHY at MDIO address 1, ID 0x015403B0 (`I350_I_PHY_ID`; both drivers pick the `e1000_phy_82580` / `em_phy_82580` paths from it). **No page select**: register 22 is the PHY's configuration register (CRS on Tx, downshift), stored. Register 26 (PHY status 2) is computed from STATUS: speed in bits 9:8 (0x200 = 1000, 0x100 = 100), the only field the drivers act on (Linux reads it for polarity, MDI-X and speed in `igb_get_phy_info_82580`); polarity/MDI-X read as normal/MDI. 18 (control 2, MDI-X), 31 (diagnostics: cable length 0 = valid) and the rest are storage. Clause-22 regs 0-15 stay the igb core's, as on the I210 |
| Registers Linux touches on an I350 and the core lacks | storage: TXSWC 0x5ACC, DVMOLR(0..7) 0xC038 + 0x40n, thermal THMJT..THHIGHTC 0x8100-0x810C; read as 0: LVMMC 0x3548 (no VM misbehaviour), THSTAT 0x8110 (no thermal event), SYSTIMR 0xB6F8 (Linux reads it before SYSTIML on the I350) |

After these, `-trace enable=e1000e_wrn_regs_read_unknown -trace enable=e1000e_wrn_regs_write_unknown` is empty for a
full Linux run on the I350.

Use: `-device i210,device-id=0x1521,netdev=n0`; in Anthem `nic=i210` + `anthem set ID qemu_args="-global
i210.device-id=0x1521"`.

## Limits

- Copper LAN function 0 only: no fibre (0x1522), SerDes (0x1523), SGMII (0x1524) or DA4 (0x1546); a multi-function
  four-port device is not modelled (the NVM still carries four valid sections, because Linux checks them all).
- No SR-IOV / VMDq pools beyond what the 82576 core already does; DVMOLR and TXSWC are storage. No thermal sensor
  behaviour, no DMA coalescing or EEE behaviour (storage), no I2C (I2CPARAMS was never touched in the runs).
- Real I350s always strip the Rx CRC whatever RCTL.SECRC says (both drivers set SECRC anyway); the model follows
  SECRC like the core.
- Everything in MODEL-i210.md's limits applies too.

## Linux results (shared kernel 7.3.8, built-in igb)

`guest/run-linux-test.sh [device properties]` (the I210 agent's guest, renamed paths; `-m 384 -smp 2`, through a VM
slot), all runs after the final change, with the unknown-register traces on (`work/linux-all.sh`):

| Run | Result | Down / up (Mbit/s, first; after down/up) | Interrupts | Unknown regs |
|---|---|---|---|---|
| I350 `,device-id=0x1521` | 0 failures | 2440 / 746; 1917 / 671 | MSI-X: eth0 + rx-0/1 + tx-0/1, 9304 during transfers | 0 |
| I350, `pci=nomsi` | 1 failure (the MSI check, as it must) | 767 / 746; 1167 / 719 | legacy INTx, "1 rx queue" | 0 |
| I210 (default) | 0 failures | 1413 / 694; 2983 / 774 | MSI-X, 9628 | 0 |
| I211 `,device-id=0x1539` | 0 failures | 2983 / 1258; 2684 / 1060 | MSI-X, 5434 | 0 |
| I210 flashless `,device-id=0x157b` | 0 failures | 1678 / 1258; 1413 / 805 | MSI-X, 5986 | 0 |
| 82576 `DEV=igb` | 0 failures | 926 / 1007; 895 / 1060 | MSI-X, 2964 | 541 (the 82576 core's own, unchanged) |

I350 probe and link lines: `igb 0000:00:02.0: Using MSI-X interrupts. 2 rx queue(s), 2 tx queue(s)`, `igb ... eth0:
igb: eth0 NIC Link is Up 1000 Mbps Full Duplex, Flow Control: RX/TX` (and again after each of the 3 down/ups); DHCP
10.0.2.15, ping 10.0.2.2, 32 MiB download and 24 MiB upload sha256 match, statistics moved. A first I350 run before
the register additions also passed (0 failures, 1074 / 875 and 1678 / 805 Mbit/s); its PHY trace showed Linux reading
IDs 2/3 (0x0154 / 0x03b0), 22 and 18 (read-modify-write), 26 (4 reads, at link up) and the clause-22 block.

Baseline before any change: `DEV=igb` 0 failures (813 / 1060, 790 / 1258 Mbit/s; 2968 MSI-X interrupts).

## macOS results (Anthem headless machine, macOS 27.3, AnathemaEM on agent/net-i350)

Machine: `anthem create t ... kind=headless disk_writes=discard nic=i210 memory=3G cpus=2`; stick by `anthem stick t
build` (M27_NET_EM from nic=i210); test `macos/macos-test.sh t --reboot` (the I210 agent's script, port changed).

I350 (`qemu_args="-global i210.device-id=0x1521"`), 0 failures:

    AnathemaEM: I350 (8086:1521 rev 1), EEPROM, phy 0x015403b0, MAC 52:54:00:12:34:56, MSI-X
    AnathemaEM: link up, 1000 Mbit/s full duplex
    PASS: attached (IOModel "I350"); en0 autoselect (1000baseT <full-duplex>); DHCP en0 10.0.2.15; ping 10.0.2.2
    PASS: download 33554432 bytes sha256 match, 1103 Mbit/s (1000 after down/up, 1146 after reboot)
    PASS: upload 25165824 bytes sha256 match, 103 Mbit/s (143, 146); bulk 400 MB nc upload 224 Mbit/s
    PASS: down/up 1..3: address back; traffic again; rebooted, adb back, DHCP, traffic again
    netstat -I en0 -b at the end: Ipkts 40808 Ibytes 35957760 Opkts 29224 Obytes 26779648; no panic in the serial log

82576 (QEMU `-device igb`: `anthem set t network=none qemu_args="-netdev user,id=n0 -device igb,netdev=n0"`; nic
stays i210 so the stick keeps M27_NET_EM), 0 failures:

    AnathemaEM: 82576 (8086:10c9 rev 1), EEPROM, phy 0x02a80390, MAC 52:54:00:12:34:56, MSI-X
    PASS: attached, 1000baseT full-duplex, DHCP 10.0.2.15, ping
    PASS: download sha256 match 695 / 897 / 862 Mbit/s; upload 140 / 144 / 144 Mbit/s; bulk nc upload 373 Mbit/s
    PASS: down/up 1..3, reboot, traffic again; netstat Ipkts 40700 Ibytes 35891200; no panic
    tcpdump -e in the guest: ICMP echo reply "length 98" (64-byte ICMP), so rxeof trims the 82576's FCS

I210 regression (nic=i210, the I210 agent's `i210/deliver/macos/macos-test.sh t --reboot` run unchanged): 0 failures
(`AnathemaEM: I210 (8086:1533 rev 3), flash NVM, phy 0x01410c00`; downloads 78 / 475 / 500, uploads 63 / 118 / 122
Mbit/s, bulk 146; host loaded). I211 regression (`qemu_args="-global i210.device-id=0x1539 -global
i210.mac=52:54:00:21:10:11"`, same script without reboot): 0 failures (`AnathemaEM: I211 (8086:1539 rev 3), iNVM, phy
0x01410c00, MAC 52:54:00:21:10:11`; downloads 730 / 704, uploads 126 / 77, bulk 373 Mbit/s). No panic in any run's
serial log.

Uploads are slow on every driver and on Apple's own VirtIO (the shared slirp/macOS TCP issue in QUEUE.md); not
chased here.
