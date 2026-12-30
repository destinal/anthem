//! A machine's settings: the one list of them (`CATALOGUE`), from which `anthem set`'s checks, its
//! help, `anthem settings --json` and the window's settings pages all come. A setting that is not
//! in a machine's file has its default; `set KEY=default` (or an empty value) takes it out again.
//!
//! Values are kept as they are written on the command line: a number as a number, everything
//! else as text ("on"/"off" for a switch). A setting says what it needs of this computer and of
//! the guest (`needs`), and `qemu::plan` refuses a start where a need is not met, with the reason.

use crate::versions;
use anyhow::{bail, Result};
use serde_json::{json, Value};

/// What a setting's value is.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Int {
        min: i64,
        max: i64,
    },
    /// Memory: a number with M or G ("6G", "8192M").
    Size,
    /// One of these words, each with what it means.
    Choice(&'static [(&'static str, &'static str)]),
    OnOff,
    /// "1920x1080"
    Resolution,
    Text,
    /// A folder of this computer; empty: none.
    Folder,
    /// A file of this computer; empty: the default.
    File,
    /// Ports of this computer passed to the guest: "tcp:8080:80", several with commas.
    Forwards,
    /// A build of macOS Anthem can make sticks for (versions.rs), or "disk": the one on the machine's disk.
    Macos,
}

/// What a value other than the default needs to work.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Need {
    /// Anthem's own QEMU (build.sh): macOS finds a modern VirtIO device's capabilities only when
    /// they are linked in ascending order, which stock QEMU does not do.
    OwnQemu,
    /// Read and write access to /dev/udmabuf.
    Udmabuf,
    /// Write access to /dev/vhost-vsock.
    VhostVsock,
    /// The program virtiofsd.
    Virtiofsd,
    /// A QEMU with the devices of a laptop (laptop.rs `devices`).
    LaptopDevices,
    /// A driver on the machine's stick: its name.
    Driver(&'static str),
    /// A QEMU with virtio-gpu 3D (virtio-vga-gl with Venus: build.sh builds it with virglrenderer) and a
    /// Vulkan driver of this computer to give the guest (vulkan.rs).
    Venus,
}

pub struct Setting {
    pub key: &'static str,
    pub group: &'static str,
    pub label: &'static str,
    pub kind: Kind,
    pub default: &'static str,
    pub help: &'static str,
    /// (the value that has the need, the need); "*" is every value but the default.
    pub needs: &'static [(&'static str, Need)],
}

const ON: &str = "on";
const OFF: &str = "off";

pub const CATALOGUE: &[Setting] = &[
    Setting {
        key: "cpus",
        group: "System",
        label: "Processors",
        kind: Kind::Int { min: 1, max: 64 },
        default: "4",
        help: "How many processors the guest has.",
        needs: &[],
    },
    Setting {
        key: "priority",
        group: "System",
        label: "Priority on this computer",
        kind: Kind::Text,
        default: "default",
        help: "How QEMU's threads share this computer's processors with its other programs: a nice value from -20 (first) to 19 (last), 0 being normal. default: what anthem defaults priority=N says for every machine, else 0. Anthem starts QEMU so and keeps it so while it runs (ananicy-cpp's rule for QEMU sets 9 otherwise). Below 0 needs the right to raise priority (ulimit -e).",
        needs: &[],
    },
    Setting {
        key: "memory",
        group: "System",
        label: "Memory",
        kind: Kind::Size,
        default: "6G",
        help: "The guest's memory (4G at least for a desktop).",
        needs: &[],
    },
    Setting {
        key: "cpu",
        group: "System",
        label: "Processor model",
        kind: Kind::Text,
        default: "Haswell-noTSX,stepping=3",
        help: "QEMU's -cpu: the processor the guest is shown. The default is one macOS 27's kernel and Anathema's loader are known to start on; \"host\" passes this computer's own through.",
        needs: &[],
    },
    Setting {
        key: "macos",
        group: "System",
        label: "Stick made from",
        kind: Kind::Macos,
        default: "disk",
        help: "The build of macOS the machine's stick is made from: its kernel and Apple's kernel extensions (anthem stick ID build makes it). \"disk\" is the build of the system on the machine's disk, which is the pair Apple ships. Another build leaves the system on the disk as it is; it may not start.",
        needs: &[],
    },
    Setting {
        key: "disk_bus",
        group: "Storage",
        label: "Disk controller",
        kind: Kind::Choice(&[("virtio", "VirtIO block device (fastest)"), ("nvme", "NVMe")]),
        default: "virtio",
        help: "How the guest sees its system disk.",
        needs: &[("virtio", Need::OwnQemu)],
    },
    Setting {
        key: "disk_writes",
        group: "Storage",
        label: "What the guest writes",
        kind: Kind::Choice(&[("keep", "kept on the disk"), ("discard", "thrown away when the machine is switched off: every start is the same disk")]),
        default: "keep",
        help: "discard is for tests that must start from the same state each time.",
        needs: &[],
    },
    Setting {
        key: "stick_writable",
        group: "Storage",
        label: "The stick",
        kind: Kind::OnOff,
        default: OFF,
        help: "on: the machine starts from a writable copy of its stick (stick-writable.img in its folder; a reflink copy where the file system has them), so a system that runs from the stick keeps what it changes there across restarts, and stick.img stays as it was built. off: what the guest writes to the stick is thrown away at every stop. anthem tweak ID stick=fresh makes the copy again.",
        needs: &[],
    },
    Setting {
        key: "installer",
        group: "Storage",
        label: "Anathema's installer",
        kind: Kind::OnOff,
        default: ON,
        help: "For a machine made to be installed by hand: the installer is in a USB port. The machine starts from it while its disk is empty; off takes it out once macOS is installed.",
        needs: &[],
    },
    Setting {
        key: "gpu",
        group: "Display",
        label: "Graphics card",
        kind: Kind::Choice(&[
            ("std", "QEMU's standard VGA: ignores the resolution and displays settings (one display, its own modes)"),
            ("auto", "The fastest one this host and the guest can do: virtio-gpu with 3D acceleration, else virtio-gpu 2D"),
            ("virtio", "VirtIO GPU (several displays, no copy per frame)"),
            ("virtio-3d", "VirtIO GPU with 3D acceleration: Vulkan and Metal on the host's GPU (Venus)"),
        ]),
        default: "std",
        help: "auto (new machines from Anathema 0.2.0 on) chooses at each start and falls back to 2D, then to std; the run's log \
               says why. virtio needs AnathemaFB in the guest: Anathema 0.2.0 has it, a stick has to be built with it. virtio-3d \
               is the same GPU with Vulkan passed through to the host's GPU (Venus; gpu_vulkan says which driver), for macOS \
               guests with Anathema's Metal driver and Linux guests with Mesa's Venus. It needs Anthem's QEMU built with \
               virglrenderer (build.sh does) and qemu_window=off. A machine running with 3D can't be suspended: gpu=virtio can.",
        needs: &[
            ("virtio", Need::OwnQemu),
            ("virtio", Need::Driver("AnathemaFB (virtio-gpu)")),
            ("virtio-3d", Need::OwnQemu),
            ("virtio-3d", Need::Venus),
            ("virtio-3d", Need::Driver("AnathemaFB (virtio-gpu)")),
        ],
    },
    Setting {
        key: "gpu_priority",
        group: "Display",
        label: "GPU queue priority the guest may have",
        kind: Kind::Choice(&[
            ("normal", "normal: what any program of this computer gets"),
            ("high", "high and realtime where the guest asks (Venus's render server started with CAP_SYS_NICE)"),
        ]),
        default: "normal",
        help: "gpu=virtio-3d: whether the guest's Vulkan may have high-priority queues on this computer's graphics card (the driver grants them only to a process with CAP_SYS_NICE). high needs anthem install-qemu once (sudo): a root-owned launcher with that one capability, which starts only virglrenderer's render server; QEMU itself gets none. CAP_SYS_NICE also lets that process renice or real-time schedule any process of this computer (no file, network or root powers), and the guest's high-priority work goes before the desktop's.",
        needs: &[],
    },
    Setting {
        key: "gpu_vulkan",
        group: "Display",
        label: "Vulkan driver for 3D",
        kind: Kind::Choice(&[
            ("auto", "this computer's graphics card (NVIDIA, then AMD, then Intel)"),
            ("nvidia", "NVIDIA's"),
            ("amd", "AMD's"),
            ("intel", "Intel's"),
            ("lavapipe", "Mesa's lavapipe: the processor draws (slow, for tests)"),
        ]),
        default: "auto",
        help: "With gpu=virtio-3d: which of this computer's Vulkan drivers the guest gets (one: the guest takes the first \
               it is given). auto never gives it lavapipe.",
        needs: &[],
    },
    Setting {
        key: "displays",
        group: "Display",
        label: "Displays",
        kind: Kind::Int { min: 1, max: 8 },
        default: "1",
        help: "How many displays the VirtIO GPU has (gpu=virtio, virtio-3d). The pointer reaches the first one only, unless the machine has a relative mouse (input=virtio-mouse) and the pointer is grabbed.",
        needs: &[],
    },
    Setting {
        key: "resolution",
        group: "Display",
        label: "Resolution",
        kind: Kind::Resolution,
        default: "1920x1080",
        help: "The size each display starts with (gpu=virtio, virtio-3d).",
        needs: &[],
    },
    Setting {
        key: "gpu_blob",
        group: "Display",
        label: "Show guest memory directly",
        kind: Kind::OnOff,
        default: ON,
        help: "VirtIO GPU blob resources: the display shows the guest's own memory, with no copy per frame (gpu=virtio). Needs /dev/udmabuf. gpu=virtio-3d always has them (Venus needs them).",
        needs: &[],
    },
    Setting {
        key: "screen",
        group: "Display",
        label: "How the screen is shown",
        kind: Kind::Choice(&[
            ("native", "QEMU's D-Bus display: Anthem's window takes the picture straight from QEMU (gpu=virtio-3d: from the graphics card, nothing copied, a full-screen program's own frames shown as they are); the VNC socket stays"),
            ("vnc", "QEMU's VNC: the picture as pixels over the VNC socket (any QEMU)"),
        ]),
        default: "native",
        help: "native needs a QEMU with its D-Bus display (Anthem's own has it) and qemu_window=off; otherwise, and with screen=vnc, the screen is shown over VNC (the run's log says why). With gpu=virtio-3d the VNC socket is then served by Anthem from the same display; with gpu=virtio QEMU's own VNC stays beside it. gpu=std stays on VNC unless screen=native is set by name: QEMU sends its whole frames over the D-Bus display, which costs the window about twice what VNC does.",
        needs: &[],
    },
    Setting {
        key: "qemu_window",
        group: "Display",
        label: "QEMU's own window",
        kind: Kind::OnOff,
        default: OFF,
        help: "Also open QEMU's GTK window (one tab per display). The screen is in Anthem's window and on the machine's VNC socket either way. Not with gpu=virtio-3d (QEMU's window with 3D cannot share the screen with VNC).",
        needs: &[],
    },
    Setting {
        key: "input",
        group: "Input",
        label: "Keyboard and pointer",
        kind: Kind::Choice(&[
            ("usb", "USB keyboard and tablet"),
            ("virtio", "VirtIO keyboard and tablet"),
            ("virtio-mouse", "VirtIO keyboard, tablet and a relative mouse"),
            ("none", "none"),
        ]),
        default: "usb",
        help: "A tablet follows the pointer without a grab, on the first display. A relative mouse needs the pointer grabbed and reaches every display.",
        needs: &[("virtio", Need::OwnQemu), ("virtio-mouse", Need::OwnQemu)],
    },
    Setting {
        key: "network",
        group: "Network",
        label: "Network",
        kind: Kind::Choice(&[("user", "QEMU's own network: the guest reaches the internet through this computer"), ("none", "no network")]),
        default: "user",
        help: "With user, nothing outside this computer reaches the guest except through the forwarded ports.",
        needs: &[],
    },
    Setting {
        key: "nic",
        group: "Network",
        label: "Network card",
        kind: Kind::Choice(&[
            ("virtio", "VirtIO network device"),
            ("e1000e", "Intel 82574 (e1000e)"),
            ("i219", "Intel I219-LM, the LAN of Intel's desktop chipsets"),
            ("rtl8111", "Realtek RTL8111F/8168F gigabit"),
            ("rtl8111h", "Realtek RTL8111H/8168H gigabit"),
            ("rtl8125", "Realtek RTL8125B 2.5 gigabit"),
            ("i226", "Intel I226-V 2.5 gigabit"),
            ("i210", "Intel I210/I211 gigabit"),
            ("i350", "Intel I350 gigabit"),
            ("igb", "Intel 82576 gigabit (QEMU's own igb)"),
            ("i82579", "Intel 82579 (Sandy/Ivy Bridge chipset) gigabit"),
            ("aqc107", "Aquantia/Marvell AQC107 10 gigabit"),
            ("aqc113", "Aquantia/Marvell AQC113 10 gigabit"),
            ("bcm57766", "Broadcom BCM57766 gigabit"),
            ("ar8171", "Qualcomm Atheros AR8171 / Killer E2200 gigabit"),
            ("rtl8126", "Realtek RTL8126 5 gigabit"),
            ("x550", "Intel X550 10 gigabit"),
            ("x520", "Intel 82599/X520 10 gigabit (SFP+)"),
            ("rtl8153", "Realtek RTL8153 USB gigabit adapter"),
            ("rtl8156", "Realtek RTL8156 USB 2.5 gigabit adapter"),
            ("ax88179", "ASIX AX88179 USB gigabit adapter"),
            ("yukon", "Marvell Yukon-2 88E8057 gigabit"),
        ]),
        default: "virtio",
        help: "The card the guest sees. The cards marked \"being modelled\" are QEMU models in progress: their QEMU and drivers are built by hand until they are done (qemu/MODEL-*.md).",
        needs: &[
            ("virtio", Need::OwnQemu),
            ("i219", Need::OwnQemu),
            ("rtl8111", Need::OwnQemu),
            ("rtl8111h", Need::OwnQemu),
            ("rtl8125", Need::OwnQemu),
            ("i226", Need::OwnQemu),
            ("i210", Need::OwnQemu),
            ("i350", Need::OwnQemu),
            ("i82579", Need::OwnQemu),
            ("aqc107", Need::OwnQemu),
            ("aqc113", Need::OwnQemu),
            ("bcm57766", Need::OwnQemu),
            ("ar8171", Need::OwnQemu),
            ("rtl8126", Need::OwnQemu),
            ("x550", Need::OwnQemu),
            ("x520", Need::OwnQemu),
            ("rtl8153", Need::OwnQemu),
            ("rtl8156", Need::OwnQemu),
            ("ax88179", Need::OwnQemu),
            ("yukon", Need::OwnQemu),
            ("i219", Need::Driver("AnathemaGbE")),
            ("rtl8111", Need::Driver("the RTL8111 driver (M27_NET_RE)")),
            ("rtl8111h", Need::Driver("the RTL8111 driver (M27_NET_RE)")),
            ("rtl8125", Need::Driver("the RTL8125 driver (M27_NET_RGE)")),
            ("i226", Need::Driver("the I225/I226 driver (M27_NET_IGC)")),
            ("i210", Need::Driver("an I210/I211 driver (M27_NET_EM)")),
            ("i350", Need::Driver("the I210 driver, AnathemaEM (M27_NET_EM)")),
            ("igb", Need::Driver("the I210 driver, AnathemaEM (M27_NET_EM)")),
            ("i82579", Need::Driver("the Intel chipset LAN driver, AnathemaGbE")),
            ("aqc107", Need::Driver("an AQC107 driver: Apple's, or M27_NET_AQ")),
            ("aqc113", Need::Driver("the Aquantia driver (M27_NET_AQ)")),
            ("bcm57766", Need::Driver("a BCM57766 driver: Apple's, or M27_NET_BGE")),
            ("ar8171", Need::Driver("the AR816x/AR817x driver (M27_NET_ALC)")),
            ("rtl8126", Need::Driver("an RTL8126 driver: Apple's, or M27_NET_RGE")),
            ("x550", Need::Driver("the X550 driver (M27_NET_IX)")),
            ("x520", Need::Driver("the Intel 10G driver, AnathemaIX (M27_NET_IX)")),
            ("rtl8153", Need::Driver("Apple's RTL8153 drivers (M27_NET_URE)")),
            ("rtl8156", Need::Driver("Apple's RTL8153/8156 drivers (M27_NET_URE)")),
            ("ax88179", Need::Driver("the AX88179 driver (M27_NET_AXEN)")),
            ("yukon", Need::Driver("the Yukon driver (M27_NET_MSK)")),
        ],
    },
    Setting {
        key: "wifi",
        group: "Network",
        label: "Wi-Fi card",
        kind: Kind::Choice(&[("off", "none"), ("ax200", "an emulated Intel Wi-Fi 6 AX200, with simulated networks on the air"), ("ax201", "the same for the AX201 built into Intel laptop chipsets")]),
        default: "off",
        help: "For testing Wi-Fi drivers without a card. On the air: \"anathema-open\" (open) and \"anathema\" (WPA2, password \"anathema\"); behind them is a network of QEMU's own, as network=user. The stick gets Anathema's Wi-Fi driver with Intel's firmware, fetched from linux-firmware when the stick is built (qemu/MODEL.md).",
        needs: &[("ax200", Need::OwnQemu), ("ax200", Need::Driver("AnxWiFi80211")), ("ax201", Need::OwnQemu), ("ax201", Need::Driver("AnxWiFi80211 with the AX201"))],
    },
    Setting {
        key: "forward",
        group: "Network",
        label: "Forwarded ports",
        kind: Kind::Forwards,
        default: "",
        help: "Ports of this computer (on 127.0.0.1) passed to the guest: tcp:HOST:GUEST or udp:HOST:GUEST, several with commas (\"tcp:2222:22,tcp:8080:80\").",
        needs: &[],
    },
    Setting {
        key: "sound",
        group: "Sound",
        label: "Sound card",
        kind: Kind::Choice(&[("off", "none"), ("virtio", "VirtIO sound device"), ("hda", "Intel HD Audio: needs Anathema's driver (a system of the released installer has it)")]),
        default: "virtio",
        help: "Played through this computer's sound system (audio).",
        needs: &[("virtio", Need::OwnQemu)],
    },
    Setting {
        key: "audio",
        group: "Sound",
        label: "Played through",
        kind: Kind::Choice(&[("auto", "PipeWire, else PulseAudio, else nothing"), ("pipewire", "PipeWire"), ("pa", "PulseAudio"), ("none", "nothing: the guest has a card, no sound is heard"), ("wav", "a file: qemu.wav in the run folder, for tests (each start writes it anew)")]),
        default: "auto",
        help: "QEMU's audio backend.",
        needs: &[],
    },
    Setting {
        key: "laptop",
        group: "Laptop",
        label: "Laptop mode",
        kind: Kind::OnOff,
        default: OFF,
        help: "The machine is a laptop: a battery, a power adapter, a lid, a sleep button, a screen with a brightness of its own and a touchpad. All of it is changed while the machine runs, on its Laptop page or with anthem laptop. The stick is built for it (M27_LAPTOP). With gpu=virtio macOS takes the screen for a built-in display.",
        needs: &[("on", Need::LaptopDevices), ("on", Need::Driver("a stick built with M27_LAPTOP=1"))],
    },
    Setting {
        key: "laptop_battery",
        group: "Laptop",
        label: "Battery and power adapter",
        kind: Kind::OnOff,
        default: ON,
        help: "With laptop mode: a battery, and an adapter that can be plugged in and pulled out.",
        needs: &[],
    },
    Setting {
        key: "battery_design",
        group: "Laptop",
        label: "Battery's capacity when new",
        kind: Kind::Int { min: 1000, max: 1_000_000 },
        default: "57000",
        help: "In milliwatt-hours. 57000 is an ordinary laptop's battery.",
        needs: &[],
    },
    Setting {
        key: "battery_full",
        group: "Laptop",
        label: "Battery's capacity now",
        kind: Kind::Int { min: 1000, max: 1_000_000 },
        default: "52000",
        help: "In milliwatt-hours, when fully charged. Below the capacity when new, the battery is worn: macOS tells its condition from the two.",
        needs: &[],
    },
    Setting {
        key: "battery_cycles",
        group: "Laptop",
        label: "Battery's charge cycles",
        kind: Kind::Int { min: 0, max: 100_000 },
        default: "120",
        help: "How many times the battery was charged, as macOS is told.",
        needs: &[],
    },
    Setting {
        key: "laptop_lid",
        group: "Laptop",
        label: "Lid",
        kind: Kind::OnOff,
        default: ON,
        help: "With laptop mode: a lid that can be shut. macOS sees that it is shut and does not go to sleep for it yet.",
        needs: &[],
    },
    Setting {
        key: "laptop_backlight",
        group: "Laptop",
        label: "Backlight",
        kind: Kind::OnOff,
        default: ON,
        help: "With laptop mode: an ACPI backlight device. The guest sets the backlight level with the brightness keys; the brightness slider in macOS has no effect on it yet. The level is read-only on the host, and the display is dimmed to match.",
        needs: &[],
    },
    Setting {
        key: "laptop_touchpad",
        group: "Laptop",
        label: "Touchpad",
        kind: Kind::OnOff,
        default: ON,
        help: "With laptop mode: a touchpad beside the machine's keyboard and pointer, used from the Laptop page. With input=none it also takes the mouse over the machine's screen.",
        needs: &[],
    },
    Setting {
        key: "share",
        group: "Sharing",
        label: "Shared folder",
        kind: Kind::Folder,
        default: "",
        help: "A folder of this computer in the guest, over virtio-fs, mounted at /Volumes/<share_tag> once adb answers. Files the guest makes are yours here.",
        needs: &[("*", Need::OwnQemu), ("*", Need::Virtiofsd)],
    },
    Setting {
        key: "share_tag",
        group: "Sharing",
        label: "Its name in the guest",
        kind: Kind::Text,
        default: "host",
        help: "The shared folder's tag: mounted at /Volumes/<tag>.",
        needs: &[],
    },
    Setting {
        key: "vsock",
        group: "Sharing",
        label: "Sockets between host and guest (vsock)",
        kind: Kind::OnOff,
        default: OFF,
        help: "AF_VSOCK sockets with no network: this computer is CID 2, the guest the CID in its status.",
        needs: &[("on", Need::OwnQemu), ("on", Need::VhostVsock)],
    },
    Setting {
        key: "adb",
        group: "Debugging",
        label: "adb over a VirtIO console",
        kind: Kind::OnOff,
        default: ON,
        help: "A root shell, push and pull through the guest's nocry-adbd, whatever the network does; served on a port of this computer (status says which). NO AUTHENTICATION: whoever reaches that port is root in the guest; it is on 127.0.0.1 only.",
        needs: &[],
    },
    Setting {
        key: "iommu",
        group: "Hardware",
        label: "IOMMU (VT-d)",
        kind: Kind::OnOff,
        default: OFF,
        help: "Experimental, for testing in QEMU only. An Intel IOMMU (VT-d) in front of the PCI devices, which macOS then uses for every device: Apple's own Aquantia and Broadcom network drivers need that (Anathema's AnathemaAQ and AnathemaBGE do not). The stick is built for it (M27_VTD). Apple's VirtIO driver panics under VT-d, so the machine must have no VirtIO device: disk_bus=nvme sound=off input=usb gpu=std, a nic other than virtio, no shared folder; adb goes over the guest's network (network=user).",
        needs: &[("on", Need::Driver("a stick built with M27_VTD=1"))],
    },
    Setting {
        key: "pvpanic",
        group: "Debugging",
        label: "Kernel panics reported to QEMU",
        kind: Kind::OnOff,
        default: ON,
        help: "A pvpanic device: Apple's ApplePVPanic tells QEMU of a kernel panic, and the machine's status says \"panicked\".",
        needs: &[("on", Need::Driver("ApplePVPanic"))],
    },
    Setting {
        key: "on_panic",
        group: "Debugging",
        label: "After a kernel panic",
        kind: Kind::Choice(&[
            ("pause", "the guest is held still, for a look at it"),
            ("none", "the guest goes on (the kernel's own debugger, KDP)"),
            ("shutdown", "the machine is switched off"),
        ]),
        default: "pause",
        help: "What QEMU does when the guest reports a panic.",
        needs: &[],
    },
    Setting {
        key: "gdb",
        group: "Debugging",
        label: "QEMU's debugger stub",
        kind: Kind::OnOff,
        default: OFF,
        help: "gdb's remote protocol on the machine's gdb socket (status says where): the whole guest, kernel included, from its first instruction.",
        needs: &[],
    },
    Setting {
        key: "qemu",
        group: "Advanced",
        label: "QEMU program",
        kind: Kind::File,
        default: "",
        help: "Another qemu-system-x86_64 for this machine (a build of your own). Empty: Anthem's.",
        needs: &[],
    },
    Setting {
        key: "qemu_args",
        group: "Advanced",
        label: "More QEMU arguments",
        kind: Kind::Text,
        default: "",
        help: "Added at the end of QEMU's command line as they are, split at spaces (quotes keep a space): a device model of your own, a passed-through PCI device.",
        needs: &[],
    },
];

pub fn find(key: &str) -> Option<&'static Setting> {
    CATALOGUE.iter().find(|s| s.key == key)
}

/// "6G", "8192M", "6" (GiB) -> MiB.
pub fn size_mib(text: &str) -> Option<u64> {
    let t = text.trim();
    let (n, unit) = match t.chars().last()? {
        'G' | 'g' => (&t[..t.len() - 1], 1024),
        'M' | 'm' => (&t[..t.len() - 1], 1),
        c if c.is_ascii_digit() => (t, 1024),
        _ => return None,
    };
    n.trim().parse::<u64>().ok().map(|n| n * unit).filter(|m| *m > 0)
}

/// "1920x1080" -> (1920, 1080)
pub fn resolution(text: &str) -> Option<(u32, u32)> {
    let (w, h) = text.trim().split_once(['x', 'X'])?;
    let (w, h) = (w.parse().ok()?, h.parse().ok()?);
    ((320..=8192).contains(&w) && (200..=8192).contains(&h)).then_some((w, h))
}

/// "tcp:2222:22,udp:5000:5000" -> [("tcp", 2222, 22), ...]
pub fn forwards(text: &str) -> Result<Vec<(String, u16, u16)>> {
    let mut out = Vec::new();
    for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let f: Vec<&str> = part.split(':').collect();
        let ok = f.len() == 3 && (f[0] == "tcp" || f[0] == "udp");
        let ports = ok.then(|| Some((f[1].parse::<u16>().ok()?, f[2].parse::<u16>().ok()?))).flatten();
        match ports {
            Some((h, g)) if h > 0 && g > 0 => out.push((f[0].to_string(), h, g)),
            _ => bail!("\"{part}\" is not a forwarded port: tcp:HOST:GUEST or udp:HOST:GUEST (tcp:2222:22)"),
        }
    }
    Ok(out)
}

fn as_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Bool(true) => ON.to_string(),
        Value::Bool(false) => OFF.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// A value for `key` as given, checked: Ok(None) is the default (the key is taken out of the file).
pub fn check(key: &str, value: &Value) -> Result<Option<Value>> {
    let Some(s) = find(key) else {
        let near: Vec<&str> = CATALOGUE.iter().map(|s| s.key).filter(|k| k.contains(key) || key.contains(k)).collect();
        bail!(
            "there is no setting \"{key}\"{} (anthem settings lists them)",
            if near.is_empty() { String::new() } else { format!("; did you mean {}?", near.join(", ")) }
        );
    };
    let text = as_text(value);
    if text.is_empty() || text == "default" {
        return Ok(None);
    }
    if key == "priority" {
        return match text.parse::<i64>() {
            Ok(n) if (-20..=19).contains(&n) => Ok(Some(json!(n.to_string()))),
            _ => bail!("priority: a nice value from -20 to 19 (0 is normal), or default, not \"{text}\""),
        };
    }
    let v = match s.kind {
        Kind::Int { min, max } => match text.parse::<i64>() {
            Ok(n) if (min..=max).contains(&n) => json!(n),
            _ => bail!("{key}: a number from {min} to {max}, not \"{text}\""),
        },
        Kind::Size => match size_mib(&text) {
            Some(m) if m >= 1024 => json!(if m % 1024 == 0 { format!("{}G", m / 1024) } else { format!("{m}M") }),
            _ => bail!("{key}: memory as 6G or 8192M (1G at least), not \"{text}\""),
        },
        Kind::Choice(choices) => {
            if !choices.iter().any(|(c, _)| *c == text) {
                bail!("{key}: one of {}, not \"{text}\"", choices.iter().map(|(c, _)| *c).collect::<Vec<_>>().join(", "));
            }
            json!(text)
        }
        Kind::OnOff => match text.as_str() {
            "on" | "yes" | "true" | "1" => json!(ON),
            "off" | "no" | "false" | "0" => json!(OFF),
            _ => bail!("{key}: on or off, not \"{text}\""),
        },
        Kind::Resolution => match resolution(&text) {
            Some((w, h)) => json!(format!("{w}x{h}")),
            None => bail!("{key}: a size as 1920x1080, not \"{text}\""),
        },
        Kind::Forwards => {
            let f = forwards(&text)?;
            json!(f.iter().map(|(p, h, g)| format!("{p}:{h}:{g}")).collect::<Vec<_>>().join(","))
        }
        Kind::Folder => {
            if !std::path::Path::new(&text).is_dir() {
                bail!("{key}: \"{text}\" is not a folder of this computer");
            }
            json!(text)
        }
        Kind::File => {
            if !std::path::Path::new(&text).is_file() {
                bail!("{key}: there is no file \"{text}\"");
            }
            json!(text)
        }
        Kind::Text => json!(text),
        Kind::Macos if text == "disk" => json!(text),
        Kind::Macos => json!(versions::Version::named(&text)?.build),
    };
    Ok((as_text(&v) != s.default).then_some(v))
}

/// The value of `key` in a machine's settings, or its default.
pub fn text(settings: &Value, key: &str) -> String {
    match settings.get(key) {
        Some(v) if !v.is_null() => as_text(v),
        _ => find(key).map(|s| s.default.to_string()).unwrap_or_default(),
    }
}

pub fn int(settings: &Value, key: &str) -> i64 {
    text(settings, key).parse().unwrap_or(0)
}

pub fn on(settings: &Value, key: &str) -> bool {
    text(settings, key) == ON
}

/// What the values in `settings` need (`Setting::needs`), each once, with the setting that asks.
pub fn needs(settings: &Value) -> Vec<(Need, String)> {
    let mut out: Vec<(Need, String)> = Vec::new();
    for s in CATALOGUE {
        let v = text(settings, s.key);
        for (value, need) in s.needs {
            let asked = if *value == "*" { v != s.default } else { v == *value };
            if asked && !out.iter().any(|(n, _)| n == need) {
                out.push((*need, format!("{}={v}", s.key)));
            }
        }
    }
    out
}

/// What `macos` can be, each with what it means.
fn macos_choices() -> Vec<(String, String)> {
    let mut out = vec![("disk".to_string(), "the same as the system on its disk".to_string())];
    out.extend(
        versions::list().iter().filter(|v| !crate::release::is(&v.build)).map(|v| (v.build.clone(), format!("{}{}", v.label(), if v.tested() { "" } else { ", not booted yet" }))),
    );
    out
}

fn kind_json(k: &Kind) -> Value {
    match k {
        Kind::Int { min, max } => json!({"kind": "int", "min": min, "max": max}),
        Kind::Size => json!({"kind": "size"}),
        Kind::Choice(c) => json!({"kind": "choice", "choices": c.iter().map(|(v, w)| json!({"value": v, "means": w})).collect::<Vec<_>>()}),
        Kind::OnOff => json!({"kind": "onoff"}),
        Kind::Resolution => json!({"kind": "resolution"}),
        Kind::Text => json!({"kind": "text"}),
        Kind::Folder => json!({"kind": "folder"}),
        Kind::File => json!({"kind": "file"}),
        Kind::Forwards => json!({"kind": "forwards"}),
        // (a choice like the others for a window: which there are is only known now)
        Kind::Macos => {
            json!({"kind": "choice", "choices": macos_choices().iter().map(|(v, w)| json!({"value": v, "means": w})).collect::<Vec<_>>()})
        }
    }
}

fn need_words(n: &Need) -> String {
    match n {
        Need::OwnQemu => "Anthem's own QEMU (build.sh)".into(),
        Need::Udmabuf => "read and write access to /dev/udmabuf".into(),
        Need::VhostVsock => "write access to /dev/vhost-vsock".into(),
        Need::Virtiofsd => "the program virtiofsd".into(),
        Need::LaptopDevices => "a QEMU with Anthem's laptop devices (acpi-battery and others)".into(),
        Need::Driver(d) => format!("the driver {d} on the machine's stick"),
        Need::Venus => {
            "a QEMU with virtio-gpu 3D (build.sh builds it with virglrenderer) and a Vulkan driver for this computer's graphics card".into()
        }
    }
}

/// The name by which Anthem's helper (release.rs) stands among a system's drivers.
pub const HELPER: &str = "Anthem's helper";

/// The driver a value needs inside macOS, by the name its file has in Anathema's engine, on a system that engine made.
/// "" : no released system has one, or nobody has seen it work there. None: none is needed.
fn driver(key: &str, value: &str) -> Option<&'static str> {
    Some(match (key, value) {
        ("nic", "e1000e" | "i210" | "i350" | "igb") => "AnathemaEM",
        ("nic", "i219" | "i82579") => "AnathemaGbE",
        ("nic", "rtl8111" | "rtl8111h") => "AnathemaRE",
        ("nic", "rtl8125" | "rtl8126") => "AnathemaRGE",
        ("nic", "i226") => "AnathemaIGC",
        ("nic", "aqc107" | "aqc113") => "AnathemaAQ",
        ("nic", "bcm57766") => "AnathemaBGE",
        ("nic", "ar8171") => "AnathemaALC",
        ("nic", "x550" | "x520") => "AnathemaIX",
        ("nic", "yukon") => "AnathemaMSK",
        ("nic", "rtl8153" | "rtl8156" | "ax88179") => "",
        // (an engine takes the Wi-Fi driver only for a card in the computer it runs on, and Anthem fetches no card's firmware)
        ("wifi", "ax200" | "ax201") => "",
        ("gpu", "virtio" | "auto") | ("displays" | "gpu_blob", _) => "AnathemaFB",
        ("gpu", "virtio-3d") | ("gpu_priority" | "gpu_vulkan", _) => "AnathemaMetal",
        ("sound", "hda") => "AnathemaHDA",
        ("nic" | "disk_bus" | "sound", "virtio") | ("input", "virtio" | "virtio-mouse") | ("vsock", _) => "AppleVirtIO",
        ("adb" | "share" | "share_tag", _) => HELPER,
        ("pvpanic" | "on_panic", _) => "ApplePVPanic",
        // (both need a stick built for them; such a machine has none, and starts from its own disk)
        ("iommu" | "macos" | "stick_writable" | "laptop" | "battery_design" | "battery_full" | "battery_cycles", _) => "",
        (k, _) if k.starts_with("laptop_") => "",
        _ => return None,
    })
}

/// Whether a value can do anything in a machine whose system has these drivers (`release::machine_system`). A machine that
/// says nothing of its system is asked nothing.
pub fn offered(system: &Value, key: &str, value: &str) -> bool {
    let Some(have) = system["drivers"].as_array() else { return true };
    // (what is switched off needs no driver; the machine's own default never does)
    let quiet = matches!(value, "off" | "none" | "") && find(key).is_some_and(|s| !matches!(s.kind, Kind::Int { .. }));
    quiet || system["defaults"][key] == value || driver(key, value).is_none_or(|d| have.iter().any(|h| h == d))
}

/// What to write down for a value `check` took, in a machine of this system: None is the machine's own default. The
/// catalogue's default is written down where the machine has another (gpu=std where new machines have gpu=auto).
pub fn kept(system: &Value, key: &str, given: &Value, checked: Option<Value>) -> Option<Value> {
    let own = system["defaults"].get(key);
    let given = given.as_str().map_or_else(|| given.to_string(), |s| s.trim().to_string());
    let catalogue = find(key).is_some_and(|s| !given.is_empty() && s.default == given);
    checked.or_else(|| own.map(|d| if catalogue && offered(system, key, &given) { json!(given) } else { d.clone() }))
}

/// What each setting is by itself in a machine of this system, those `describe_for` leaves out too (one choice only): a
/// window that shows them says what they are.
pub fn defaults_of(system: &Value) -> Value {
    Value::Object(CATALOGUE.iter().map(|s| (s.key.to_string(), system["defaults"].get(s.key).cloned().unwrap_or_else(|| json!(s.default)))).collect())
}

/// `describe` for a machine: what its system has no driver for is not in it, and the defaults are those it was made with.
pub fn describe_for(system: &Value, settings: &Value) -> Value {
    let mut all = describe(Some(settings));
    if system["drivers"].is_array() {
        for s in all.as_array_mut().unwrap() {
            let (key, value) = (s["key"].as_str().unwrap_or("").to_string(), s["value"].as_str().unwrap_or("").to_string());
            if let Some(d) = system["defaults"].get(&key) {
                s["default"] = d.clone();
                s["is_default"] = json!(*d == value);
            }
            if let Some(c) = s["choices"].as_array_mut() {
                c.retain(|c| c["value"] == value || offered(system, &key, c["value"].as_str().unwrap_or("")));
            }
        }
        // (a setting with nothing to choose; one that is set all the same stays, so that it can be taken back)
        all.as_array_mut().unwrap().retain(|s| {
            let (key, value) = (s["key"].as_str().unwrap_or(""), s["value"].as_str().unwrap_or(""));
            let some = if s["kind"] == "choice" { s["choices"].as_array().is_some_and(|c| c.len() > 1) } else { driver(key, "on").is_none_or(|_| offered(system, key, "on")) };
            some || s["default"] != value
        });
    }
    all
}

/// The catalogue for a window or a script; with `settings`, each entry also has the machine's value.
pub fn describe(settings: Option<&Value>) -> Value {
    Value::Array(
        CATALOGUE
            .iter()
            .map(|s| {
                let mut v = kind_json(&s.kind);
                v["key"] = json!(s.key);
                v["group"] = json!(s.group);
                v["label"] = json!(s.label);
                v["default"] = json!(s.default);
                v["help"] = json!(s.help);
                v["needs"] = json!(s.needs.iter().map(|(value, n)| json!({"value": value, "needs": need_words(n)})).collect::<Vec<_>>());
                if let Some(set) = settings {
                    v["value"] = json!(text(set, s.key));
                    v["is_default"] = json!(set.get(s.key).is_none_or(Value::is_null));
                }
                v
            })
            .collect(),
    )
}

/// The catalogue as `anthem settings` prints it.
pub fn help_text() -> String {
    let mut out = String::new();
    let mut group = "";
    for s in CATALOGUE {
        if s.group != group {
            group = s.group;
            out.push_str(&format!("\n{group}\n"));
        }
        let values = match s.kind {
            Kind::Int { min, max } => format!("{min}..{max}"),
            Kind::Size => "6G, 8192M".into(),
            Kind::Choice(c) => c.iter().map(|(v, _)| *v).collect::<Vec<_>>().join("|"),
            Kind::OnOff => "on|off".into(),
            Kind::Resolution => "WxH".into(),
            Kind::Text => "TEXT".into(),
            Kind::Folder => "FOLDER".into(),
            Kind::File => "FILE".into(),
            Kind::Forwards => "tcp:HOST:GUEST,...".into(),
            Kind::Macos => macos_choices().iter().map(|(v, _)| v.clone()).collect::<Vec<_>>().join("|"),
        };
        let default = if s.default.is_empty() { "none".to_string() } else { s.default.to_string() };
        out.push_str(&format!("  {}={values}   (default: {default})\n      {}: {}\n", s.key, s.label, s.help));
        if let Kind::Choice(c) = s.kind {
            for (v, means) in c {
                out.push_str(&format!("        {v}: {means}\n"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A machine of the released system offers what does something there, and nothing else.
    #[test]
    fn only_what_the_system_has_a_driver_for_is_offered() {
        let system = json!({"drivers": ["AnathemaEM", "AnathemaRE", "AnathemaRGE", "AnathemaFB", "AnathemaHDA"],
            "defaults": {"adb": "off", "disk_bus": "nvme", "nic": "e1000e", "sound": "hda", "pvpanic": "off"}});
        let shown = describe_for(&system, &system["defaults"]);
        // (without AnathemaFB Standard VGA is the only card: not in the list, and still known)
        let bare = json!({"drivers": ["AnathemaEM"], "defaults": {"nic": "e1000e"}});
        assert!(!describe_for(&bare, &json!({})).as_array().unwrap().iter().any(|s| s["key"] == "gpu"));
        assert_eq!((defaults_of(&bare)["gpu"].as_str(), defaults_of(&bare)["nic"].as_str()), (Some("std"), Some("e1000e")));
        let find = |k: &str| shown.as_array().unwrap().iter().find(|s| s["key"] == k);
        let values = |k: &str| find(k).unwrap()["choices"].as_array().unwrap().iter().map(|c| c["value"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(values("nic"), ["e1000e", "rtl8111", "rtl8111h", "rtl8125", "i210", "i350", "igb", "rtl8126"]);
        assert_eq!(values("gpu"), ["std", "auto", "virtio"]);
        for gone in ["wifi", "laptop", "laptop_lid", "battery_cycles", "gpu_vulkan", "adb", "share", "vsock", "iommu", "disk_bus", "macos", "pvpanic"] {
            assert!(find(gone).is_none(), "{gone}");
        }
        for there in ["cpus", "memory", "network", "forward", "displays", "gpu", "input"] {
            assert!(find(there).is_some(), "{there}");
        }
        assert_eq!((&find("nic").unwrap()["default"], &find("nic").unwrap()["is_default"]), (&json!("e1000e"), &json!(true)));
        assert!(!offered(&system, "laptop", "on") && offered(&system, "laptop", "off") && offered(&system, "sound", "hda"));
        // a machine of another system is as it always was
        assert_eq!(describe_for(&Value::Null, &json!({})), describe(Some(&json!({}))));
    }

    /// gpu=std can be had where the machine's own default is gpu=auto, and "default" goes back to that.
    #[test]
    fn the_catalogues_default_can_be_chosen_over_the_machines() {
        let system = json!({"drivers": ["AnathemaFB"], "defaults": {"gpu": "auto", "nic": "e1000e"}});
        let set = |k: &str, v: &str| kept(&system, k, &json!(v), check(k, &json!(v)).unwrap());
        assert_eq!(set("gpu", "std"), Some(json!("std")));
        assert_eq!(set("gpu", "virtio"), Some(json!("virtio")));
        assert_eq!(set("gpu", "default"), Some(json!("auto")));
        assert_eq!(set("gpu", ""), Some(json!("auto")));
        // (no driver for the catalogue's own value: the machine's default stays)
        assert_eq!(set("nic", "virtio"), Some(json!("e1000e")));
        assert_eq!(kept(&Value::Null, "gpu", &json!("std"), None), None);
    }

    #[test]
    fn every_default_passes_its_own_check() {
        for s in CATALOGUE {
            if s.default.is_empty() {
                continue;
            }
            assert_eq!(check(s.key, &json!(s.default)).unwrap(), None, "{}", s.key);
        }
    }

    #[test]
    fn keys_are_there_once() {
        for (i, s) in CATALOGUE.iter().enumerate() {
            assert!(!CATALOGUE[..i].iter().any(|o| o.key == s.key), "{} twice", s.key);
        }
    }

    #[test]
    fn values_are_checked_and_put_in_one_form() {
        assert_eq!(check("memory", &json!("8192M")).unwrap(), Some(json!("8G")));
        assert_eq!(check("memory", &json!("6G")).unwrap(), None);
        assert_eq!(check("cpus", &json!("8")).unwrap(), Some(json!(8)));
        assert_eq!(check("cpus", &json!(8)).unwrap(), Some(json!(8)));
        assert!(check("cpus", &json!(0)).is_err());
        assert_eq!(check("vsock", &json!(true)).unwrap(), Some(json!("on")));
        assert_eq!(check("vsock", &json!("default")).unwrap(), None);
        assert_eq!(check("resolution", &json!("2560X1440")).unwrap(), Some(json!("2560x1440")));
        assert!(check("gpu", &json!("voodoo")).is_err());
        assert!(check("no_such", &json!(1)).is_err());
        assert_eq!(check("forward", &json!("tcp:2222:22, udp:53:53")).unwrap(), Some(json!("tcp:2222:22,udp:53:53")));
        assert!(check("forward", &json!("tcp:22")).is_err());
    }

    #[test]
    fn what_values_need() {
        let n = needs(&json!({"gpu": "virtio", "disk_bus": "nvme", "nic": "e1000e", "sound": "off", "input": "usb", "pvpanic": "off"}));
        assert!(n.iter().any(|(n, why)| *n == Need::OwnQemu && why == "gpu=virtio"), "{n:?}");
        let n = needs(&json!({"disk_bus": "nvme", "nic": "e1000e", "sound": "off", "pvpanic": "off"}));
        assert!(n.is_empty(), "{n:?}");
        let n = needs(&json!({"gpu": "virtio-3d", "disk_bus": "nvme", "nic": "e1000e", "sound": "off", "input": "usb", "pvpanic": "off"}));
        assert!(n.iter().any(|(n, why)| *n == Need::Venus && why == "gpu=virtio-3d"), "{n:?}");
        assert!(n.iter().any(|(n, _)| *n == Need::OwnQemu), "{n:?}");
        assert!(check("gpu_vulkan", &json!("lavapipe")).is_ok() && check("gpu_vulkan", &json!("virtio")).is_err());
    }
}
