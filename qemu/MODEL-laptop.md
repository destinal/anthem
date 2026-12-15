# The laptop devices: battery, charger, lid, buttons, backlight, LPSS I2C and a touchpad

Commits `d4f2236`, `7d9d147`, `6236535`, `183b7dc`, `1843920`, `5bed088`, `5da3903` and `e56ccfd` of
[destinal/anthem-qemu](https://github.com/destinal/anthem-qemu/tree/anthem/v11.1.4) (its pull request #1). Devices that
make a q35 machine look like a laptop, each optional, their state changed while the guest runs. GPL-2.0-or-later.

| device | file | what the guest sees |
|---|---|---|
| `acpi-battery` | `hw/acpi/battery.c` | an ACPI battery (PNP0C0A, `_BIX`/`_BST`): charge, state, capacities, rates, voltage, cycles, warning levels; can be taken out |
| `acpi-ac-adapter` | `hw/acpi/ac-adapter.c` | the charger (ACPI0003); the battery's state follows it |
| `acpi-lid` | `hw/acpi/lid.c` | the lid switch (PNP0C0D) |
| `acpi-sleep-button` | `hw/acpi/lid.c` | a sleep button |
| `acpi-backlight` | `hw/acpi/backlight.c` | a built-in panel: `_BCL`, `_BCM` and `_BQC` on the display device, brightness keys, and a QMP event `ACPI_BACKLIGHT_CHANGE` when the guest changes the level |
| `intel-lpss-i2c` | `hw/i2c/intel_lpss_i2c.c` | an Intel LPSS ("Serial IO") I2C controller, as in Intel's chipsets since Skylake: a DesignWare core with the private registers at 0x200, no DMA, INTx only, D3; `device-id=` (default 8086:9d60, Sunrise Point-LP I2C0) |
| `i2c-hid-touchpad` | `hw/input/i2c-hid-touchpad.c` | a HID-over-I2C precision touchpad (ACPI `QEMU0050`, 0627:0050): five fingers, one click button, 110 x 70 mm, fed by QEMU's multitouch and mouse input; mouse mode until the guest asks for precision mode |

The ACPI devices share `hw/acpi/laptop.c` and need q35; at most one of each per machine. There is no embedded
controller, on purpose: a change reaches the guest at once through an ACPI `Notify`. QEMU's DesignWare I2C core
(`hw/i2c/designware_i2c.c`) also gets fixes a real driver needs: several transfers per enable, a restart before the
byte, the abort source cleared by its clear registers, the high-speed count registers.

## Properties and control

Every property can be given on the `-device` line and, unless it is start-only, changed at run time with QMP `qom-set`
on `/machine/peripheral/<id>`. A bad value is refused and changes nothing.

- `acpi-battery`: `charge` (0-100 %), `present`, `state` (`auto`, `charging`, `discharging`, `idle`; `auto` follows
  the adapter), read-only `status` and `time-remaining`, `design-capacity`, `full-capacity`, `discharge-rate`,
  `charge-rate`, `voltage`, `low-level`, `critical-level`, `cycles`; start-only `iobase`.
- `acpi-ac-adapter`: `online`. `acpi-lid`: `open`. `acpi-sleep-button`: `press` (a press and release). The power
  button is QEMU's own (`system_powerdown`).
- `acpi-backlight`: `brightness` (0-100 %), `key` (`up` or `down`: a key press the guest acts on), start-only
  `levels` (2-101) and `display` (the display device's id).
- `i2c-hid-touchpad`: read-only `mode` (`mouse` or `precision`), `button` (the pad pressed down); start-only
  `pointer` (also take QEMU's ordinary mouse input), `irq` (default 5), `address` (default 0x2c). Fingers are QMP
  `input-send-event` multitouch events, slots 0 to 4.

## Use with Anthem

`laptop=on` adds all of them, and `anthem laptop ID ...` (or the machine's Laptop page) shows and changes their state;
see "A laptop" in [../README.md](../README.md). The macOS side needs a stick with Anathema's laptop drivers
(`M27_LAPTOP`).

## Linux results (kernel 7.3.8, its standard drivers)

A kernel 7.3.8 with ACPI battery, AC, button and video, the DesignWare I2C platform driver, I2C-HID and
hid-multitouch; for the mouse-mode run the same kernel without hid-multitouch (`initcall_blacklist=mt_driver_init`), so
nobody asks for precision mode. q35, KVM, 2 CPUs, 384 MB, every device above on one machine, `-d guest_errors,unimp`.
The script (`run.py`) drives the devices over QMP and reads the guest's sysfs, `/proc/acpi` and input events over the
serial console; it is not in this repository. Last run 2026-12-15, on the branch of pull request #1 as merged, and
again on the branch of #4: every check below passed, in both modes, and QEMU's log stayed empty.

- **Battery and charger** (`BAT0`, `ADP0`): capacity 80, "Charging", energy_now 41600000, power_now 30000000, cycle
  count 120, adapter online, 20 minutes to full; unplugged: adapter 0, "Discharging", rate 9000000; charge 42 and 3
  ("Critical"); full on AC ("Full", model `full`); forced `idle` ("Not charging"); a new full capacity (energy_full
  40000000); taken out (only `ADP0` left) and put back; a charge of 101 refused with "charge must be between 0 and
  100".
- **Lid and buttons**: `/proc/acpi/button/lid` open, then closed; two "Lid Switch" input events; the sleep button as
  key 142, the power button (`system_powerdown`) as key 116.
- **Backlight** (video's `acpi_video0`, 21 levels): max 20, starting at 16; the guest sets 11, the device reads 55 %
  and QMP sends `ACPI_BACKLIGHT_CHANGE` with 55; the host sets 30 %, the guest reads 6; the keys up and down move it
  to 35 and 30.
- **Touchpad, precision mode**: i2c-hid finds `QEMU0050:00 0627:0050 Touchpad` behind `i2c_designware.0` at
  00:15.0, on IRQ 5; hid-multitouch switches it to precision mode; two fingers, finger motion and the click arrive as
  multitouch input events, and QEMU's mouse input arrives as a finger.
- **Touchpad, mouse mode**: after a reset it is in mouse mode again; one finger moves the pointer, two fingers scroll,
  a tap is a left click, a two-finger tap a right click.

So Linux's own drivers work on every one of these devices, live changes included.

## macOS 27.3 results (Anathema's laptop drivers)

AnathemaPlatform (battery, AC, lid, backlight), AnathemaI2CHID and AnathemaPS2, behind `M27_LAPTOP=1`; a desktop
machine with 4 CPUs and AnathemaFB on QEMU's stdvga, no USB input, on the model before it was moved onto the fork's
base:

- battery at several levels, charging, discharging and full, adapter in and out, in `pmset`; the battery in the menu
  bar, with time remaining (one to two minutes after the power source changes);
- lid closed and open in `ioreg` (`AppleClamshellState`);
- the panel as "Built-in Display" in System Settings; its backlight set from the host and by the keys, off and on with
  display sleep;
- the touchpad moving, clicking, tapping and scrolling (in mouse mode);
- the same with `anacpi_events=0`: battery, adapter and lid followed by polling.

What does not work there: the brightness slider in System Settings moves but does not reach the panel; no gestures
(switched to precision mode, macOS takes the reports and does nothing with them); a battery taken out disappears from
`ioreg` while `pmset` and the menu bar keep its last state; no driver takes the sleep and power buttons yet.

## Not covered

An embedded controller and `_Qxx` events (not modelled), a GPIO interrupt for the touchpad, several LPSS controllers
in one guest under Linux, the lid as a wake source (its `_PRW` is not in the fork yet; see
[MODEL-sleep.md](MODEL-sleep.md)).

**Real laptops differ.** These devices are written from the ACPI specification and from what Linux's drivers expect;
a real machine's firmware reaches the same information through an embedded controller and its own AML, which these
devices do not imitate.
