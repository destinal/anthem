# The integrated Wi-Fi 6 cards on the AX200 model: AX201, AX101, AX203

Same file (`hw/net/iwl-ax200.c`), same host interface: the 22000 family's gen2 transport (context-info boot, TFH
queues, MSI-X) and the `-77` firmware API. Qu/QuZ firmware and cc-a0 firmware were compared TLV by TLV: same command
versions, same API and capability bits but one (SYNCED_TIME, set on Qu/QuZ), one paging block more.

| type | default PCI id / subsystem | CSR_HW_REV | CSR_HW_RF_ID | antennas | firmware the drivers load |
|------|------|------|------|------|------|
| `iwl-ax200` | 8086:2723 / 0084 | 0x340 (CC) | 0x0010a100 (HR2) | 3 | iwlwifi-cc-a0-77 |
| `iwl-ax201` | 8086:02f0 / 0074 | 0x351 (QuZ) | 0x0010a100 (HR2) | 3 | iwlwifi-QuZ-a0-hr-b0-77 |
| `iwl-ax101` | 8086:4df0 / 0244 | 0x332 (Qu C0) | 0x0010c100 (HR1) | 1 | iwlwifi-Qu-c0-hr-b0-77 |
| `iwl-ax203` | 8086:06f0 / 0274 | 0x351 (QuZ) | 0x0010a100 (HR2, 80 MHz by subsystem bit 9) | 3 | iwlwifi-QuZ-a0-hr-b0-77 |

Properties `device-id`, `subsystem-id`, `hw-rev`, `rf-id`, `antennas`, `lmac-err-table`, `umac-err-table` (0: the
type's). All seven Qu ids: 02f0 06f0 34f0 3df0 4df0 43f0 a0f0; hw-rev 0x331 = Qu B0, 0x332 = Qu C0, 0x351 = QuZ.
With Anthem (`wifi=ax200` puts `-device iwl-ax200,id=wifi` on the line), an AX201 is
`qemu_args="-global iwl-ax200.device-id=0x02f0 -global iwl-ax200.hw-rev=0x351 -global iwl-ax200.subsystem-id=0x0074"`:
whether the part is integrated follows from the device id.

What an integrated part changes here: the boot-time LTR comes through the HPM peripheral registers (HPM_MAC_LTR_CSR,
HPM_UMAC_LTR), not CSR_LTR_LONG_VAL_AD, and SOC_CONFIGURATION_CMD must say "integrated" with the id's crystal latency
(500 / 1820 / 12000 us), LTR delay and low-latency flag. The model logs both (debug=on) and reports a driver that does
it the discrete way, or with another platform's values, as a guest error; it does not stop for either.

Not modelled: which firmware file was loaded (the model sees only DMA addresses; check the driver's log), the PCIe
root-complex-integrated placement (00:14.3), the CNVi/CRF ids in the peripheral registers (they read 0; Linux only logs
them when CSR_HW_RF_ID is set), a blank OTP, the JF radios.

## Linux (7.3.8, iwlwifi/iwlmvm, shared bzImage)

`linux-guest/make-initramfs.sh FWDIR OUT`, then `linux-guest/run.sh OUTDIR iwl-ax201[,props]`. The guest scans, joins
the open network (DHCP, ping), leaves, joins WPA2 (DHCP, ping, 20 MiB down and up with sha256), takes the interface
down and up three times, rejoins. Each of these passed everything, no guest errors (2026-12-14):

| device | Linux says | firmware |
|------|------|------|
| iwl-ax201 (02f0) | AX201 160MHz, rev 0x351 | QuZ-a0-hr-b0-77 |
| iwl-ax201,device-id=0x06f0 | AX201 160MHz | QuZ-a0-hr-b0-77 |
| iwl-ax201,device-id=0x34f0,hw-rev=0x331 | AX201 160MHz | Qu-b0-hr-b0-77 |
| iwl-ax201,device-id=0x3df0,hw-rev=0x332 | AX201 160MHz | Qu-c0-hr-b0-77 |
| iwl-ax201,device-id=0x43f0 | AX201 160MHz | QuZ-a0-hr-b0-77 |
| iwl-ax201,device-id=0xa0f0 | AX201 160MHz | QuZ-a0-hr-b0-77 |
| iwl-ax101 (4df0) | AX101, rfid 0x10c100 | Qu-c0-hr-b0-77 |
| iwl-ax203 (06f0/0274) | AX203 | QuZ-a0-hr-b0-77 |
| iwl-ax200 (2723) | AX200 160MHz | cc-a0-77 |

## macOS 27.3 (headless Anthem machine, 3G/2 cpus, `macos-test/`)

`wifi=ax200 network=none` plus the `-global` line above; stick: step 70 with `M27_WIFI=native` (`anthem stick`) or
`intel` (`macos-test/mkstick-intel.sh`). `run.sh MACHINE OUT` boots, checks DHCP, ping, 20 MiB down/up with sha256,
reboots the guest and checks again. No panic and no model guest error in any run (2026-12-14):

| card | driver | join | result |
|------|------|------|------|
| AX201 02f0 QuZ | AnxWiFi80211 | open, WPA2 (`anx80211_testjoin`) | pass, also after a reboot |
| AX201 02f0 QuZ | AnathemaWiFi | open, WPA2 (boot-args) | pass, also after a reboot |
| AX201 02f0 QuZ, `lar=on` | AnathemaWiFi | scan, switch networks, off/on twice, `fw-crash` | pass |
| AX201 34f0 Qu B0; 3df0 Qu C0; a0f0, 43f0 QuZ | AnathemaWiFi | WPA2 | pass, one boot each |
| AX101 4df0 Qu C0, antennas 1 and 2; AX203 06f0/0274 QuZ | AnathemaWiFi | WPA2 | pass, one boot each |
| AX200 2723 | AnxWiFi80211 | open (with a reboot), WPA2 | pass |
| AX200 2723 | AnathemaWiFi | WPA2 | pass |

`networksetup -setairportnetwork` fails with -3900 on this system disk, on the AX201 and on the AX200 alike; the scans
reach the driver, the join never does.
