# QEMU model: Intel I219-LM (PCH LAN), `-device i219`

Patch: `0003-hw-net-i219.patch` (against QEMU 11.1.4 + Anthem's patches, tag `anthem-base`): `hw/net/i219.c` (new),
`hw/net/Kconfig` (`I219_PCI`), `hw/net/meson.build`, `hw/net/trace-events` (`i219_*`). GPL-2.0-or-later like the
file it is based on (`e1000e.c`).

## Design

The I217/I218/I219 MAC is the 82574's descriptor/DMA design, so the data path is QEMU's own `e1000e_core.c`, used
as is (not copied). `i219.c` is the PCI device around it: every BAR0 access goes through `i219_reg_read/write`,
which handle the PCH registers and pass the rest to `e1000e_core_read/write`.

## What is modelled

- **PCI**: 8086, device ID a property (`device-id`, default **0x15bb**, Cannon Point I219-LM), revision 0x10, class
  0200, subsystem properties. Conventional PCI function as the real one (no PCIe capability): PM at 0xC8, MSI at
  0xD0 (1 vector, 64-bit, no masking). BAR0 128 KiB MMIO. Lynx Point IDs (0x153a/0x153b/0x155a/0x1559/0x15a0-3) also
  get BAR1 (4 KiB flash registers) and BAR2 (32-byte I/O window), as the real I217/I218.
- **Semaphores**: EXTCNF_CTRL.SWFLAG (granted on write; cleared by MAC reset), FWSM (FW_VALID when `me=on`, RSPCIPHY
  always set so PHY resets are not blocked, ULP_CFG_DONE), H2ME. A small ME answers the ULP handshake: H2ME.ULP set ->
  PHY into ULP, FWSM.ULP_CFG_DONE set; H2ME.ULP cleared -> ULP configuration in the PHY cleared, PHY out of ULP,
  ULP_CFG_DONE cleared.
- **PHY ("HV" family, ID 0x0154/0x00A0, Linux type i217)** behind MDIC: MDIO addresses 1 and 2; registers 0-15 IEEE
  (backed by the core's PHY array, so the core's autonegotiation timer and link logic work); page select in register
  31 as page << 5; address 2 registers 16-31 = copper registers (16/17 the EMI address/data port into a sparse EMI
  space, 26 the status 2 / HV_M_STATUS register computed from the link); address 1 pages 768-799 (page 0 = 768:
  OEM bits with RESTART_AN, SMBus address, LED config; 769 port control incl. CV_SMB_CTRL; 770 HV_PM_CTRL with K1
  enable; 779 I218_ULP_CONFIG1 with START committing ULP entry/exit; others plain), page 800 = wake-up registers
  behind opcodes 0x11/0x12. BMCR reset/restart/power-down act on the link. CTRL.PHY_RST is a PHY hardware reset.
- **MDIO only works when MAC and PHY agree on the interconnect**: PHY mode = SMBus when in ULP or CV_SMB_CTRL.FORCE,
  MAC mode = CTRL_EXT.FORCE_SMBUS. A mismatch, or the PHY powered off, gives MDIC READY|ERROR and data 0xFFFF.
- **LANPHYPC**: CTRL.LANPHYPC_OVERRIDE with VALUE=0 powers the PHY off (link down, MDIO dead); clearing the override
  powers it up from defaults (out of ULP, PCIe mode), sets CTRL_EXT.LPCD, restarts autonegotiation.
- **K1**: Kumeran registers through KMRNCTRLSTA (REN read latch), K1_CONFIG defaults to enabled; HV_PM_CTRL K1 bit.
  Stored and read back; K1 has no effect on traffic in the model.
- **FEXTNVM, 3-9, 11, 12, PHY_CTRL, IOSFPC, LTRV, PBECCSTS, KABGTXD, EXFWSM, FFLT_DBG, FCRTV_PCH, RAICC**: plain
  registers, kept across MAC reset. STRAP read only (NVM size 8 KiB, SMBus address 0x64).
- **NVM**: an 8 KiB GbE region (two 4 KiB banks) built at realize from the MAC address: words 0-2 MAC, word 3 bit 0
  (checksum valid, so drivers do not rewrite it), PBA, device/subsystem IDs, word 0x13 bank signature 10b, K1 word,
  checksum to 0xBABA. Reached through the GbE flash registers (GFPREG, HSFSTS/HSFCTL, FADDR, FDATA0, PR0): BAR0 +
  0xE000 with 32-bit HSFSTS/HSFCTL for Sunrise Point and later, BAR1 with 16-bit registers for Lynx Point. Read,
  write and 4 KiB erase cycles, completing at once (FDONE). RAR0 is loaded with the same MAC at reset.
- **MAC reset (CTRL.RST)** resets the MAC through the core but keeps the PHY (the core would reset both), clears
  LANPHYPC override, sets STATUS.LAN_INIT_DONE (cleared by writing it 0) and PHYRA with PHY_RST.
- **MTA**: the PCH's 32-entry, 10-bit hash table, expanded into the core's 128-entry, 12-bit one.
- **ICR bit 3 (RXSEQ)** can be unmasked (the 82574 core refuses it; Linux's MSI self-test needs it).
- **Boot state** as firmware leaves it: PHY powered and configured, out of ULP, interconnect on PCIe, link up.
  `ulp=on` starts instead as after S5 with ULP armed (PHY in ULP/SMBus, ME's ULP_CFG_DONE set when `me=on`).
- **`x-flush-required`** (test aid, off by default, SPT+ IDs): PCI config 0xE4 bit 8 (FLUSH_DESC_REQUIRED) reads 1
  while a transmit ring is programmed, until the driver queues one more descriptor after seeing it, and again after
  the next MAC reset. The model never hangs; this only lets the drivers' ring-flush path run.
- Migration state (`vmstate`) is defined; migration was not tested.

## Not modelled

ME traffic, manageability (AMT mode stays 0), SMBus traffic itself, EEE/LPI effects, LPLU/GbE-disable lowering the
negotiated speed (always 1000/full), K1 power effects, the descriptor-ring hang itself, flash write protection,
wake-on-LAN, the Linux "PCIm2PCI" arbiter (82579 only), MSI-X (the real part has none), TSN/timestamping beyond the
core's. Extra unicast addresses (SHRA) are the core's RA[1..11] and filter.

## Linux results (e1000e, shared 7.3.8 bzImage; guest in `linux-guest/`)

Command: `python3 linux-guest/server.py work/srv 18219 &` then `linux-guest/run.sh ",<options>"` (QEMU q35, KVM,
512 MB, `-netdev user`). Every run below: probe as `MAC: <type>, PHY: 12` (12 = e1000_phy_i217), MSI (counted in
/proc/interrupts as PCI-MSI eth0), `NIC Link is Up 1000 Mbps Full Duplex`, DHCP 10.0.2.15, ping 10.0.2.2 5/5, 32 MiB
HTTP download sha256 match, 24 MiB upload with server-side sha256 match, `ip link set eth0 down/up` x3 with link
back each time, traffic again, `/sys/class/net/eth0/statistics` moving with 0 errors, no QEMU warnings
(`-d guest_errors,unimp` on).

| options | Linux MAC type | download | upload |
|---|---|---|---|
| (default, 0x15bb, me=on) | 13 pch_cnp | 2440 Mbit/s | 1060 Mbit/s |
| me=off | 13 | 2440 | 1118 |
| ulp=on | 13 | 2983 | 1258 |
| me=off,ulp=on | 13 | 2440 | 1342 |
| device-id=0x156f | 12 pch_spt | 2983 | 1118 |
| device-id=0x153a (flash in BAR1) | 11 pch_lpt | 2684 | 1342 |
| device-id=0x153a,me=off | 11 | 2440 | 1060 |
| final model re-run: default / ulp=on / 0x156f+x-flush-required | 13/13/12 | 1917-2065 | 1060-1258 |

Seen on the way: before the RXSEQ fix, `MSI interrupt test failed, using legacy interrupt`.

## macOS results (AnathemaGbE on agent/net-i219, Anthem headless machine, nic=i219)

Machine: `anthem create t disk=.../anthem-headless.target.qcow2 stick=... kind=headless disk_writes=discard nic=i219
memory=4G cpus=2`, `anthem stick t build`; variants through `anthem set t qemu_args="-global i219.<prop>=<v>"`.
Each run: driver log `AnathemaGbE: <model> (8086:<id>), MAC 52:54:00:12:34:56, MSI` and `link up, 1000 Mbit/s full
duplex`; ioreg AnathemaGbE/en0 IOLinkSpeed 1e9; `en0` active 1000baseT full; `ipconfig getifaddr en0` = 10.0.2.15;
`ping -c 5 10.0.2.2` 5/5; curl 32 MiB download sha256 match; 24 MiB `curl --data-binary` upload with server-side
sha256 match; `ifconfig en0 down/up` x3 (link back each time, driver logs a new link up) and traffic again; `reboot`,
driver attaches again, traffic again (download + upload sha256 match). No panic.

| model | IOModel | download | upload |
|---|---|---|---|
| default 0x15bb (Cannon Point), me=on | I219-LM | 64-165 MB/s (510-1300 Mbit/s) | 17.6-18.7 MB/s (~145 Mbit/s) |
| device-id=0x156f (Sunrise Point) | I219-LM | 92-111 MB/s | 18.4 MB/s |
| device-id=0x153a (Lynx Point I217-LM, flash in BAR1) | I217-LM | 70-156 MB/s | 17.9-18.5 MB/s |
| 0x15bb me=off,ulp=on (LANPHYPC path; trace: 5 LANPHYPC power cycles, 0 MDIC errors, MAC read from flash) | I219-LM | 78-131 MB/s | 17.1-18.5 MB/s |
| 0x15bb ulp=on, me=on (ME path; trace: PHY ULP exit by the ME on each boot) | I219-LM | sha ok | sha ok |

Upload is slow because AnathemaGbE copies every frame and has no TX checksum offload/TSO (known gap, not the model).
