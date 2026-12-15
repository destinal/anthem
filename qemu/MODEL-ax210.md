# The AX210 generation in the Intel Wi-Fi model: AX210, AX211 (iwl-ax210, iwl-ax211, iwl-ax211-ma)

Commits `a6c01a6` and `180f327` of [destinal/anthem-qemu](https://github.com/destinal/anthem-qemu/tree/anthem/v11.1.4)
(its pull request #2): the AX200 model (`hw/net/iwl-ax200.c`, with the AX201's variant table) plus the newer host
interface in `hw/net/iwl-gen3.h` and `hw/net/iwl-gen3.c.inc` (included by `iwl-ax200.c`). The simulated access points,
the scan, the keys and the data path are the AX200's ([MODEL.md](MODEL.md)). GPL-2.0-or-later; written from what Linux
7.3.8's iwlwifi and OpenBSD's iwx(4) read and write; no driver text copied.

| type | PCI id | CSR_HW_REV | CSR_HW_RF_ID | firmware Linux 7.3.8 loads | firmware Anathema's drivers load |
|---|---|---|---|---|---|
| `iwl-ax210` | 8086:2725 | 0x420 (Ty) | 0x10d000 (GF) | ty-a0-gf-a0-89 + ty-a0-gf-a0.pnvm | ty-a0-gf-a0-77 + PNVM |
| `iwl-ax211` | 8086:51f0 | 0x370 (So) | 0x10d000 (GF) | so-a0-gf-a0-89 + PNVM | so-a0-gf-a0-77 + PNVM |
| `iwl-ax211` with `rf-id=0x10a100` | any So id | 0x370 | HR2 | so-a0-hr-b0-89 (the 12th-generation AX201) | so-a0-hr-b0-77 |
| `iwl-ax211-ma` | 8086:7e40 | 0x441 (Ma, B step) | 0x10d000 (GF) | ma-b0-gf-a0-89 + PNVM | ma-b0-gf-a0-89 + PNVM |

Properties as on the AX201 ([MODEL-ax201.md](MODEL-ax201.md)): `device-id` (other So ids: 51f1, 54f0, 7a70, 7af0,
7f70), `subsystem-id`, `hw-rev`, `rf-id`, `antennas`, the error tables; plus `sku-id` (word 0 of ALIVE's SKU id; 0:
none, and the driver then loads no PNVM), `fw-file=` and `pnvm-file=` (compare what the driver hands over with these
files) and `otp-blank` (below). The AX200's options (`roam-ap`, `ap5`, `hidden-ap`, `lar`, `eapol-delay`) and run-time
aids (`aps-off`, `fw-crash`, `gtk-rekey`, `ptk-rekey`, `tx-hold`) work as before; new at run time: `fw-hang`, `fh-err`,
`rf-kill`, `ct-kill`, `ap-switch` and `rx-split` (`qom-set`).

## Use with Anthem

Anthem's `wifi` setting knows `ax200` and `ax201` only. For these cards, put the device on QEMU's line with the
machine's `qemu_args` (and `network` as it suits):

    anthem set M "qemu_args=-netdev user,id=wan -device iwl-ax210,netdev=wan"

Add `-d guest_errors` (and `-D FILE`) to see what the model holds against a driver; without it the complaints are
dropped. The firmware is Intel's from linux-firmware, which the guest's driver loads; nothing of it is in this
repository.

## What is modelled beyond the AX200

- **Boot.** CSR_CTXT_INFO_ADDR, CSR_IML_DATA_ADDR/SIZE, the auto-function-boot bit, then UREG_CPU_INIT_RUN at the UMAC
  peripheral offset (+0x300000): the context information and the peripheral scratch are read, and the firmware starts
  only with sections in the scratch and an image loader (IML) given. The IML-done cause (bit 1) and ALIVE follow.
  ALIVE v6 carries the SKU id.
- **PNVM.** The doorbell UREG_DOORBELL_TO_ISR6 bit 20 reads the scratch's PNVM address and size, logs them, and
  answers PNVM_INIT_COMPLETE. With `pnvm-file=` the bytes are compared with that file's section for the card's SKU, in
  the form the firmware wants (one block, or pieces for the Ma image).
- **The images.** With `fw-file=` every section the scratch lists, and the IML, are compared with the file; a wrong,
  missing or misplaced one is named and the firmware does not start. The scratch's control flags and the index arrays
  are checked too.
- **Stop handshake.** UREG_DOORBELL_TO_ISR6 bits 0-1 answer with the reset-done cause (bit 2).
- **Receive.** 16-byte transfer descriptors, 32-byte completion descriptors, a 16-bit closed count; REPLY_RX_MPDU with
  the 64-byte v3 descriptor. One packet per buffer, and behind it stale bytes as on a card: here a forged
  deauthentication, which a driver that reads on obeys. `rx-split` (run time) sends one packet over two buffers.
- **A blank OTP.** `otp-blank=on`: CSR_HW_RF_ID has no radio type; it has to come from the radio's own id (SD_REG_VER).
- **Transmit.** TX_CMD v10; write pointers may run to 16 bits.
- **Firmware -83 and later.** SYSTEM_STATISTICS_CMD (operational v3, part 1 v4, end notification). MAC_CONFIG,
  LINK_CONFIG, STA_CONFIG and STA_REMOVE go through the same context checks as the older commands: what must exist
  first, receive antennas, rates, slot, protection, DTIM, EDCA.
- **Byte counts and write pointers.** Every data frame's byte-count entry must be the frame's length in bytes with the
  TFD's chunks less one in bits 14-15, or the frame fails and is not sent; a write pointer more than a ring ahead
  modulo 65536 is ignored. Proof that the check runs: with the model made to want the older layout, Linux's frames are
  refused and it never connects.
- **Checks of bring-up and reset timing, receive antennas, context order, rates, scan limits and interrupt causes**
  (`180f327`), each written to the log with `-d guest_errors`.
- **Access points that behave more like real ones** (shared with every Wi-Fi model): repeated frames and handshake
  messages (`ap-retry-every`, `ap-lose-answers`), long beacons, no low rates (`ap-no-low-rates`), channel switches,
  802.11g protection, group key counters above 0xffff.

## Not modelled

6 GHz (the simulated access points are on 2.4 and 5 GHz only), the PNVM's effect on the regulatory domain, and
everything listed for the AX200 in [MODEL.md](MODEL.md). HW_REV and the RF ids are the values these cards are known
to report, not read from a card here.

## Linux results (shared kernel 7.3.8, iwlwifi/iwlmvm built in)

The test guest (an initramfs with `wpa_supplicant`, the guest's `init`, a `run.sh` that boots it and a `matrix.sh`
that runs every card) is not in this repository. Each run: firmware and PNVM loaded, a scan that finds both access
points, an open join with DHCP and ping, a WPA2 join with DHCP and ping, a 20 MB download (checksum compared in the
guest) and a 20 MB upload (checksum compared at the host), `ip link` down and up three times, WPA2 again with DHCP and
ping. Then a 120 MB upload, 109298 frames on one queue, so that the 16-bit write pointer wraps.

- Cards (`matrix.sh`): 2725; 51f0, 51f1, 54f0, 7a70, 7af0, 7f70; 54f0 with `rf-id=0x10a100`; 7e40 (Ma); the AX200;
  the AX201 (02f0). Every checksum matched, no kernel warning and no complaint from the model in any of them. 20 MB
  uploads ran at 180 to 260 Mbit/s at the host.
- Second round, 2026-12-15, with all of the checks above in the model: Linux on 2725, 51f0, 7af0, 7f70, 51f1, 54f0,
  7a70, 54f0 with the HR radio, 7e40, the AX200 and the AX201, and 2725 and 7e40 with the access point options
  (`ap-no-low-rates` and the others at once). All checksums matched, no complaint.
- On the branch of pull request #2 as merged: iwlwifi on the AX200, AX201, AX210, AX211 and AX211 on Meteor Lake:
  open and WPA2 networks, three joins each, DHCP, ping, 20 MB down, 20 and 120 MB up. Every checksum matched, no
  kernel warning, no complaint. On the branch of #4 the same cards again: joins, DHCP, ping and
  transfers with matching checksums, no kernel warning, no complaint.

So Linux's own driver works on the AX210, the AX211 under six of its ids (also with the HR radio) and the AX211 on
Meteor Lake. The id 2729 was run under macOS only.

## macOS 27.3 results (Anathema's drivers, headless Anthem machine, 3 GB, 2 CPUs)

The test scripts are not in this repository. Anthem's `wifi=ax200` names the AX200, so a wrapper given as
`ANTHEM_QEMU` put the model under test in its place and added `-d guest_errors`. Each boot: join, DHCP, 5 pings,
20 MiB down, 20 and 120 MiB up, checksums compared.

| card | AnxWiFi80211 (native Wi-Fi interface) | AnathemaWiFi (Ethernet-style) |
|---|---|---|
| 2725 AX210 | open; WPA2 + reboot | open; WPA2 + reboot; crash, rekeys, off/on, switch of network |
| 51f0 AX211 | WPA2 | WPA2 |
| 7e40 AX211 (Ma) | WPA2 + reboot | WPA2; crash, rekeys, off/on, switch of network |
| 54f0 + HR (AX201) | WPA2 | WPA2 |
| 51f1 54f0 7a70 7af0 7f70 2729 | not run | WPA2, one boot each |
| 2723 AX200 | WPA2 + reboot (twice), open, WPA2: 4 of 5 boots | WPA2; crash, rekeys, off/on, switch of network |
| 02f0 AX201 | not run | WPA2 |

All passed, checksums matched, no model complaint, with one exception: the first native AX200 boot of that matrix
panicked before any join (`wait_while_equals32 ... timeout`, a kernel lock spin of about 0.1 s in
`com.apple.geod`, no driver frame in the backtrace, host load 9 to 11). Four more native AX200 boots on the same stick
and QEMU passed. Read as a vCPU held up by a busy host, not proven.

What the stricter model found in Anathema's drivers, each fixed since (driver before, driver after; 2725 unless named):

| what the model holds the driver to | driver before | driver now |
|---|---|---|
| MSI offered next to MSI-X | 101620 complaints in a boot, ping 31 to 100 ms, 0.6 MB/s | none, normal speed |
| one packet per receive buffer (2725, 7e40) | kicked 1249 and 1272 times in a boot by stale bytes, no address | never |
| receive antennas, RLC_CONFIG (2725, 7e40) | authentication times out: nothing is received | joins |
| 5 ms after a reset (2725, 7e40) | writes lost, "MAC clock not ready" at the second start | none lost |
| EDCA for FIFOs 1 to 4 | FIFOs 0xf | 0x1e |
| response rates, slot, DTIM | one complaint each per join | none |
| radio type missing in the OTP (51f0, `otp-blank`) | "cannot pick a firmware" | joins |
| access point without low rates and the other options at once (2725, 7e40) | frames at 1 Mb/s, no join | joins, both bands |
| scan while associated | 22.5 % of pings lost | none |
| channel switch 11 to 6 | 7 s without the network | followed at once |
| `fh-err`, `fw-hang`, TX stuck, radio switch | down for good from the first one on | back after 0 to 6 s |
| `ap-retry-every=3`, open network | 66 duplicates in 200 pings | none |

The macOS runs were made on the same model code before it was moved onto the fork's base (`6a305d8`), not repeated
after.

## Not covered

6 GHz, System Settings joins (the native driver was joined through its `anx80211_testjoin` hook), any real card.

**Real cards may differ.** The model is written from what Linux and OpenBSD do with these cards, not from a card. A
driver that passes here has met the model's idea of the hardware and Intel's firmware, nothing more.
