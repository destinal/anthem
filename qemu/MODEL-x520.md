# QEMU model: Intel 82599 / X520 10 gigabit Ethernet (`-device x550,device-id=0x10fb` or `-device x520`)

Patch: `0021-hw-net-x520.patch` (`git -C qemu-src diff anthem-base`, i.e. on top of the X550 agent's 0012). It
extends `hw/net/x550.c` (no fork; the X550/X540 keep their behaviour) plus `hw/net/Kconfig` (`X550_PCI_EXPRESS`
now selects `BITBANG_I2C` and `SMBUS_EEPROM`) and one trace event (`x550_sfp_link`). QEMU checkpatch: 0 errors
(11 "over 80 columns" warnings, like the rest of the file).

## Use

| device-id | Part | What sits behind the MAC | Linux PHY/SFP type |
|---|---|---|---|
| `0x10fb` | 82599ES SFP+ (X520-DA2/SR2) | SFP+ cage | sfp_intel (optic) / sfp_passive_unknown (DA) |
| `0x1557` | 82599EN SFP+ (X520-DA1) | SFP+ cage | same |
| `0x154d` | 82599 SFP+ (SF2) | SFP+ cage | same |
| `0x151c` | 82599 T3 LOM (X520-T2) | external TN1010 PHY, MDIO 0 | tn |
| `0x10fc` | 82599 XAUI LOM | external 10GBASE-T PHY of a type neither driver lists (Aquantia OUI) | cu_unknown |

Properties added: `sfp=sr|da|none` (SFP+ parts; default `sr`): `sr` a dual-rate 10GBASE-SR/1000BASE-SX optic with
Intel's OUI (as Intel-branded optics have; Linux refuses other optics on the 82599 unless the NVM allows any),
`da` a 3 m passive direct-attach cable with QEMU's OUI (any DA vendor is accepted), `none` an empty cage. On SFP+
parts `speed` is the link partner's rate: `speed=1000` makes 10G fail so the drivers' multispeed-fiber logic falls
back to 1G with the optic (a DA cable then gets no link). An unknown device-id is now refused at realize.

Type `x520` = `x550` with device-id 0x10fb by default (a `-global x550.*` also applies to it, as it is a subtype).
Anthem today: `nic=x550` plus `anthem set ID qemu_args="-global x550.device-id=0x10fb [-global x550.sfp=da]"`.

## Modelled (82599 only; X550/X540 paths unchanged)

- MAC type from the device ID: 128-entry 4-bit RETA (as the X540), RXPBSIZE0 512 KB, no NBASE-T, no host interface.
- **NVM**: EERD as on the X540, plus what the 82599 code reads: a firmware module (FW_PTR 0x0f; LESM pointer
  0xffff; pass-through patch version 6 so `ixgbe_verify_fw_version_82599` is happy, no "pre-production adapter"),
  and the SFP+ PHY init list (word 0x2b) with entries for DA and SR/LR on both cores, each pointing at an empty
  CORECTL sequence. Legacy PBA = device ID ("10FB01-000"). Checksum as before (pointer sections 0x03-0x0e unused).
- **SPI EEPROM through EEC** (SK/CS/DI/DO, REQ granted at once, ADDR_SIZE = 16-bit): READ (0x03) streams NVM
  bytes, RDSR (0x05) is never busy. OpenBSD's shared code reads word 0 this way before it has looked at EEC.PRES
  (its EEPROM type is still unknown on the first read), so without it OpenBSD/AnathemaIX said "EEPROM checksum
  is not valid". Linux never uses it.
- **SFP+ cage**: I2CCTL (0x28) SCL/SDA bit-banging fed to QEMU's `bitbang_i2c` on a child I2C bus, with two
  `smbus-eeprom` devices: SFF-8472 serial ID at 0xA0 (identifier, connector, 10G/1G compliance, cable technology,
  nominal rate, vendor name/OUI/part/rev, wavelength or DA compliance, options, serial "QEMUxxxxxx", date, CC_BASE
  and CC_EXT checksums) and diagnostics at 0xA2 (temperature, Vcc, bias, TX/RX power). No clock stretching
  (CLK_IN follows CLK_OUT); DATA_IN is the wired-AND of the master and the module. Empty cage: nothing ACKs.
- **ESDP**: pins configured as inputs read the board: SDP2 = module present (Linux and OpenBSD check it before they
  trust LINKS, the "crosstalk fix"), SDP1 = signal. SDP3 is an output at reset (TX_DISABLE): setting it turns the
  optic's laser off (link down), clearing it retrains. Other pins are plain storage.
- **Link (SFP+)**: AUTOC (0x42a0) / AUTOC2 (0x42a8) reset to what an SFP+ NVM loads (LMS 10G serial, 1G PMA SFI,
  10G serial PMA SFI). A change of AUTOC.LMS or AN_RESTART retrains: link down, then 30 ms later up at 10G (LMS 3)
  or 1G (LMS 0/2, optic only), if the module and the partner (`speed`) can; LSC on every change. ANLP1 (0x42b0)
  reports an AN state other than 0, which `ixgbe_reset_pipeline_82599` waits for. CTRL.LNK_RST, CTRL.RST and QEMU's
  `set_link` retrain too. LINKS as on the X540.
- **External PHYs**: the X550 model's clause-45 PHY with another ID and abilities: TN1010 (0x00a19410; 10G and 1G
  only; 1G advertised in AN register 0x17 bit 14; link and 1G/10G in vendor-1 register 1 bits 3/4; firmware
  revision at vendor-1 0x0b) and the XAUI LOM's PHY (0x03a1b4a2, 10G/1G/100M, the AQ-style 0xc400 1G
  advertisement), which both drivers take as "cu_unknown" copper. SFP+ parts have no MDIO PHY (all addresses read
  0xffff), as on the real card.

## Not modelled

SFP+ hot plug and the SDP1/SDP2 GPI interrupts (no module change at run time), soft rate select (SFF-8472 byte
110; the 82599 uses the RS0 pin on SDP5, which is accepted and ignored), module diagnostics thresholds and alarms,
QSFP (0x1558), backplane KX/KX4/KR links and their autonegotiation (0x10f7/0x10f8/0x1517 etc. are refused), the
82599's 1G PCS autonegotiation registers (flow-control resolution at 1G), the analog core (CORECTL writes are
stored), LESM, NVM writes, SR-IOV, flow director, DCB, FCoE and everything else listed in MODEL-x550.md.

## Linux test (phase 1)

Guest: `guest/` (the X550 agent's, with `DEV=` for the device type; `run-linux-test.sh` takes a `vmslot.sh` slot).
Shared kernel Linux 7.3.8 with ixgbe built in, `-M q35 -accel kvm -smp 2 -m 384`, `-netdev user`. Every run: probe,
carrier, link speed, DHCP 10.0.2.15, ping 10.0.2.2, 32 MiB download and 24 MiB upload (sha256), MSI-X interrupt
count, /sys statistics, 3x `ip link set down/up`, the transfers again; no QEMU warnings (stderr empty).

Final binary (`work/linux-final/`), command `deliver/guest/run-linux-test.sh PROPS` with `DEV`/`APPEND` as shown:

| Variant | Probe line | Result | Down / up Mbit/s |
|---|---|---|---|
| `DEV=x520` (10fb, SR optic) | MAC: 2, PHY: 20 (sfp_intel), SFP+: 5 (srlr_core0), PBA 10FB01-000; "detected SFP+: 5"; Link Up 10 Gbps | 0 failures, MSI-X 2894 irqs | 3835/3835, 1258/1184 |
| `DEV=x520 ,sfp=da` | PHY: 14 (sfp_passive_unknown), SFP+: 3 (da_cu_core0); 10 Gbps | 0 failures | 2237/3835, 1184/1258 |
| `DEV=x520 ,speed=1000`, `APPEND=speed=1000` | SFP+: 5; multispeed fiber falls back: Link Up 1 Gbps | 0 failures | 3835/3355, 1258/1438 |
| `,device-id=0x1557` | PHY: 20, SFP+: 5, 155701-000; 10 Gbps | 0 failures | 3355/3355, 1342/1119 |
| `,device-id=0x154d` | PHY: 20, SFP+: 5, 154D01-000; 10 Gbps | 0 failures | 2983/2983, 1184/1007 |
| `,device-id=0x154d,sfp=da` (earlier build) | PHY: 14, SFP+: 3; 10 Gbps | 0 failures | 3835/2684, 1119/1184 |
| `,device-id=0x151c` | MAC: 2, PHY: 2 (tn), 151C01-000; 10 Gbps | 0 failures | 3355/3355, 1184/1258 |
| `,device-id=0x151c,speed=1000` (earlier build) | PHY: 2; Link Up 1 Gbps (TN vendor status 1G) | 0 failures | 2237/516, 1184/366 |
| `,device-id=0x10fc` | MAC: 2, PHY: 9 (cu_unknown), 10FC01-000; 10 Gbps | 0 failures | 3355/2440, 915/1007 |
| `DEV=x520`, `APPEND=pci=nomsi` | traffic on IO-APIC 22 | only the script's MSI check fails (by design, as for the X550) | 1413/1413, 805/1258 |
| `DEV=x520 ,sfp=none` (earlier build) | MAC: 2, PHY: 1 (none), no SFP+ field; driver loads | no carrier, as expected for an empty cage | - |
| X550 default (regression) | MAC: 4, PHY: 0, 156301-000 (identical to the X550 agent's own binary) | 0 failures | 3355/2440, 1119/915 |
| X540 `,device-id=0x1528` (regression) | MAC: 3 | 0 failures | 2684/3355, 1119/1060 |
| X550 `,speed=1000` (regression, earlier build) | 1 Gbps | 0 failures | - |

Throughput moves 2-4x run to run on this shared host (load average 14-18): the X550 agent's binary and mine gave
the same numbers side by side (526-671 down at that moment).

## macOS test (phase 2)

AnathemaIX (with the 82599 paths, `agent/net-x520` 9eea999) in an Anthem headless machine (`nic=x550 memory=3G
cpus=2`, stick with `M27_NET_IX=1`), `deliver/macos/run-variant.sh NAME "QEMU_ARGS" [--reboot]` (restarts the
machine through a vmslot slot, then the X550 agent's `macos-test.sh`: attach, en0 link, DHCP, ping, 32 MiB down /
24 MiB up sha256, 400 MB nc upload, 3x `ifconfig en0 down/up`, traffic again, optional reboot and traffic again).

| Variant (`qemu_args`) | Driver log / media | Result | Down / up Mbit/s (nc) |
|---|---|---|---|
| `-global x550.device-id=0x10fb` (SR), with reboot | "82599ES SFP+ (X520) (8086:10fb rev 1) ... MSI-X (queue and link vectors)", `10Gbase-SR` | 0 failures | 211/1225/1290, 138/148/148 (373) |
| `... -global x550.sfp=da` | "SFP+ module: sfp type 3, phy type 14, single rate", `10GBase-CR1` | 0 failures | 508/226, 101/35 (258) |
| `... -global x550.speed=1000` | "sfp type 5, phy type 20, dual rate 10G/1G", link up 1000, `1000baseSX` | 0 failures | 307/588, 92/111 (305) |
| `-global x550.device-id=0x1557` | "82599EN SFP+ (X520)", `10Gbase-SR` | 0 failures | 184/157, 122/116 (305) |
| `-global x550.device-id=0x154d -global x550.sfp=da` | "82599 SFP+", `10GBase-CR1` | 0 failures | 538/440, 121/129 (197) |
| `-global x550.device-id=0x151c`, with reboot | "82599 10GBASE-T (X520-T) ... PHY id 00a19410", `10Gbase-T` | 0 failures | 1173/1252/1055, 127/148/144 (210) |
| `-global x550.device-id=0x10fc` | "82599 XAUI ... PHY id 03a1b4a0", `10Gbase-T` | 0 failures | 405/1016, 147/148 (224) |
| X550 default (regression) | "X550-T2 (8086:1563)", `10Gbase-T` | 0 failures | 1259/1188, 132/149 (258) |
| X540 `-global x550.device-id=0x1528` (regression) | "X540-T2", `10Gbase-T` | 0 failures | 601/1451, 132/148 (258) |
| `... -global x550.sfp=none` | "SFP+ cage: no supported module (sfp type 65534)"; attaches, en0 without link | no link (expected), no panic | - |

No panic in any run. One reboot of the first 10fb run ended in OVMF's boot manager menu instead of booting the stick
(the guest had shut down cleanly: "AnathemaIX: link down", "MACH Reboot"); a fresh start and the two later reboots
(10fb, 151c) came back normally. Not investigated further; it happened before the driver ran, in the firmware.
Uploads stay at 100-150 Mbit/s: the shared slirp/macOS TCP issue in QUEUE.md, not this card.

## Apple's DriverKit ixgbe (black box, coordinator's request)

`com.apple.DriverKit-AppleEthernetIXGBE.dext` (27.3) matches any Intel class-0x0200 PCI device with no
IOProbeScore, so AnathemaIX (1000) wins wherever both are present. Tried on its own: machine `dk` with `nic=e1000e`
(stick without AnathemaIX) plus `-netdev user,id=n1 -device x520,netdev=n1`. Result: **no dext runs on Anathema**.
kernelmanagerd walks the 22 dexts in /System/Library/DriverExtensions at boot and refuses each one it logs (60
"unable to load extension" lines in the first 20 minutes, IXGBE, E1000 and IXL among them): "Volume at path ... is
not protected", `openat_authenticated_np() failed ... (errno 80)`, then "Authenticating extension failed: Bad code
signature". Apple ships the dext arm64/arm64e only; on the Anathema disk it is m27aot's x86_64 build with
an ad-hoc signature (`codesign -dv`: flags=0x2(adhoc)), on an unsealed system volume. The x520's IOPCIDevice stays
"matched" with no child, no IOUserServer exists. Making DriverKit load ad-hoc dexts would relax a code-signing
check: a human decision, not attempted.
