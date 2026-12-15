# The Realtek ALC1220 sound codec (`-device hda-alc1220`) and the Comet Lake HDA controller

Commits `7922928`, `c9f6195`, `98c449c` and `50c81e2` of
[destinal/anthem-qemu](https://github.com/destinal/anthem-qemu/tree/anthem/v11.1.4) (its pull requests #3 and #4):
`hw/audio/hda-alc1220.c`, and changes to QEMU's own `hw/audio/intel-hda.c`. GPL-2.0-or-later. What the driver does
was taken from Linux's `sound/hda` (codecs/realtek, codecs/generic.c, common/proc.c) and the HD Audio 1.0a
specification; no code was copied.

    -audiodev wav,id=a0,path=out.wav
    -device intel-hda,id=hda,device-id=0x06c8 -device hda-alc1220,id=codec,bus=hda.0,audiodev=a0

## What it is

- **The codec.** Every node of the chip as a desktop board's recorded codec dump shows it (an ASUS board's ALC1220,
  vendor id 10ec:1168, subsystem 1043:8724 by default), with behaviour behind the verbs: samples go from the link
  through the converters, mixers and pins only where the driver has really set the path up (converter format and
  stream, mixer inputs, pin output enable, amplifiers, EAPD, power states), at the gain it has set. What a listener at
  the plugged analog outputs hears goes to the audiodev. Two inputs can record at once (two ADCs). The model says
  why an output is silent (`route`, below, and the log with `-d guest_errors`).
- **The controller.** `intel-hda` with `device-id=0x06c8` is the Comet Lake PCH's controller, with its 7 + 9 streams
  and revision 0. Fixes to QEMU's controller that came with it: a polling driver's CORB never stops; LPIB stays
  behind the position buffer on the PCH, as Linux notices ("Unstable LPIB ... disabling LPIB delay counting").

## Properties

- Start-only: `vendor-id` (default 0x10ec1168), `subsystem-id` (0x10438724), `revision-id`, `pins` (other pin
  defaults, `NID:VALUE/...`), `coef7` (coefficient 7 at reset; bit 1 set: EAPD is not under the verb's control, as on
  some boards), `strict-reset` (every amplifier that can mute comes up muted and EAPD off: silent with a driver that
  counts on the reset state), `spdif-to-host`.
- At run time: `jack-<name>` (something is plugged in: `line-out`, `surround`, `center-lfe`, `rear-mic`, `front-mic`,
  `line-in`, `headphone`, `spdif`), `input-rear-mic`, `input-front-mic`, `input-line-in` (`none`, the default;
  `host`, the audiodev's microphone; `tone:HZ[/HZ][@DBFS]` or `file:WAV`, for tests), `tap=PREFIX` (write what leaves
  each plugged output jack to `PREFIX-<jack>.wav`, 32-bit float at the converter's rate), read-only `route` (what each
  enabled output plays, or why it is silent).

The inputs deliver nothing unless told to (`50c81e2`): before, they recorded from the host's real microphone.

## Use with Anthem

Anthem's `sound` setting knows `virtio` and `off` only. Add the controller and codec with the machine's `qemu_args`,
with `sound=off`, and an audiodev of your choice. The macOS side needs a stick with Anathema's HDA driver
(`M27_HDA=1`).

## Not modelled

HDMI audio (another codec); the processing coefficients are stored and read back, and only coefficient 7 bit 1
has an effect; the real chip's analog side (levels here are exact numbers).

## Linux results (kernel 7.3.8, snd-hda-intel with the Realtek codec driver)

The test guest (busybox, a small ALSA test program, and an `init` that runs what the host sends over the serial
console) and its Python scripts are not in this repository. Each test boots the guest with the controller as
`device-id=0x06c8,subsystem-vendor-id=0x1043,subsystem-device-id=0x8724`, drives it, and measures the WAV files the
model writes for each jack (`tap`) on the host: pitch, level, the rest. Runs of 2026-12-15:

- **The codec dump** (`/proc/asound/card0/codec#0`), with the guest brought into the state the real board's dump was
  taken in: identical to the real chip's, line for line.
- **Outputs**: 5.1 at 48 kHz/16 bits at -12 dBFS: 440/550, 660/770, 880/60 Hz, each pair on its own jack at
  -12.0 dBFS. Stereo on every line out and S/PDIF; S/PDIF alone (1000/1500 Hz) on S/PDIF only. Master volume 86, 60,
  27, 0: -12.75, -32.25, -57.0, -77.25 dBFS as expected; one channel at its own step: -12 and -32.25; muted: silent
  on the analog outs. Formats: 44.1 kHz/16, 96 kHz/24, 192 kHz/32, 88.2 kHz/20 bits, all at the right pitch and
  -12.0 dBFS; 176.4 kHz is refused by ALSA, as the line-out converter (like the real chip's in the dump) does not list
  that rate.
- **Jacks**: headphones plugged in: the line outs fall silent (auto-mute), headphone and S/PDIF play; out again: the
  line outs come back; plugged in at 2 s and out at 4 s while playing: the switch over and back is seen in the
  recordings.
- **Inputs** (with `tone:` sources): rear mic, front mic and line in at the right pitch and level (-30, -30,
  -12 dBFS at 0 dB), also 24 bits at 96 kHz and 44.1 kHz; capture volume per channel (-19.5/-4.5); rear mic boost 1,
  2, 3 (-20, -10, 0 dBFS); the second ADC; capture off: silence; nothing plugged in: silence; the rear mic heard at
  the line out through the loopback mixer. No overruns.
- **One thing wrong at a time while a tone plays**: EAPD off, pin output off, pin amplifier muted, mixer input muted,
  pin in D3, converter in D3, function group in D3, converter on another stream tag, converter format not the
  stream's, coefficient 7 bit 1 set: each time the line out falls silent, QEMU's log says why, and putting it back
  gives -12 dBFS again. An unknown verb, a missing node, a rate the converter does not have, a gain beyond its steps,
  a connection the pin does not have and EAPD on a pin without it are each reported.
- **Others**: QEMU's own `hda-duplex` on the controller's old identity (8086:2668) still plays 440/550 Hz at
  -12.0 dBFS. With `strict-reset=on`, as 10ec:1220 with other pin defaults: Linux names it "Realtek ALC1220", the line
  out plays at -12.0 dBFS, and the headphone stays silent because its EAPD stays off: Linux does not switch it on for
  that pin, which is what `strict-reset` is there to show. With the default reset values the headphone plays (above).

On the branch of the fork's pull request #4: 5.1, stereo, S/PDIF and the volume steps again at the right pitch and
level. So Linux's own driver works on this codec and controller.

## macOS 27.3 results (Anathema's AnathemaHDA with OpenBSD's azalia(4) codec code)

On sticks built with `M27_HDA=1`, the guest given two processors; levels measured on what leaves each jack:

| test | result |
|---|---|
| -12 dBFS, 440 Hz left and 550 Hz right | 440.000 and 550.000 Hz at -12.00 dBFS, each on its own side |
| formats | 24 bits at 44.1, 48, 96 and 192 kHz and 16 bits at 48 kHz: right pitch, -12.00 dBFS. 44.1 kHz/16 bits, 88.2 and 176.4 kHz had gaps in the last run; they were clean in a run before the branch was moved |
| volume | exact at 0, -20.25, -39.75 and -65.25 dB; mute is silent |
| headphones plugged in and out while playing | switch over and back; headphones at -30 dB give -42.00 dBFS, and the line out returns at its own volume |
| rear microphone, front microphone, line in | right pitch and level at the kernel's audio interface, also two at once and while playing |
| 5.1, S/PDIF | all six tones on the right jacks; S/PDIF at -12.00 dBFS |
| 60 starts and stops | the tone is clean afterwards |
| a chip that starts with coefficient 7 bit 1 set | -12.00 dBFS on the line out and sound on the headphones with the driver's fix, silent without it |

No panic in any run. What does not work there: apps record silence (tccd cannot identify any program on that system;
older than this driver), gaps in playback when a busy host stops the guest, and no sleep and wake. On the recording
of an ASUS PRIME Z490-A in the fork's `pc-clone` machine, the full macOS desktop played and recorded through this
codec (before the move onto the fork's base).

## Not covered

The inputs set to `host` (only `tone:` and `file:` were measured), System Settings' input level, HDMI, any real board.

**Real chips may differ.** The codec follows one board's recorded dump and what Linux expects; another board's
ALC1220 has other pin defaults and may need coefficients this model does not have.
