# QEMU model: Intel 82579LM/V, 82577LM/LC, 82578DM/DC (PCH LAN before Lynx Point), `-device i219,device-id=...`

Patch: `0013-hw-net-i82579.patch` (on top of Anthem's 0003, against tag `anthem-base`): `hw/net/i219.c` and one
trace-events text. Not a fork: the I219 agent's model gains two generations, selected by `device-id` the way 0x153a
already selected Lynx Point. Every I219/I217 configuration is unchanged (Linux matrix below).

| device-id | part | generation (Linux mac type) | PHY (ID, Linux type) |
|---|---|---|---|
| 0x1502 / 0x1503 | 82579LM / 82579V | PCH2, Cougar/Panther Point (10 pch2lan) | 82579 "Lewisville", 0x01540090 (11) |
| 0x10ea / 0x10eb | 82577LM / 82577LC | PCH, Ibex Peak (9 pchlan) | 82577, 0x01540052 = rev 2 (10) |
| 0x10ef / 0x10f0 | 82578DM / 82578DC | PCH, Ibex Peak (9 pchlan) | 82578, 0x004dd041 = rev 1 (9) |

Use in Anthem (no `nic=` name yet): `nic=i219` plus `anthem set t qemu_args="-global i219.device-id=0x1502"`.

## What differs from the I219 configurations

- **Flash**: GbE flash registers in BAR1 with 16-bit HSFSTS/HSFCTL and GFPREG (sectors 0-1, two 4 KiB banks), and
  the I/O BAR2, as on Lynx Point. NVM word 0x19 bit 6 set: before LPT, Linux checks that bit (NVM_FUTURE_INIT_WORD1)
  instead of word 3 bit 0, and tries to rewrite the flash when it is clear.
- **No ULP**: `ulp=on` is refused at realize for these IDs; ULP_CONFIG1 (page 779) is a plain register; H2ME is
  plain (no ME ULP handshake). CTRL_EXT.LPCD is not set after a LANPHYPC power cycle (it does not exist before LPT;
  Linux and em(4) wait 50 ms instead). The MAC has no FORCE_SMBUS and the PHY no CV_SMB_CTRL.
- **`smbus=on`** (new, these IDs only, with `me=off`): starts with the MAC-PHY interconnect left in SMBus mode, as
  after Sx: MDIO answers READY|ERROR, no link, until a LANPHYPC power cycle. With an ME, firmware restores PCIe mode
  itself, so `smbus=on,me=on` is refused rather than silently ignored.
- **82577/82579 PHY**: register compatible with the I217's for what drivers use: EMI address/data at MDIO address 2
  registers 16/17 (Linux's MSE threshold, LPI timer, RX config; em's Hanksville init), HV_M_STATUS / status 2 in
  register 26 (link, AN complete, 1000 Mb/s), MDIO slow mode (HV_KMRN_MODE_CTRL, page 769 register 16) stored.
- **82578 PHY**: Marvell-style registers at MDIO address 2: 17 = PSSR / BM_CS_STATUS computed from the link (link,
  resolved, 1000 Mb/s, full duplex; cable length index 0), 16 PSCR, 20 extended control, 29/30 debug port stored.
  Pages 768+ at address 1 (OEM bits, port control, K1/PM) and page 800 (wake-up) as for the other PHYs.
- Migration: one new PHY field; the vmstate version goes to 2 (minimum 2). Migration not tested.

## Not modelled (beyond the I219 model's list)

The 82578's MDIO lock-up after IEEE power down (em writes debug register 0x43 first), MDIO "fast mode" failing
before slow mode is set, the PCIm2PCI arbiter (FWSM bit 24 never set, so Linux's 82579+ME waits pass at once),
jumbo-frame PHY/MAC workarounds (stored, no effect), half-duplex preamble handling, K1 effects, EEE.

## Linux results (e1000e, shared 7.3.8 bzImage)

Guest: `linux-guest/` (the I219 agent's, my paths, port 18579, `-m 384`). Command: `python3 linux-guest/server.py
work/srv 18579 &` then `linux-guest/run.sh ",device-id=0x1502"` through a VM slot (`work/lt.sh`), `DBG=1` for the
traced runs. Every run: probe `MAC: <type>, PHY: <type>`, MSI (PCI-MSI eth0 counted), `NIC Link is Up 1000 Mbps Full
Duplex`, DHCP 10.0.2.15, ping 10.0.2.2 5/5 twice, 32 MiB download sha256 match twice, 24 MiB upload with server-side
sha256 match, `ip link set down/up` x3 with link back each time, rx/tx_errors 0, no QEMU warning (`-d
guest_errors,unimp`). The host had a load average of 22-28 on 20 threads during these runs: the throughput numbers
scatter (31-2065 Mbit/s for the same configuration) and say little about the model.

| options | MAC, PHY | download Mbit/s | upload Mbit/s | MSI ints |
|---|---|---|---|---|
| device-id=0x1502 | 10, 11 | 516 / 463 | 530 | 1764 |
| device-id=0x1502,me=off | 10, 11 | 1220 / 790 | 839 | 2417 |
| device-id=0x1502,me=off,smbus=on (trace: 3 MDIC errors, LANPHYPC off/on, then PHY found) | 10, 11 | 1167 / 1579 | 805 | 2157 |
| device-id=0x1503 | 10, 11 | 1167 / 2065 | 746 | 2519 |
| device-id=0x10ea | 9, 10 | 1119 / 1491 | 1007 | 2074 |
| device-id=0x10ea,me=off,smbus=on (LANPHYPC off/on; Linux toggles first on pchlan, no MDIC error) | 9, 10 | 1917 / 1917 | 839 | 1981 |
| device-id=0x10eb | 9, 10 | 2065 / 1167 | 1184 | 2150 |
| device-id=0x10ef | 9, 9 | 706 / 340 | 839 | 1848 |
| device-id=0x10f0 | 9, 9 | 706 / 1278 | 411 | 1848 |
| device-id=0x10ef,me=off,smbus=on (LANPHYPC off/on) | 9, 9 | 1790 / 866 | 839 | 1753 |

I219 regression (same build, same guest): all pass the same list.

| options | MAC, PHY | download | upload |
|---|---|---|---|
| (default 0x15bb) | 13, 12 | 790 / 584 | 746 |
| me=off | 13, 12 | 726 / 994 | 575 |
| ulp=on | 13, 12 | 1167 / 1413 | 875 |
| me=off,ulp=on | 13, 12 | 1074 / 1119 | 1007 |
| device-id=0x156f,x-flush-required=on | 12, 12 | 32 / 1342 | 37 |
| device-id=0x153a | 11, 12 | 584 / 349 | 875 |
| device-id=0x153a,me=off | 11, 12 | 767 / 839 | 320 |

Refused at realize, as intended: `device-id=0x1502,ulp=on`, `device-id=0x1502,smbus=on` (me=on), `smbus=on,me=off`
on the default I219.

## macOS results (AnathemaGbE on agent/net-i82579, 6a1c2a3; Anthem headless machine)

Machine: `anthem create t disk=.../anthem-headless.target.qcow2 stick=.../anthem-headless.stick.img kind=headless
disk_writes=discard nic=i219 memory=3G cpus=2`, `anthem stick t build` (M27_NET=1 through nic=i219, 94 s), the
variant through `anthem set t qemu_args="-global i219.device-id=0x1502 ..."`. Guest test: `mactest.sh` pushed with
`anthem adb` (ping 5, curl 32 MiB download with sha256 check, 24 MiB `curl --data-binary` upload with server-side
sha256, `ifconfig en0 down/up` x3 waiting for `status: active` and the address, then ping, download and upload again).
Every row: driver log `AnathemaGbE: <model> (8086:<id>), MAC 52:54:00:12:34:56, MSI` and `link up, 1000 Mbit/s full
duplex` (once per down/up), ioreg IOModel right and IOLinkSpeed 1e9, en0 `1000baseT <full-duplex>` `status: active`,
`ipconfig getifaddr en0` 10.0.2.15, ping 5/5 twice, 4/4 sha256 matches, 3/3 down/up with link back, no panic.
Throughput in Mbit/s (first / second pass; same host load as above, so they scatter).

| variant | IOModel | download | upload | reboot (`anthem adb t reboot`, wait, full test again) |
|---|---|---|---|---|
| device-id=0x1502 | 82579LM | 386 / 737 | 112 / 139 | yes: attach again, 4/4 sha ok, 3/3 down/up |
| 0x1502, me=off, smbus=on (trace: 1 MDIC error on the PHY ID, LANPHYPC 0 then 1, then found) | 82579LM | 667 / 640 | 140 / 112 | - |
| device-id=0x1503 | 82579V | 606 / 877 | 145 / 136 | - |
| device-id=0x10ea | 82577LM | 635 / 622 | 99 / 132 | yes: attach again, 4/4 sha ok, 3/3 down/up |
| 0x10eb, me=off, smbus=on (same trace pattern) | 82577LC | 470 / 638 | 123 / 81 | - |
| device-id=0x10ef | 82578DM | 460 / 275 | 124 / 115 | yes: attach again, 4/4 sha ok, 3/3 down/up |
| 0x10f0, me=off, smbus=on (same trace pattern) | 82578DC | 312 / 385 | 130 / 92 | - |
| regression: default 0x15bb | I219-LM | 488 / 576 | 127 / 125 | - |
| regression: device-id=0x153a | I217-LM | 978 / 507 | 139 / 136 | - |

`netstat -I en0` shows Ipkts 0 (Opkts count): the known IONetworkingFamily-on-27 issue the shared-issues agent owns;
uploads ~100-150 Mbit/s: the known macOS-over-slirp limit (also with Apple's VirtIO driver).

Diskless harness (`tools/m27/kext/AnathemaGbE/tests/run.py`, QEMU = this build, through a VM slot): 15/15 PASS -
e1000, e1000e, the six I219/I217 configurations, and 0x1502, 0x1502 me=off smbus=on, 0x1503, 0x10ea, 0x10eb me=off
smbus=on, 0x10ef, 0x10f0 me=off smbus=on (each: MAC from the GbE flash, PHY type from its ID, MDIO slow mode set by
the workarounds, INTx filter, link, 260 ARP replies with both rings wrapped).
