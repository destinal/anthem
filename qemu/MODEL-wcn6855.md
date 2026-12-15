# The Qualcomm WCN6855 / QCA6390 Wi-Fi model (`-device wcn6855`)

Commit `33f536e` of [destinal/anthem-qemu](https://github.com/destinal/anthem-qemu/tree/anthem/v11.1.4) (its pull
request #4): `hw/net/wcn6855.c` (PCIe, MHI, QRTR, QMI, rings, copy engines), `hw/net/wcn6855_fw.c` (WMI, HTT, the data
path, the link to the simulated access points) and `hw/net/wcn6855.h`. GPL-2.0-or-later. References: Linux 7.3.8's
ath11k, mhi and qrtr, and OpenBSD's qwx(4); no code was taken from them.

| `device-id` | chip | PCI id / subsystem | Linux says | firmware Linux loads |
|---|---|---|---|---|
| 0x1103 (default) | WCN6855 hw2.1 | 17cb:1103 / 17aa:9309 | `wcn6855 hw2.1` | `ath11k/WCN6855/hw2.0` (hw2.1 has no files of its own in linux-firmware) |
| 0x1101 | QCA6390 hw2.0 | 17cb:1101 | `qca6390 hw2.0` | `ath11k/QCA6390/hw2.0` |

There is no separate `qca6390` type.

Not a radio, and Qualcomm's firmware is not run: the model takes the image the driver downloads, checks that it starts
with an ELF header (a wrong one is logged, not refused), and then answers as the firmware does. The access points are
those of `anx_wifi_ap.c`, shared with the Intel and MediaTek models: `anathema-open` (open, channel 6) and `anathema`
(WPA2, password `anathema`, channel 11); with `roam-ap=on`, `ap5=on` (`anathema-5g`, channel 36) and `hidden-ap=on`
three more. The network behind them is the netdev given to the device.

## Properties

`device-id` (above), `debug`, `ap5`, `roam-ap`, `hidden-ap`, `services` (off: none of the service bits, the second
service-ready event, the extended regulatory event and 11d offload, as in the model's first version), `country=` (what
11d finds; US by default), `bdf-sha256=` (the board data the driver must pick), `erp=` (element 42), `dtim=`,
`tx-fail=N` (every Nth data frame is never acknowledged), `no-msi=on` (no interrupt ever arrives), and the access
points' own options (`ap-retry-every`, `ap-long-beacon`, `ap-no-low-rates`, `ap-lose-answers`, ... in `anx_wifi_ap.h`).
At run time (QMP `qom-set`, path `/machine/peripheral/<id>`): `aps-off` (bit mask), `gtk-rekey`, `ptk-rekey`,
`fw-crash`, `fw-hang`, `replay` (an old frame of the link comes again, newly numbered), `csa` (a channel number: the
access point announces that it goes there, and does).

## Use with Anthem

Anthem's `wifi` setting does not know this card yet; use the machine's `qemu_args`:

    anthem set M "qemu_args=-netdev user,id=wan -device wcn6855,netdev=wan"           # QCA6390: add ,device-id=0x1101

Add `-d guest_errors` (and `-D FILE`) to see the model's complaints. The firmware comes from linux-firmware, fetched
by whatever builds the guest; none of it is in this repository.

## Modelled

- BAR0 (2 MiB): MHI at 0, BHI 0x200, BHIe 0x324, channel doorbells 0x1000, event doorbells 0x1400, 36 shadow
  registers at 0x8fc, the window register 0x310c (one moving window, plus the two static ones), SOC global reset.
- MSI, 32 vectors offered. Ring interrupts go to the address and data the driver programs in each ring.
- MHI: PBL, SBL (BHI), AMSS (BHIe), READY, M0, M3; command ring, event rings, channels 20 and 21.
- QRTR (node 7, port 1, WLFW service 0x45 instance 0x101) and the QMI requests both drivers send.
- Copy engines 0 to 5 and 7, HTC with a credit returned per WMI command, WMI, HTT.
- TCL 1-3 to WBM2SW completions; RX from the refill ring to REO2SW1; REO commands answered with success.
- The keys the driver installs must equal the ones agreed with the access point, or frames are dropped.
- The service bits, the second service-ready event, the extended regulatory event and 11d offload. **Which bits a real
  firmware sets is inferred** from what ath11k needs from these two chips; no boot log with the bit map was found.
- Countries: "00" until 11d finds `country=` or the driver says one; US and "everybody else" (European) rules, with
  listen-only, radar and power.
- Reorder queues (repeats, packet numbers, frames without a queue leave by the exception ring), the transmit power
  limit, QoS data, retries, replays, channel switches, 802.11b protection.

## What it complains about (`-d guest_errors`)

- a channel list or scan with a channel the country does not have, that is not marked listen-only, or with more power
  than allowed; a scan with a channel list older than the rules; too much power at vdev start or in the transmit limit;
- a frame for a TID without a reorder queue; a queue without the packet number check when a replay comes; a bad
  descriptor;
- a data frame on a link with keys that is not marked protected. **Whether the real firmware goes by the mark or by the
  key is not known**: the model takes the worse case and drops it;
- a management frame at a rate the access point does not hear;
- two seconds after the association: slot time, preamble, protection, DTIM period or management rate that are not the
  access point's;
- a ring interrupt message that is not the function's; board data other than `bdf-sha256=`;
- and what `anx_wifi_ap.c` finds in the association request and the key agreement.

## Not modelled

- HT/VHT/HE rates, aggregation, A-MSDU, fragments, 6 GHz, power save, monitor mode, AP and P2P modes, WoW.
- RX errors, the RXDMA error ring, TX extension descriptors, raw-mode TX with real CCMP.
- The memory dump: after `fw-crash` it is reported complete, but the host's buffers are left as they were.
- Board data and regdb are hashed and logged, M3 is accepted without being looked at. The MAC address is QEMU's
  `macaddr`.
- Statistics: signal and frame counts only. One station vdev is followed.

## Linux results (shared kernel 7.3.8, ath11k_pci)

The test guest (busybox, `iw`, `wpa_supplicant`, Qualcomm's firmware from linux-firmware, and an `init` that runs one
test per boot) is not in this repository. KVM guest, 384 MB, **one CPU**: with two, ath11k reads the MSI address and
then sets the interrupt's affinity, which changes the address, so ring interrupts went to the wrong CPU. The model
writes where it was told; no work-around was added.

**On the fork's `9e1522d`, 2026-12-15.** One boot each, `-d guest_errors,unimp`. A host web server gave a 32 MiB
file of random bytes, the guest checked its sha256 and sent it back with `nc`, and the host compared the sha256 of
what arrived. All four: join, DHCP, 20 of 20 pings, both checksums equal to the file's, 0 receive errors, and no
complaint from the model (its log has only the image, board data and firmware lines).

| run | Linux says | download, 32 MiB | upload, 32 MiB (at the host) |
|---|---|---|---|
| WCN6855, WPA2 | `wcn6855 hw2.1`, firmware `WLAN.HSP.1.1-ANTHEM` | 1.4 s | 211 Mbit/s |
| QCA6390, WPA2 | `qca6390 hw2.0` | 3.4 s | 231 Mbit/s |
| WCN6855, open | `wcn6855 hw2.1` | 0.4 s | 260 Mbit/s |
| QCA6390, open | `qca6390 hw2.0` | 0.8 s | 237 Mbit/s |

Download times are from the guest's `/proc/uptime` (10 ms steps) on a busy host, so they say little; the link
reports 48 Mbit/s receive rate, the legacy rates being all the model offers. After each test, when the guest powers
off, Linux waits 20 s and logs `mhi mhi0: Device failed to enter READY state`; the logs of the earlier rounds have
the same line. It comes after the test and does not change its result; whether the model or ath11k's shutdown is the
cause has not been looked into.

**Second round, on the model as merged, 2026-12-15.** Each run: the join, DHCP, 20/20 pings, and not one complaint.

| run | WCN6855 | QCA6390 |
|---|---|---|
| WPA2, defaults | passes | passes |
| WPA2, `ap-retry-every=5,ap-long-beacon=on,erp=7,dtim=3` | passes | not run |
| WPA2, `ap-no-low-rates=on` | passes, with `ap-lose-answers=2` | passes, with `erp=3` |
| open, 2.4 GHz | first round only | passes |
| open, 5 GHz (`ap5=on`) | passes | not run |
| WPA2 with `-smbios` naming the variant `LE_NDA-M`, `bdf-sha256=a7e23f1a` | passes | not applicable |
| replay, group and pairwise rekey, switch from channel 11 to 1; ping goes on | passes | passes |

With `ap-lose-answers` set, a *pairwise rekey* ends in a deauthentication (reason 15) and a new join, on Linux and on
Anathema's driver alike: message 4 is lost and the two sides then hold different keys. That is 802.11 without
extended key numbers, not the model.

**First round, 2026-12-14** (an earlier version of the model):

| run | WCN6855 | QCA6390 |
|---|---|---|
| firmware, MAC, `wlan0` | passes | passes |
| scan: both networks, right channel and signal | passes | passes |
| open join, DHCP, 20/20 pings, 32 MiB down and up, sha256 equal | passes | passes |
| the same on WPA2 (`wpa_supplicant`) | passes | passes |
| interface down/up three times, then WPA2, DHCP, ping | passes | passes |
| group rekey, pairwise rekey, access point gone 7 s and back, firmware crash and recovery; ping works after | passes | passes |
| wrong password refused (`WRONG_KEY`) | passes | not run |
| scan with the three extra access points | passes | not run |

During firmware recovery Linux logged "failed to process regulatory info -22" once and recovered. In that round the
rekey aids did nothing unless `debug=on` was set (the call sat inside the debug macro), so rekey results from it prove
nothing; they were repeated in the second round.

So Linux's own driver works on both chips of this model: joins, DHCP, transfers with matching checksums, rekeys,
replays and a channel switch.

## macOS 27.3 results (Anathema's drivers)

A Qualcomm backend for Anathema's two Wi-Fi drivers (AnxWiFi80211, the native Wi-Fi interface, and AnathemaWiFi, the
Ethernet-style one), a port of OpenBSD's qwx(4). Headless 27.3 (26C5056a) in QEMU with KVM, one boot per line unless
it says reboot:

| | WCN6855 | QCA6390 |
|---|---|---|
| both drivers: WPA2 join, DHCP, 32 MiB down and up with matching checksums, reboot, all of it again | passes | passes |
| both drivers: handshake messages repeated because answers get lost, then the same transfers and a reboot | passes | passes |
| both drivers: a replayed frame, two group rekeys and a pairwise one, the access point moves from channel 11 to 1 | passes | passes |
| both drivers: firmware crash, firmware that stops answering | restarts and joins again | restarts and joins again |
| AnathemaWiFi: no rate below 12 Mbit/s, 802.11b protection, beacons of over 600 bytes | passes | passes |
| AnathemaWiFi: 5 GHz, hidden network, wrong password, country change, SMBIOS board data, dead interrupt | passes | not run |

No panic, and no complaint from the model in any of them. During an announced channel change AnxWiFi80211 lost 4 or
5 of 40 pings; AnathemaWiFi holds its packets back. On the branch of the fork's pull request #4: Anathema's drivers
join WPA2, ping and download 50 MB with the right checksum on both chips, no panic.

## Not covered

32-vector MSI under Linux (it was given one vector), M3 suspend, 6 GHz, System Settings joins with these chips (the
native driver was joined through its `anx80211_testjoin` hook), the QCA2066 (which shares the WCN6855's PCI id), any
real card.

**Real cards may differ.** The model is written from what Linux and OpenBSD do with these chips, not from a card;
which optional features the real firmware announces, and whether it goes by a data frame's "protected" mark or by
the key, are guesses only a card can settle.
