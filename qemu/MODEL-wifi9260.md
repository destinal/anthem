# The Intel Wireless-AC 9000 model: 9260, 9560, 9462, 9461 (`iwl-9260`, `iwl-9560`)

Commit `4b625fb` of [destinal/anthem-qemu](https://github.com/destinal/anthem-qemu/tree/anthem/v11.1.4) (its pull
request #4): `hw/net/iwl-9000.c` and `iwl-9000.h`. It shares the access points (`anx_wifi_ap.c`) and some structures
(`iwl-ax200.h`) with the AX200 model; `iwl-ax200.c` is not touched. GPL-2.0-or-later, written from what Linux 7.3.8's
iwlwifi and OpenBSD's iwm(4) read and write; no driver code was taken. Intel's firmware is not run: the model takes
the image the driver downloads and answers as the firmware does.

| type | PCI id / subsystem | CSR_HW_REV | CSR_HW_RF_ID | firmware the drivers load |
|------|------|------|------|------|
| `iwl-9260` | 8086:2526 / 0014 | 0x321 (TH, B step) | 0x00105110 (JF2) | iwlwifi-9260-th-b0-jf-b0-46 |
| `iwl-9560` | 8086:9df0 / 0034 | 0x312 (PU, C step) | 0x00105110 (JF2) | iwlwifi-9000-pu-b0-jf-b0-46 |
| `iwl-9560,rf-id=0x108110,subsystem-id=0xa4` | 8086:9df0 / 00a4 | 0x312 | 0x00108110 (JF1) | iwlwifi-9000-pu-b0-jf-b0-46 |
| `iwl-9560,rf-id=0x108110,subsystem-id=0x60` | 8086:9df0 / 0060 | 0x312 | 0x00108110 (JF1) | iwlwifi-9000-pu-b0-jf-b0-46 |

The 9462 and the 9461 are the one-antenna JF1 radio (`rf-id=0x108110`; the model then reports antenna A only).
Linux 7.3.8 tells them apart by bits 4-7 of the subsystem id: 0xA is a 9462, anything else a 9461; bit 9 set
("bandwidth limited") drops "160MHz" from the name. `0xa4` and `0x60` are what the runs below used; which subsystem
ids real modules carry was not checked here.

`device-id=` for 271b, 271c (9260 type), 30dc, 31dc, a370 (9560 type). Other properties: `subsystem-id`, `rf-id`,
`lmac-err-table`, `umac-err-table`, `debug`, `lar`, `ap5`, `hidden-ap`, `roam-ap`, `eapol-delay`, `ap-qos-always`
(QoS data to a client that did not ask, for the padding in it), and the access points' own options (`ap-no-low-rates`,
`ap-long-beacon`, `ap-wmm`, `ap-protection`, `ap-echo`, `ap-lose-answers`, `ap-retry-every`, in `anx_wifi_ap.h`).
At run time (`qom-set`): `aps-off`, `max-rate` (in 100 kbit/s: nothing above it is acknowledged), `loss` (that
percentage of all attempts is lost), `fw-crash`, `fw-hang` (silence), `fh-err` (DMA error), `ct-kill`, `rf-kill`,
`tx-hold`, `gtk-rekey`, `ptk-rekey`, `ap-switch` (N*1000+channel), `ap-b-stations`.

## Use with Anthem

Anthem's `wifi` setting does not know these cards yet; use the machine's `qemu_args`:

    anthem set M "qemu_args=-netdev user,id=wan -device iwl-9260,netdev=wan"

Add `-d guest_errors` (and `-D FILE`): every complaint starts with `iwl-9000: BAD:`, and without that option they are
silent. The firmware is Intel's from linux-firmware; none of it is in this repository.

## Modelled

Firmware download through the FH service channel and the CPU load-status handshake, INIT and runtime boots (ALIVE v3),
RFH receive queues, gen1 TX rings with the write pointer register, MSI with CSR_INT and the interrupt cause table as
well as MSI-X, the NVM by sections, PHY calibration results, stations, keys by slot and in the TX command, time
events, scan request v8, statistics. On the air: attempts walk the rate table, one entry each, up to the command's
retry limit; the TX response has the count and the rate of the last one.

**Checked, so that a driver wrong for a card fails here:**

- commands: the size of each in the `-46` firmware's version; PHY, MAC, binding, station and rate table added before
  use, once, and not removed while something refers to them; paging, DQA and the PHY DB before the first PHY context;
  antennas in it; a scan names channels of the NVM and, while associated, says how long it may stay away; the group
  key's receive counter;
- a frame: its station and queue belong together, the MAC context is bound to the access point's channel and is
  associated or in a time event; TID 0 for data, 8 for management; the byte-count entry and its copy; the scratch
  pointer; a rate that exists, with an antenna. A station is not removed with frames queued;
- the associated MAC context against the beacon: acknowledgement rates, slot, protection, DTIM interval, a beacon's
  time; still right a second after the beacons change;
- the hardware: RX positions and write indexes inside the ring (the model wraps at 256; whether a card does is not
  known), the scheduler, TX channel and keep-warm page before a write pointer, MSI-X vectors armed again, `UREG_CHICK`
  for the kind of interrupt that is enabled, no access for 5 ms after a reset, no reset with DMA going on.

## Not modelled

The firmware's contents, air time, RTS/CTS, power save, aggregation, Bluetooth, the meaning of the commands still
answered "0" (listed with `-d unimp`). HW_REV and the RF ids are the values these cards are known to report, not read
from a card here.

## Interrupts

Linux 7.3.8 drives the 9000 with **MSI and the ICT**, not MSI-X (it allows one RX queue on this family and asks for at
least two vectors). The ICT gets one entry per interrupt fired; causes that come while masked are merged into the
next. Anathema's driver uses MSI-X, so on this family Linux does not vouch for that choice.

## Linux results (shared kernel 7.3.8, iwlwifi/iwlmvm built in)

The test guest (busybox, `iw`, `wpa_supplicant`, Intel's firmware from linux-firmware, and an `init` that runs one
test per boot) and its scripts are not in this repository. q35, KVM, 2 CPUs, 384 MB, `-d guest_errors,unimp`, a host
server that sends a 24 MiB file of random bytes and takes it back over a raw TCP socket. Tests: `data-wpa` and
`data-open` (join, DHCP, 3 pings, the file down with its sha256 checked in the guest and up with its sha256 checked at
the host), `cycle-wpa` (three times: WPA2 join, DHCP, ping, interface down; then a fourth join and the data),
`scan-long` (with `ap5`, `hidden-ap` and `lar`: every network, the hidden one by name), `scan-joined` (a scan while
joined, ping after it).

**The 9462 and the 9461 on the fork's `9e1522d`, 2026-12-15**, the same list as the 9260 had. All ten runs: no
complaint from the model (no `BAD:` line), no kernel warning, every checksum equal to the file's.

| test | 9462 (`subsystem-id=0xa4`) | 9461 (`subsystem-id=0x60`) |
|---|---|---|
| Linux says | `PCI dev 9df0/00a4, rev=0x312, rfid=0x108110`, "Wireless-AC 9462 160MHz" | `PCI dev 9df0/0060, rev=0x312, rfid=0x108110`, "Wireless-AC 9461 160MHz" |
| firmware | 9000-pu-b0-jf-b0-46, version 46.7e3e4b69.0 | the same |
| `data-wpa` | 3/3 pings; 24 MiB down in 0.78 s, up in 0.78 s | 3/3 pings; down 1.85 s, up 1.20 s |
| `data-open,ap-retry-every=5` | 3/3 pings; down 0.29 s, up 1.36 s | 3/3 pings; down 1.06 s, up 2.35 s |
| `cycle-wpa,lar=on` | four joins, 3/3 pings each; down 1.19 s, up 1.07 s | four joins, 3/3 pings each; down 2.49 s, up 1.88 s |
| `scan-long,ap5=on,hidden-ap=on,lar=on` | `anathema-open`, `anathema`, `anathema-5g`, `anathema-hidden` | the same |
| `scan-joined` | ping after the scan | ping after the scan |

Download times are the guest's, upload times the host's; the host was busy with other machines, so they say little.
Each run also prints "udp failed" and "tcp failed": the guest's `init` still has two checks of the AX200 guest it was
made from, which need a TFTP server and a forwarded address the run script does not set up. They failed the same way
in the earlier rounds and are not part of this test.

**Earlier, on the model as it was before the move onto the fork's base, 2026-12-15:** no complaint in any run. Each
joins, DHCP, ping, 24 MiB down and up with sha256: 9260 WPA2 and open; 9560 (`lar`) down and up three times; 271b,
271c, a370, 30dc, 31dc and the 9462 (`subsystem-id=0xa4`); `ap-no-low-rates,ap-protection,loss=20`;
`ap-qos-always`; a scan while joined; a scan with 5 GHz and the hidden network; with `max-rate=240` it settles on
24 Mbit/s. On the branch of pull request #4: the 9260 and 9560 again, open or WPA2 joins, DHCP, ping and transfers
with matching checksums, no complaint.

So Linux's own driver works on all four cards of this model.

## macOS 27.3 results (Anathema's drivers, 2026-12-15)

The Intel backend of AnathemaWiFi (Ethernet-style) and AnxWiFi80211 (native Wi-Fi interface) with a gen1 part ported
from OpenBSD's iwm(4). Headless machine; no panic and no complaint from the model.

| what | result |
|------|------|
| 9260 WPA2, both drivers; AX200 WPA2, both drivers | pass, also after a reboot |
| 271b 271c a370 30dc 31dc and the 9462 (`0xa4`), hidden network, 5 GHz, low rates off + long beacons + repeats, protection + lost answers, QoS data | pass, one boot each |
| 9560 with LAR, 9260 open, native driver | pass, one boot each |
| crash, rekeys, off/on, other network and back, scan, TX ring full | pass |
| only 24, 5.5, 1 Mbit/s get through; 10 and 60 % of all attempts lost; clear again | settles there, back at 54, 6707 of 6707 pings |
| silence, DMA error, TX stuck, heat, radio switch, left with frames queued | back after 0 to 2 s; heat: 29 s of its minute after the check began |
| 802.11b stations come and go, channel switch, rekeys, left under load | no ping lost |

On the branch of pull request #4: Anathema's drivers join WPA2, ping and download 50 MB with the right checksum on
the 9260. The 9461 has not been run under macOS: only the driver's choice of name and firmware for it is checked.

The driver from before this round (Ethernet-style, same model) drew complaints about its TIDs, RX positions, reset
timing, MAC context and group key counter; got no data when only 1 Mbit/s got through; no authentication with low
rates off; no address with QoS data; was dead for good after a silent firmware, a DMA error and a stuck queue;
answered hundreds of duplicates on an open network with `ap-retry-every=3`.

## The JF radios behind the AX201's ids (`iwl-ax200.c`)

The same modules in 10th- and 11th-generation laptops sit behind the AX201's ids:
`-device iwl-ax201,device-id=0x02f0,subsystem-id=0x0034,hw-rev=0x354,rf-id=0x105110,lmac-err-table=0x4adfc0` (9560,
QuZ); `device-id=0x34f0,hw-rev=0x332,rf-id=0x108110,subsystem-id=0x00a4` (9462, Qu C0); `hw-rev=0x331` (Qu B0).
Linux (WPA2 with data) and both macOS drivers passed on these, on the model before the move onto the fork's base.

## Not covered

The 9461 under macOS, System Settings joins (the native driver was joined through its `anx80211_testjoin` hook), any
real card, and whether a real card checks the group key's counter or wraps its receive count at the ring's size (both
are done as Linux does them).

**Real cards may differ.** The model is written from what Linux and OpenBSD do with these cards, not from a card.
