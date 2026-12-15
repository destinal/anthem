# rtl8168: the RTL8168G/8111G and RTL8168H/8111H revisions

Patch `0014-hw-net-rtl8168h.patch`, on top of `0004-hw-net-rtl8111.patch` (the RTL8111 agent's model, notes in
`MODEL-rtl8111.md`). It extends the same `rtl8168` device; nothing is forked. GPL-2.0-or-later, like the model.

    -device rtl8168,netdev=n0,hwrev=0x541          # or, for an Anthem machine with nic=rtl8111:
    anthem set t qemu_args="-global rtl8168.hwrev=0x541"

| `hwrev` | Chip | TxConfig | PCI rev | Linux r8169 | OpenBSD re(4) | linux-firmware file r8169 asks for |
|---|---|---|---|---|---|---|
| `0x480` (default) | RTL8168F/8111F | 0x48000000 | 0x07 | VER_35 "RTL8168f/8111f" | RL_HWREV_8168F | rtl8168f-1.fw |
| `0x4c0` | RTL8168G/8111G | 0x4c000000 | 0x0c | VER_40 "RTL8168g/8111g" | RL_HWREV_8168G | rtl8168g-2.fw |
| `0x541` | RTL8168H/8111H | 0x54100000 | 0x15 | VER_46 "RTL8168h/8111h" | RL_HWREV_8168H | rtl8168h-2.fw |

Any other value is refused at realize with the list above. With the default the device behaves as before. Two
things changed for every revision: the new TSO path (below), which a driver reaches only by setting GTSENV bits that
the 8168F's drivers never set, and the vmstate version (see the end).

## What the G and H add to the model

The two drivers reach these revisions in different ways, so the model serves both:

- **MAC OCP window (0xb0)**: a 64 KiB space of 16-bit registers. Bit 31 set means write. Otherwise it is a read, and
  the data is in bits 15..0 at once: r8169 reads straight back and polls no flag. The register is bits 30..16 << 1.
  The registers just store what is written: the MAC MCU patch area 0xf800+ and 0xfc26..0xfc38 (written by the
  firmware files), the LTR/ASPM/EEE timers (0xc0ac, 0xcdd0.., 0xe02c.., 0xe048, 0xd412, 0xe056, ...), 0xe8de (link
  list). 0xc0b2 reads 0, so r8169 does not treat ASPM 1.2 as safe. Only r8169 uses this window.
- **PHY OCP window (0xb8)**: same encoding, with PHYAR's bit 31 flag: a write clears it when done, a read sets it when
  the data is there. The PHY is a 16-bit OCP space. Standard register N is at 0xa400 + 2N. Page P register R
  (R >= 16) is at P*16 + (R-16)*2. r8169 tracks the page in software.
- **PHYAR (0x60) on the G/H** reaches the same OCP space: registers 0-15 are the standard block whatever the page,
  and 16-31 sit in the page selected through register 0x1f, page 0 being the standard block (the mapping r8169
  emulates). OpenBSD re(4), and so AnathemaRE, uses only this path: a macOS boot on the 8168H traced 92 PHYAR reads,
  all served from the OCP map, and no MAC OCP write.
- **The PHY's computed registers**: BMSR, ANLPAR, ANER, 1000BASE-T status, the RTL8211-style status (0xa422) and
  PHYSR (0xa434, page 0xa43 reg 0x1a, which Linux's "Generic FE-GE Realtek PHY" reads for speed and duplex), as
  on the F. New for the G/H:
  - PHY state 0xa420 bits 2..0: 3 = LAN on, 5 = powered down (BMCR.PDOWN).
  - PHY parameter window 0xa436/0xa438 (page 0xa43 regs 0x13/0x14): an address and data port onto a separate
    64K-word store, with auto-increment on writes. r8169's `r8168g_phy_param()` uses it.
  - PHY MCU patch handshake: 0xb800 bit 6 ("patch ready") follows 0xb820 bit 4 ("patch request"). The rtl8168g-2
    and rtl8168h-2 firmware files poll it; traced 4 times per firmware load.
  - EEE: ability 0xa5c4 = 100TX + 1000T, and the link partner offers the same while the link is up; the
    advertisement 0xa5d0 is storage. r8169 reaches these through its clause-45 VEND2 hook. MMD reads over clause 22
    (0xa41c) return 0, as on the real internal PHY.
  - 0xa616 (page 0xa61 reg 0x13) reads 0: no 2.5G. That keeps Linux on the generic 1G PHY driver.
  - Everything else (ALDPS in 0xa430 bit 2, the 10M/PFM/auto speed-down bits, the SWR/LPF tuning, the firmware's
    PHY writes) is stored and has no effect.
  - A BMCR reset clears only the 16 standard registers on the G/H, so firmware patches and power-saving settings
    survive it. The F still clears all of page 0, as before.
- **RXDV gate (MISC 0xf0 bit 19)**: it comes up closed on the G/H. While it is closed, frames from the wire are lost
  (trace `rtl8168_rx_gated`), as on the chip. r8169 closes it in `rtl_hw_init_8168g`/before a reset and opens it in
  `rtl_hw_start_8168g/h`. re(4) opens it in `re_init` (`RL_FLAG_RXDV_GATED`). Opening it flushes QEMU's queue. The
  FIFO-empty waits that follow a close (TxConfig bit 11, MCU 0xd3 bits 5/4, link list ready bit 1) are always
  satisfied.
- **Large send (TSO), descriptor format v2, all revisions.** r8169 turns SG/TSO on by default from VER_46, the
  8168H. The opts1 GTSENV4 (bit 26) / GTSENV6 (bit 25) bits, the L4 header offset in opts1 bits 24..18 and the MSS in
  opts2 bits 28..18 make the model cut the TCP payload into MSS-sized segments. Each segment gets: IPv4 total length,
  ID + n and header checksum, or IPv6 payload length; TCP sequence number; FIN/PSH only on the last segment and CWR
  only on the first; a full TCP checksum. VLAN insertion and padding apply per segment. A large-send frame that is
  not TCP, or has no MSS, is dropped with a guest-error log. The old LGSEND format (8169) is still not modelled.
  Trace: `rtl8168_tx_tso` (frame length, MSS, segments).
- ERI (4 KB, MAC address at 0xe0/0xe4, where r8169 reads it for both revisions), EPHY, CSI, tally counters,
  interrupts, rings and filters are the F model's, unchanged.
- New trace events: `rtl8168_phy_ocp_read/write`, `rtl8168_mac_ocp_read/write`, `rtl8168_tx_tso`,
  `rtl8168_rx_gated`.

## What is not modelled (G/H specific)

The MAC and PHY microcontrollers (firmware patches are stored and never run), ALDPS and EEE behaviour on the wire
(no LPI, no power-down on link loss), the 8168H's PFM/D3cold/10M power saving, ASPM/LTR/OBFF, DASH/OOB, the
8168GU/8411B/8168EP/FP/M siblings (their XIDs are refused; adding one is a line in the `hwrev` switch plus its PCI
revision), and the factory ADC bias that r8169's `rtl8168h_2_get_adc_bias_ioffset` reads through MAC OCP
0xdd02/0xdd00. Those registers are plain storage, so r8169 computes 0x8000 and writes it to PHY page 0xbcf reg
0x16, which is stored and has no effect.

## Linux results (shared bzImage 7.3.8, r8169 and the realtek PHY driver built in)

Guest and scripts: `deliver/guest/` (`run.sh f|g|h [full|probe] [--fw]`, `init`, `make-initramfs.sh`,
`hostserver.py`). q35, KVM, `-m 384 -smp 2`, `-netdev user`, a VM slot taken and bound for each run. The checks are
the RTL8111 agent's: probe, link, DHCP, `ping -c 5 10.0.2.2`, 32 MiB HTTP download (md5), 24 MiB upload (host
md5), `ip link set down/up` three times with ping and the download after each, a second upload, sysfs statistics,
`/proc/interrupts`. QEMU's stderr was empty in every run (apart from the kernel's own "host bridge windows" line in
the guest log).

| Run | Probe line | Result | Download (Mbit/s) | Upload (Mbit/s) | Interrupts |
|---|---|---|---|---|---|
| `run.sh h full` | `RTL8168h/8111h, 52:54:00:12:34:56, XID 541, IRQ 25`, PCI rev 0x15 | all pass | 1491-3355 | 850, 850 | 3613 on PCI-MSI |
| `run.sh h full --fw` | same, rtl8168h-2.fw loaded (no "Unable to load firmware") | all pass | 654-1278 | 150, 434 | 3378 on PCI-MSI |
| `APPEND=pci=nomsi run.sh h full` | same | all pass | 133-1491 | 161, 618 | 2847 on IO-APIC 22 |
| `run.sh g full` | `RTL8168g/8111g, ..., XID 4c0, IRQ 25`, PCI rev 0x0c | all pass | 242-1167 | 268, 177 | 3274 on PCI-MSI |
| `run.sh g full --fw` | same, rtl8168g-2.fw loaded | all pass | 790-1678 | 392, 551 | 4429 on PCI-MSI |
| `APPEND=pci=nomsi run.sh g full` | same | all pass | 327-2237 | 352, 583 | 2537 on IO-APIC 22 |
| `run.sh f full` (regression) | `RTL8168f/8111f, ..., XID 480`, PCI rev 0x07 | all pass | 1278-1917 | 510, 583 | 4534 on PCI-MSI |
| `run.sh f full --fw` | same, rtl8168f-1.fw loaded | all pass | 1167-1579 | 252, 887 | |
| the RTL8111 agent's own `~/my-projects/anthem/qemu/tests/rtl8111/run.sh full`, QEMU = this build | `RTL8168f/8111f, XID 480` | all pass | 1278-1491 | 464, 971 | 5905 on PCI-MSI |

Every run showed "Generic FE-GE Realtek PHY ... attached PHY driver", `Link is Up - 1Gbps/Full - flow control
rx/tx` four times (the first up and three down/ups), DHCP 10.0.2.15, and statistics with no errors. The throughput
numbers vary a lot between runs because about ten other VMs were running on the host. Traced on the G without
firmware: 161 PHY OCP reads, 62 PHY OCP writes, 10 MAC OCP writes, 0 TSO frames (VER_40 leaves TSO off). With
rtl8168g-2.fw: 4170 PHY OCP writes, 546 MAC OCP writes. On the H: 6260 TSO frames in one run (MSS 1460, 2-5
segments each), and the uploads' host md5 matched, so the segmentation is right. Without firmware r8169 prints
"Unable to load firmware rtl_nic/rtl8168{g,h}-2.fw (-2)" and carries on; the firmware is not needed. Its licence
is linux-firmware's `LICENSE.r8169` (Realtek, redistribution allowed with the copyright notice). WHENCE versions:
rtl8168g-2.fw 0.0.1, rtl8168h-2.fw 0.0.2.

## macOS results (AnathemaRE in an Anthem headless machine)

The driver is AnathemaRE, unchanged from `agent/net-re` (c40869c), merged into `agent/net-rtl8168h`. It needed no
change for the G or H: OpenBSD re(4)'s G/H path (flags `PHYWAKE PAR DESCV2 MACSTAT CMDSTOP AUTOPAD CMDSTOP_WAIT_TXQ
EARLYOFFV2 RXDV_GATED JUMBOV2 WOL_MANLINK`, PHY through PHYAR) works on the model as it is.

    anthem create t disk=.../anthem-headless.target.qcow2 stick=.../anthem-headless.stick.img kind=headless \
        disk_writes=discard nic=rtl8111 memory=3G cpus=2
    anthem set t qemu_args="-global rtl8168.hwrev=0x541"      # 0x4c0 for the G
    anthem stick t build      # 77 s, "70-stick-portable.sh ... M27_NET_RE=1", "AnathemaRE (portable build)"
    anthem start t && anthem wait t adb
    deliver/macos/macos-test.sh t --reboot

`macos-test.sh` (adapted from the I226 agent's) checks attach, link, DHCP, ping, a 32 MiB download (md5), a 24 MiB
upload (host md5), `ifconfig en0 down/up` three times with the traffic after each, then a reboot and the traffic
again. Seen:

- **8168H** (`deliver/macos/mac-h-1.log`): 0 failures. dmesg: `AnathemaRE: RTL8168H/8111H (0x5400), msi, address
  52:54:00:12:34:56`, `PHY RTL8251, rev. 0 (id 001c:c800)`, `RTL8168H/8111H (10ec:8168), PCIe, MSI`, `enabled (timer
  interrupt moderation)`, `link up, 1000 Mbit/s full duplex, master`. ioreg: IOModel "RTL8168H/8111H", IOLinkSpeed
  1000000000, IOLinkStatus 3, en0. `media: autoselect (1000baseT <full-duplex>)`, 10.0.2.15. Downloads 232-1099
  Mbit/s, uploads 125-144 Mbit/s. Reboot: adb back after 30 s, DHCP, traffic OK. The machine stayed "running" (no
  panic).
- **8168G** (`deliver/macos/mac-g-1.log`): 0 failures. Same lines with "RTL8168G/8111G (0x4c00)". Downloads 563-904 Mbit/s,
  uploads 114-141 Mbit/s. Reboot: adb back after 14 s, traffic OK. No panic.
- **8168F** regression on this build (`deliver/macos/mac-f-1.log`, no reboot leg): 0 failures, downloads 473-991, uploads
  125-143 Mbit/s.

Already known and not specific to these revisions: `netstat -I en0` shows Ipkts 0 (the shared-issues agent's fix
is on `agent/net-shared`), and uploads at about 120-145 Mbit/s are macOS TCP against slirp (the coordinator saw the
same with VirtIO).

## Migration

The vmstate went from version 1 to 2: the PHY store is now the 32 K-word OCP space, and the PHY parameter store and
MAC OCP space are new. A snapshot saved with the 0004-only model does not load into this one. Nothing in the test
flow saves snapshots.
Guest console logs of the last run of each revision: `deliver/guest/logs/` (the nomsi runs overwrote the plain g/h logs: they are the pci=nomsi runs).
