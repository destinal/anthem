//! Made-up computers: a /sys, /proc and /dev in a folder of the test's own.

use super::*;
use std::os::unix::fs::symlink;

pub(crate) struct Tree {
    pub root: PathBuf,
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

const IDS: &str = "# made up\n8086  Intel Corporation\n\t15f3  Ethernet Controller I225-V\n\t\t8086 0000  a board\n\ta348  HD Audio\n10de  NVIDIA Corporation\n\t2484  GA104 [GeForce RTX 3070]\n\
C 00  Unclassified device\n\
C 01  Mass storage controller\n\t08  Non-Volatile memory controller\nC 02  Network controller\n\t00  Ethernet controller\nC 04  Multimedia controller\n\t03  Audio device\nC 06  Bridge\n\t01  ISA bridge\n";

impl Tree {
    /// A computer with its IOMMU on and nothing else.
    pub fn new(name: &str) -> Tree {
        let root = std::env::temp_dir().join(format!("anthem-hostdev-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let t = Tree { root };
        t.dir("sys/class/iommu/dmar0");
        t.dir("sys/bus/pci/devices");
        t.file("usr/share/hwdata/pci.ids", IDS);
        t.file("proc/self/limits", "Limit                     Soft Limit           Hard Limit           Units\nMax locked memory         8388608              8388608              bytes\n");
        t.file("proc/meminfo", "MemTotal:       16777216 kB\nMemAvailable:    8388608 kB\n");
        t
    }

    pub fn dir(&self, p: &str) {
        std::fs::create_dir_all(self.root.join(p)).unwrap();
    }

    pub fn file(&self, p: &str, text: &str) {
        self.dir(Path::new(p).parent().unwrap().to_str().unwrap());
        std::fs::write(self.root.join(p), text).unwrap();
    }

    /// A link as sysfs has them, to a folder that is made.
    pub fn link(&self, p: &str, to: &str) {
        self.dir(to);
        self.dir(Path::new(p).parent().unwrap().to_str().unwrap());
        let _ = std::fs::remove_file(self.root.join(p));
        symlink(self.root.join(to), self.root.join(p)).unwrap();
    }

    pub fn pci(&self, address: &str, id: &str, class: &str, group: Option<u32>, driver: &str) -> String {
        let dir = format!("sys/devices/pci0000:00/{address}");
        self.link(&format!("sys/bus/pci/devices/{address}"), &dir);
        let (v, d) = id.split_once(':').unwrap();
        self.file(&format!("{dir}/vendor"), &format!("0x{v}\n"));
        self.file(&format!("{dir}/device"), &format!("0x{d}\n"));
        self.file(&format!("{dir}/class"), &format!("0x{class}\n"));
        if let Some(g) = group {
            self.link(&format!("{dir}/iommu_group"), &format!("sys/kernel/iommu_groups/{g}"));
        }
        if !driver.is_empty() {
            self.link(&format!("{dir}/driver"), &format!("sys/bus/pci/drivers/{driver}"));
        }
        dir
    }

    /// A disk below a device, with one partition.
    pub fn disk(&self, below: &str, disk: &str, partition: &str) {
        let d = format!("{below}/host0/block/{disk}");
        self.link(&format!("sys/class/block/{disk}"), &d);
        self.link(&format!("sys/class/block/{partition}"), &format!("{d}/{partition}"));
        self.file(&format!("{d}/dev"), "8:0\n");
        self.file(&format!("{d}/{partition}/dev"), "8:1\n");
        self.file(&format!("{d}/{partition}/partition"), "1\n");
    }

    pub fn net(&self, below: &str, name: &str, up: bool) {
        self.link(&format!("sys/class/net/{name}"), &format!("{below}/net/{name}"));
        self.file(&format!("{below}/net/{name}/operstate"), if up { "up\n" } else { "down\n" });
    }

    pub fn usb(&self, port: &str, id: &str, name: &str, interface: &str, driver: &str) -> String {
        let dir = format!("sys/devices/pci0000:00/0000:00:14.0/usb1/{port}");
        self.link(&format!("sys/bus/usb/devices/{port}"), &dir);
        let (v, p) = id.split_once(':').unwrap();
        for (f, t) in [("idVendor", v), ("idProduct", p), ("product", name), ("busnum", "1"), ("devnum", "5"), ("speed", "480"), ("bDeviceClass", "00")] {
            self.file(&format!("{dir}/{f}"), t);
        }
        let i = format!("{dir}/{port}:1.0");
        self.file(&format!("{i}/bInterfaceClass"), &interface[0..2]);
        self.file(&format!("{i}/bInterfaceSubClass"), &interface[2..4]);
        self.file(&format!("{i}/bInterfaceProtocol"), &interface[4..6]);
        self.link(&format!("{i}/driver"), &format!("sys/bus/usb/drivers/{driver}"));
        i
    }

    pub fn input(&self, below: &str, n: &str, name: &str, keys: &str) {
        self.link(&format!("sys/class/input/{n}"), &format!("{below}/input/{n}"));
        self.file(&format!("{below}/input/{n}/name"), name);
        self.file(&format!("{below}/input/{n}/capabilities/key"), keys);
    }

    pub fn host(&self) -> Host {
        Host::at(&self.root)
    }

    fn one(&self, address: &str) -> Pci {
        self.host().pci().into_iter().find(|p| p.address == address).unwrap()
    }
}

fn codes(r: &[Reason]) -> Vec<&str> {
    r.iter().map(|r| r.code).collect()
}

const CARD: &str = "0000:03:00.0";

#[test]
fn a_card_nothing_speaks_against() {
    let t = Tree::new("free");
    t.pci(CARD, "8086:a348", "040300", Some(7), "snd_hda_intel");
    t.pci("0000:00:1c.0", "8086:0001", "060400", Some(7), "pcieport");
    let p = t.one(CARD);
    assert_eq!((p.name.as_str(), p.class_name.as_str()), ("Intel HD Audio", "Audio device"));
    assert_eq!((p.group, p.driver.as_deref()), (Some(7), Some("snd_hda_intel")));
    assert!(p.refused.is_empty() && p.warnings.is_empty() && p.with.is_empty(), "{p:?}");
}

#[test]
fn iommu_off_and_no_group() {
    let t = Tree::new("iommu");
    t.pci(CARD, "8086:a348", "040300", None, "snd_hda_intel");
    assert_eq!(codes(&t.one(CARD).refused), ["no-group"]);
    std::fs::remove_dir(t.root.join("sys/class/iommu/dmar0")).unwrap();
    let p = t.one(CARD);
    assert_eq!(codes(&p.refused), ["iommu-off"]);
    assert!(p.refused[0].text.contains("intel_iommu=on"));
}

#[test]
fn bridges_and_what_shares_a_group_with_one() {
    let t = Tree::new("bridge");
    t.pci("0000:00:1f.0", "8086:0685", "060100", Some(11), "");
    t.pci("0000:00:1f.3", "8086:a348", "040300", Some(11), "snd_hda_intel");
    assert_eq!(codes(&t.one("0000:00:1f.0").refused), ["bridge"]);
    let sound = t.one("0000:00:1f.3");
    assert_eq!(codes(&sound.refused), ["group"]);
    assert!(sound.refused[0].text.contains("0000:00:1f.0"));
}

#[test]
fn the_gpu_of_the_desktop() {
    let t = Tree::new("gpu");
    let gpu = t.pci("0000:01:00.0", "10de:2484", "030000", Some(1), "nouveau");
    t.pci("0000:01:00.1", "10de:228b", "040300", Some(1), "snd_hda_intel");
    t.link("sys/class/drm/card0", &format!("{gpu}/drm/card0"));
    t.link("sys/class/drm/card0-DP-1", &format!("{gpu}/drm/card0/card0-DP-1"));
    t.file(&format!("{gpu}/drm/card0/card0-DP-1/enabled"), "enabled\n");
    assert_eq!(codes(&t.one("0000:01:00.0").refused), ["display"]);
    // its sound function goes with it, so neither can
    assert_eq!(codes(&t.one("0000:01:00.1").refused), ["group"]);
    // dark, but a program has it open
    t.file(&format!("{gpu}/drm/card0/card0-DP-1/enabled"), "disabled\n");
    t.file("proc/812/comm", "kwin_wayland\n");
    t.dir("proc/812/fd");
    symlink("/dev/dri/card0", t.root.join("proc/812/fd/9")).unwrap();
    let p = t.one("0000:01:00.0");
    assert_eq!(codes(&p.refused), ["in-use"]);
    assert!(p.refused[0].text.contains("kwin_wayland (812)"));
    // nobody has it: the boot GPU is the user's to decide
    std::fs::remove_file(t.root.join("proc/812/fd/9")).unwrap();
    t.file(&format!("{gpu}/boot_vga"), "1\n");
    let p = t.one("0000:01:00.0");
    assert!(p.refused.is_empty());
    assert_eq!((codes(&p.warnings), p.with.clone()), (vec!["boot-vga"], vec!["0000:01:00.1".to_string()]));
}

#[test]
fn a_controller_whose_disk_the_host_uses() {
    let t = Tree::new("disk");
    let c = t.pci("0000:02:00.0", "1179:011a", "010802", Some(12), "nvme");
    t.disk(&c, "nvme0n1", "nvme0n1p1");
    let judged = || {
        let p = t.one("0000:02:00.0");
        (codes(&p.refused).join(","), codes(&p.warnings).join(","), p.refused.first().map(|r| r.text.clone()).unwrap_or_default())
    };
    assert_eq!(judged().1, "unmounted-disk");
    t.file("proc/self/mountinfo", "22 1 8:1 / / rw - ext4 /dev/nvme0n1p1 rw\n");
    let j = judged();
    assert!(j.0 == "disk" && j.2.contains("the host's system"), "{j:?}");
    // btrfs mounts under a number of its own, and names one of its devices
    t.file("proc/self/mountinfo", "22 1 0:31 / /home rw - btrfs /dev/nvme0n1p1 rw\n");
    assert!(judged().2.contains("mounted at /home"));
    t.file("proc/self/mountinfo", "22 1 0:31 / /home rw - btrfs /dev/sdz1 rw\n");
    t.dir("sys/fs/btrfs/0a1b/devices/nvme0n1p1");
    assert_eq!(judged().0, "disk");
    std::fs::remove_dir(t.root.join("sys/fs/btrfs/0a1b/devices/nvme0n1p1")).unwrap();
    assert_eq!(judged().0, "");
    t.file("proc/swaps", "Filename Type Size Used Priority\n/dev/nvme0n1p1 partition 1 0 -2\n");
    assert!(judged().2.contains("swap"));
    t.file("proc/swaps", "Filename Type Size Used Priority\n");
    t.dir(&format!("{c}/host0/block/nvme0n1/nvme0n1p1/holders/dm-0"));
    assert!(judged().2.contains("dm-0"));
}

#[test]
fn the_network_card_of_the_default_route() {
    let t = Tree::new("net");
    let c = t.pci(CARD, "8086:15f3", "020000", Some(13), "igc");
    t.net(&c, "enp3s0", true);
    assert_eq!(codes(&t.one(CARD).warnings), ["network"]);
    let route = |i: &str| {
        t.file("proc/net/route", &format!("Iface Destination Gateway Flags RefCnt Use Metric Mask MTU Window IRTT\n{i} 00000000 0144A8C0 0003 0 0 100 00000000 0 0 0\n"))
    };
    route("enp3s0");
    let p = t.one(CARD);
    assert_eq!(codes(&p.warnings), ["default-route"]);
    assert!(p.refused.is_empty());
    // over a bridge
    t.dir("sys/devices/virtual/net/br0/lower_enp3s0");
    t.link("sys/class/net/br0", "sys/devices/virtual/net/br0");
    route("br0");
    assert_eq!(codes(&t.one(CARD).warnings), ["default-route"]);
    // IPv6 only
    t.file("proc/net/route", "Iface\n");
    let zeros = "0".repeat(32);
    t.file("proc/net/ipv6_route", &format!("{zeros} 00 {zeros} 00 fe800000000000000000000000000001 00000064 00000001 00000000 00000003 enp3s0\n"));
    assert_eq!(codes(&t.one(CARD).warnings), ["default-route"]);
    assert!(open_warnings(&p.warnings, &["default-route".into()]).is_none());
    assert_eq!(open_warnings(&p.warnings, &["input".into()]).unwrap()["warnings"][0]["code"], "default-route");
}

#[test]
fn usb_devices_and_their_controller() {
    let t = Tree::new("usb");
    t.pci("0000:00:14.0", "8086:06ed", "0c0330", Some(4), "xhci_hcd");
    t.usb("1-3", "0403:6001", "USB serial", "ffffff", "ftdi_sio");
    let kbd = t.usb("1-4.2", "046d:c31c", "Keyboard K120", "030101", "usbhid");
    // (a real keyboard's bits)
    t.input(&kbd, "input5", "Keyboard K120", "1000000000007 ff9f207ac14057ff febeffdfffefffff fffffffffffffffe");
    let mouse = t.usb("1-5", "3938:1031", "Wireless Mouse", "030102", "usbhid");
    t.input(&mouse, "input6", "Wireless Mouse", "1f0000 0 0 0 0");
    let stick = t.usb("1-6", "0781:5581", "Ultra", "080650", "usb-storage");
    t.disk(&stick, "sda", "sda1");
    t.usb("1-7", "8087:0026", "", "e00101", "btusb");
    t.usb("1-8", "0403:6014", "In a VM", "ffffff", "usbfs");
    let all = t.host().usb();
    let of = |port: &str| all.iter().find(|u| u.port == port).unwrap();
    assert!(of("1-3").refused.is_empty() && of("1-3").warnings.is_empty());
    assert_eq!((of("1-3").node(), of("1-3").id()), ("001/005".into(), "0403:6001".into()));
    assert_eq!(codes(&of("1-4.2").warnings), ["input"]);
    assert!(of("1-4.2").warnings[0].text.contains("keyboard \"Keyboard K120\""));
    assert!(of("1-5").warnings[0].text.contains("mouse"));
    assert_eq!(codes(&of("1-6").warnings), ["unmounted-disk"]);
    assert_eq!(codes(&of("1-7").warnings), ["bluetooth"]);
    assert_eq!(codes(&of("1-8").refused), ["in-use"]);
    // a VM that has it open, its guest not that far yet: no usbfs to see
    t.file("proc/77/comm", "qemu-system-x86\n");
    t.dir("proc/77/fd");
    symlink("/dev/bus/usb/001/009", t.root.join("proc/77/fd/12")).unwrap();
    assert!(t.host().usb()[0].refused.is_empty());
    t.file("sys/devices/pci0000:00/0000:00:14.0/usb1/1-3/devnum", "9");
    let serial = t.host().usb().into_iter().find(|u| u.port == "1-3").unwrap();
    assert!(codes(&serial.refused) == ["in-use"] && serial.refused[0].text.contains("qemu-system-x86 (77)"), "{serial:?}");
    // the whole controller: keyboard and mouse, and the stick once mounted
    assert_eq!(codes(&t.one("0000:00:14.0").warnings), ["unmounted-disk", "input"]);
    t.file("proc/self/mountinfo", "22 1 8:1 / /run/media/stick rw - vfat /dev/sda1 rw\n");
    assert_eq!(codes(&t.host().usb().iter().find(|u| u.port == "1-6").unwrap().refused), ["disk"]);
    assert_eq!(codes(&t.one("0000:00:14.0").refused), ["disk"]);
}

#[test]
fn addresses_and_ports() {
    assert!(is_address("0000:03:00.0") && !is_address("0000:03:00.8") && !is_address("03:00.0") && !is_address("0000:03:00.0;"));
    assert!(is_port("1-4.2") && is_port("2-1") && !is_port("usb1") && !is_port("1-4:1.0") && !is_port("1-"));
    assert!(is_usb_id("0403:6001") && !is_usb_id("0403:600") && !is_usb_id("1-4"));
}
