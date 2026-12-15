# The MediaTek MT7921 / MT7922 Wi-Fi model (`-device mt7921`)

Commit `53aabe4` of [destinal/anthem-qemu](https://github.com/destinal/anthem-qemu/tree/anthem/v11.1.4) (its pull
request #4): `hw/net/mt7921.c`. GPL-2.0-or-later. Written from what Linux's mt76 driver (mt792x, mt7921, mt76_connac)
reads and writes; no code was taken from it.

| `device-id` | chip | PCI id / subsystem | Linux 7.3.8 says | firmware Linux loads |
|---|---|---|---|---|
| 0x7961 (default) | MT7921 | 14c3:7961 / 14c3:7961 | `ASIC revision: 79610010` | `mediatek/WIFI_MT7961_patch_mcu_1_2_hdr.bin`, then its RAM code |
| 0x0616 | MT7922 (also sold as AMD RZ616) | 14c3:0616 | `ASIC revision: 79220010` | `mediatek/WIFI_MT7922_patch_mcu_1_1_hdr.bin`, then its RAM code |

`device-id=0x7922` also makes an MT7922 and `0x0608` (AMD RZ608) an MT7921; neither id has been run. There is no
separate `mt7922` type. The MT7922's firmware download is encrypted and the model checks for that; it reports 160 MHz
as its widest channel, the MT7921 80 MHz.

Not a radio and not MediaTek's firmware: the firmware runs on the card's own processors, so the model answers the way
it does at the host interface the driver sees: the registers behind the 1 MiB BAR (with its remap window into the
chip's bus), the WFDMA rings in host memory, the patch and RAM firmware download, and the MCU's commands and events
("connac2": TXD/RXD and the command header). On the air: the simulated access points of `anx_wifi_ap.c`, shared with
the Intel and Qualcomm models (`anathema-open`, open, channel 6; `anathema`, WPA2, password `anathema`, channel 11;
with `ap5=on` `anathema-5g` on channel 36, with `hidden-ap=on` a hidden one). The card is a soft-MAC one, so
authentication and association frames come from the host and the model uses them as they are on the air.

## Properties

`device-id`, `mac` (QEMU's NIC address), `debug`, `trace`, `eapol-delay`, `roam-ap`, `ap5`, `hidden-ap`, and the
access points' own options (`ap-long-beacon`, `ap-retry-every`, `ap-lose-answers`, `ap-no-low-rates`, ... in
`anx_wifi_ap.h`). At run time (`qom-set /machine/peripheral/ID PROP VALUE`): `aps-off MASK`, `gtk-rekey on`,
`ptk-rekey on`, `fw-crash on`, `tx-hold on|off`, `tx-lose N` (the chip never reports every Nth frame as done),
`ap-csa CH` (the joined access point announces a move to that channel, then makes it), `ap-long-slot on|off` (an
802.11b station came to its network), `ap-deauth on` (it says goodbye to everyone at once), `rfkill on|off` (the
machine's radio switch), `irq-dead on|off` (no interrupt reaches the host).

## Use with Anthem

Anthem's `wifi` setting does not know this card yet; use the machine's `qemu_args`:

    anthem set M "qemu_args=-netdev user,id=wan -device mt7921,netdev=wan"           # MT7922: add ,device-id=0x0616

Add `-d guest_errors` (and `-D FILE`): every complaint starts with `mt7921: error`. MediaTek's firmware comes from
linux-firmware, fetched by whatever builds the guest; none of it is in this repository.

## Checks (`-d guest_errors`)

What real hardware or firmware would refuse or get wrong without a word: a frame is not sent on a channel the radio is
not tuned to, or with no valid power limit for it (SET_RATE_TX_POWER, after SET_CHAN_DOMAIN), nor before a country
record (SET_CLC); a limit above the domain's maximum is flagged. TXDs, TXPs, DMA descriptors and command headers are
checked field by field against what the hardware reads; so are tokens (one frame each until it is given back), EDCA
windows, and slot/SIFS timing for the band.

## Not modelled

HT/VHT/HE rates and aggregation (the access points offer legacy rates, 54 Mbit/s at most), 6 GHz, power save, WoW,
Bluetooth, and what MediaTek's firmware does by itself (whether it keeps an idle link alive, or reports a lost access
point unasked: only a card can say).

## Linux results (shared kernel 7.3.8, mt7921e)

The test guest (busybox, `iw`, `wpa_supplicant`, MediaTek's firmware from linux-firmware, an `init` with one test per
boot) and its suite script are not in this repository. q35, KVM, one CPU, 384 MB, `-d guest_errors,unimp`; a host
server gives a 50 MiB file and its sha256, and takes a 20 MiB upload of random bytes and answers with its sha256.
A test passes with no FAIL line and no `mt7921: error` line in the model's log.

**On the fork's `9e1522d`, 2026-12-15**, test `data` (an open join with DHCP, ping, the download and the upload, then
the same over WPA2), one boot per chip: every step passed, both checksums matched each time, no model error.

| chip | open: down / up | WPA2: down / up |
|---|---|---|
| MT7921 | 80 / 23 Mbit/s | 67 / 32 Mbit/s |
| MT7922 | 67 / 18 Mbit/s | 67 / 18 Mbit/s |

(Rates measured in the guest on a busy host; they say how fast the emulation was, not a radio.)

**The whole suite, on the model before the move onto the fork's base, 2026-12-15**, the same results on both chips:

| test | what it checks | MT7921 | MT7922 |
|---|---|---|---|
| probe, scan | `wlan0`, both networks found | pass | pass |
| open, wpa | join, DHCP, ping | pass | pass |
| wpa-bad | a wrong password is refused | pass | pass |
| data | as above | pass | pass |
| updown | interface down and up, joins and traffic again | pass | pass |
| open5, hidden | the 5 GHz network, the hidden one by name | pass | pass |
| apoff | the access point goes away: link loss noticed | pass | pass |
| rekey | group and pairwise rekeys | pass | pass |
| long | long beacons | pass | pass |
| rfkill | radio switch off and on | pass | pass |
| csa | the access point moves to channel 11 | pass | pass |
| slot | long slot on and off | pass | pass |
| dup | repeated frames: no duplicates in 100 pings | pass | pass |
| bye | a broadcast goodbye is obeyed | pass | pass |
| again | WPA2 join while the first answer to each handshake message is lost | pass | pass |
| lose | `tx-lose 20`: every 20th "frame sent" report lost | fails | fails |

`lose` was taken out of the suite after this run: when "frame sent" reports go missing, Linux counts those frames as
in flight for ever and stops sending (Anathema's driver recovers on the same model).
The model does what it was asked, losing the reports; a card that lost them would leave Linux in the same state. No
test drew an `mt7921: error` from the model.

So Linux's own driver works on both chips of this model; the one test it fails is about how it handles lost reports.

## macOS 27.3 results (Anathema's drivers)

A MediaTek backend for both of Anathema's Wi-Fi drivers (AnathemaWiFi, Ethernet-style, and AnxWiFi80211, the native
Wi-Fi interface), ported from Linux v6.18.67's mt76 (ISC), behind the stick switch `M27_WIFI_MT76=1`.

| | MT7921 | MT7922 |
|---|---|---|
| WPA2 join, 50 MiB down and 40 MiB up, checksums match, AnathemaWiFi | yes | yes |
| the same after a reboot | yes | yes |
| WPA2 join, the same transfers, then again after a reboot, AnxWiFi80211 | yes | yes |
| group and pairwise rekeys, each new key seen in the driver's log | both drivers | both drivers |
| firmware crash, restart, traffic again | both drivers | both drivers |
| radio switch off and on | both drivers | both drivers |
| complaints from the model, panics | none | none |

With AnathemaWiFi on both chips also: an open network, a wrong password, `ifconfig` down and up, an access point that
goes away and comes back, a new station address, a long beacon, frames that arrive twice, a channel switch, a goodbye
to everyone, a change of slot time, lost "frame sent" reports, a chip that hangs without saying so, a dead interrupt,
and a WPA2 handshake in which the first answer to every message is lost. On the branch of the fork's pull request
#4: Anathema's drivers join WPA2, ping and download 50 MB with the right checksum on both chips, no panic.

## Not covered

The ids 0x7922 and 0x0608, a pairwise rekey while answers are being lost (the simulated access point ends that with a
disconnect, for Linux too), System Settings joins (the native driver was joined through its `anx80211_testjoin`
hook), any real card.

**Real cards may differ.** The model is written from what Linux's driver does with these chips, not from a card.
