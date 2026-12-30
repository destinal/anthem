//! The host's PCI and USB devices as a machine could be given them: what they are, and what speaks against it.
//!
//! Everything is read from /sys, /proc and /dev under a root folder, so that a made-up tree can stand in for a
//! computer in the tests. Nothing here changes anything: passthrough.rs does.
//!
//! A refusal (`refused`) is final: the host would lose its screen, its disk, or the kernel would not hand the device
//! over. A warning (`warnings`) is the user's to decide: they accept it by its code.

use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Where the host is read from: "/" but for the tests.
pub struct Host {
    root: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reason {
    pub code: &'static str,
    pub text: String,
}

fn reason(code: &'static str, text: impl Into<String>) -> Reason {
    Reason { code, text: text.into() }
}

fn reasons_json(r: &[Reason]) -> Value {
    r.iter().map(|r| json!({"code": r.code, "text": r.text})).collect()
}

#[derive(Clone, Debug)]
pub struct Pci {
    pub address: String,
    pub vendor: String,
    pub device: String,
    pub name: String,
    pub class: u32,
    pub class_name: String,
    pub group: Option<u32>,
    pub driver: Option<String>,
    /// The other devices of its IOMMU group that go with it.
    pub with: Vec<String>,
    pub refused: Vec<Reason>,
    pub warnings: Vec<Reason>,
}

#[derive(Clone, Debug)]
pub struct Usb {
    /// The bus and the ports down to it, the kernel's name for the place: "1-4.2".
    pub port: String,
    pub bus: u32,
    pub address: u32,
    pub vendor: String,
    pub product: String,
    pub name: String,
    pub speed: f64,
    pub class_name: &'static str,
    pub drivers: Vec<String>,
    pub refused: Vec<Reason>,
    pub warnings: Vec<Reason>,
}

/// "0000:03:00.0"
pub fn is_address(a: &str) -> bool {
    let b = a.as_bytes();
    b.len() == 12
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b':',
            10 => *c == b'.',
            11 => (b'0'..=b'7').contains(c),
            _ => c.is_ascii_digit() || (b'a'..=b'f').contains(c),
        })
}

/// "1-4.2"
pub fn is_port(p: &str) -> bool {
    p.split_once('-').is_some_and(|(bus, ports)| {
        let number = |t: &str| !t.is_empty() && t.len() < 4 && t.bytes().all(|c| c.is_ascii_digit());
        number(bus) && ports.split('.').all(number)
    })
}

/// "0403:6001"
pub fn is_usb_id(t: &str) -> bool {
    t.split_once(':').is_some_and(|(v, p)| [v, p].iter().all(|w| w.len() == 4 && w.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())))
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> =
        std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    v.sort();
    v
}

fn read(p: impl AsRef<Path>) -> String {
    std::fs::read_to_string(p).unwrap_or_default().trim().to_string()
}

fn hex(p: impl AsRef<Path>) -> u32 {
    u32::from_str_radix(read(p).trim_start_matches("0x"), 16).unwrap_or(0)
}

/// The last part of the path a link names ("../../bus/pci/drivers/igc": "igc").
fn link_name(p: impl AsRef<Path>) -> Option<String> {
    std::fs::read_link(p).ok()?.file_name().map(|n| n.to_string_lossy().to_string())
}

/// Whether the device at the end of this link hangs below the PCI or USB device of that name.
fn below(link: &Path, name: &str) -> bool {
    std::fs::canonicalize(link).is_ok_and(|p| p.components().any(|c| c.as_os_str() == name))
}

/// A number and its name in pci.ids or usb.ids: the vendor's line, then the device's under it.
fn ids_name(text: &str, vendor: &str, device: &str) -> (Option<String>, Option<String>) {
    let mut lines = text.lines();
    let Some(v) = lines.by_ref().find_map(|l| l.strip_prefix(vendor).and_then(|r| r.strip_prefix("  "))) else { return (None, None) };
    let d = lines
        .take_while(|l| l.starts_with('\t') || l.starts_with('#'))
        .find_map(|l| l.strip_prefix('\t').and_then(|r| r.strip_prefix(device)).and_then(|r| r.strip_prefix("  ")));
    (Some(v.to_string()), d.map(str::to_string))
}

/// "Intel Corporation" and such, without what says nothing.
fn short_vendor(v: &str) -> String {
    let mut v = v.split(" [").next().unwrap_or(v).to_string();
    for tail in [" Corporation", " Corp.", " Co., Ltd.", ", Inc.", " Inc.", " Semiconductor", " Technology"] {
        v = v.replace(tail, "");
    }
    v.trim_end_matches(',').to_string()
}

const STORAGE: &str = "disk";

impl Default for Host {
    fn default() -> Host {
        Host { root: PathBuf::from("/") }
    }
}

impl Host {
    pub fn at(root: &Path) -> Host {
        Host { root: root.to_path_buf() }
    }

    fn path(&self, p: &str) -> PathBuf {
        self.root.join(p.trim_start_matches('/'))
    }

    fn ids(&self, file: &str) -> String {
        ["usr/share/hwdata", "usr/share/misc", "usr/share"]
            .iter()
            .find_map(|d| std::fs::read(self.root.join(d).join(file)).ok())
            .map(|b| String::from_utf8_lossy(&b).to_string())
            .unwrap_or_default()
    }

    pub fn iommu_on(&self) -> bool {
        !names_in(&self.path("sys/class/iommu")).is_empty()
    }

    /// The most memory this program and what it starts may lock, in bytes; None: no limit.
    pub fn locked_limit(&self) -> Option<u64> {
        let t = read(self.path("proc/self/limits"));
        let l = t.lines().find_map(|l| l.strip_prefix("Max locked memory"))?;
        l.split_whitespace().next().and_then(|w| w.parse().ok())
    }

    /// A value of /proc/meminfo in bytes.
    pub fn memory(&self, key: &str) -> Option<u64> {
        let t = read(self.path("proc/meminfo"));
        let l = t.lines().find_map(|l| l.strip_prefix(key).and_then(|r| r.strip_prefix(':')))?;
        l.split_whitespace().next().and_then(|w| w.parse::<u64>().ok()).map(|k| k << 10)
    }

    pub fn driver(&self, address: &str) -> Option<String> {
        link_name(self.path("sys/bus/pci/devices").join(address).join("driver"))
    }

    pub fn group(&self, address: &str) -> Option<u32> {
        link_name(self.path("sys/bus/pci/devices").join(address).join("iommu_group"))?.parse().ok()
    }

    /// The programs that have one of these files of /dev open, as "name (pid)": this user's, others' can't be read.
    pub fn holders(&self, files: &[String]) -> Vec<String> {
        let mut found = Vec::new();
        for pid in names_in(&self.path("proc")).into_iter().filter(|n| n.bytes().all(|c| c.is_ascii_digit())) {
            let dir = self.path("proc").join(&pid);
            let has = std::fs::read_dir(dir.join("fd"))
                .into_iter()
                .flatten()
                .flatten()
                .any(|f| std::fs::read_link(f.path()).is_ok_and(|t| files.iter().any(|w| t == Path::new(w))));
            if has {
                found.push(format!("{} ({pid})", read(dir.join("comm"))));
            }
        }
        found
    }

    /// The USB device files ("001/005") a QEMU of this user has open, with its "name (pid)". Its interfaces show the
    /// driver usbfs only once the guest has configured the device.
    fn usb_of_vms(&self) -> Vec<(String, String)> {
        let mut found = Vec::new();
        for pid in names_in(&self.path("proc")).into_iter().filter(|n| n.bytes().all(|c| c.is_ascii_digit())) {
            let dir = self.path("proc").join(&pid);
            let name = read(dir.join("comm"));
            if !name.starts_with("qemu") {
                continue;
            }
            for f in std::fs::read_dir(dir.join("fd")).into_iter().flatten().flatten() {
                let file = std::fs::read_link(f.path()).unwrap_or_default();
                if let Some(node) = file.to_str().and_then(|t| t.strip_prefix("/dev/bus/usb/")) {
                    found.push((node.to_string(), format!("{name} ({pid})")));
                }
            }
        }
        found
    }

    // ---- what the host needs a device for

    /// The network interfaces a default route goes over, with what a bridge, bond, VLAN or tunnel is made of.
    fn routed(&self) -> BTreeSet<String> {
        let mut open: Vec<String> = Vec::new();
        for l in read(self.path("proc/net/route")).lines().skip(1) {
            let w: Vec<&str> = l.split_whitespace().collect();
            if w.len() > 7 && w[1] == "00000000" && w[7] == "00000000" {
                open.push(w[0].to_string());
            }
        }
        for l in read(self.path("proc/net/ipv6_route")).lines() {
            let w: Vec<&str> = l.split_whitespace().collect();
            // (the kernel keeps an "unreachable" default on lo)
            if w.len() > 9 && w[0].bytes().all(|c| c == b'0') && w[1] == "00" && w[9] != "lo" {
                open.push(w[9].to_string());
            }
        }
        let mut all = BTreeSet::new();
        while let Some(i) = open.pop() {
            for n in names_in(&self.path("sys/class/net").join(&i)) {
                open.extend(n.strip_prefix("lower_").filter(|l| !all.contains(*l)).map(str::to_string));
            }
            all.insert(i);
        }
        all
    }

    /// The disks and partitions (by name: "nvme0n1p2") the host has in use, each with how.
    fn disks_in_use(&self) -> Vec<(String, String)> {
        let block = self.path("sys/class/block");
        let mut used: Vec<(String, String)> = Vec::new();
        let numbers: Vec<(String, String)> = names_in(&block).into_iter().map(|n| (read(block.join(&n).join("dev")), n)).collect();
        let base = |p: &str| Path::new(p).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        for l in read(self.path("proc/self/mountinfo")).lines() {
            let w: Vec<&str> = l.split_whitespace().collect();
            let Some(dash) = w.iter().position(|x| *x == "-") else { continue };
            if w.len() < 5 || dash + 2 >= w.len() {
                continue;
            }
            let how = if w[4] == "/" { "holds the host's system".to_string() } else { format!("is mounted at {}", w[4]) };
            if let Some((_, n)) = numbers.iter().find(|(d, _)| d == w[2]) {
                used.push((n.clone(), how.clone()));
            }
            // (btrfs and others mount under a number of their own: the source names the device, or several, "a:b")
            for s in w[dash + 2].split(':').filter(|s| s.starts_with("/dev/")) {
                let real = std::fs::canonicalize(self.path(s)).map(|p| p.to_string_lossy().to_string()).unwrap_or(s.to_string());
                used.push((base(&real), how.clone()));
            }
        }
        for l in read(self.path("proc/swaps")).lines().skip(1) {
            if let Some(s) = l.split_whitespace().next().filter(|s| s.starts_with("/dev/")) {
                used.push((base(s), "is the host's swap".into()));
            }
        }
        // every device of a mounted btrfs, of which the mount names only one
        for fs in names_in(&self.path("sys/fs/btrfs")) {
            for d in names_in(&self.path("sys/fs/btrfs").join(&fs).join("devices")) {
                used.push((d, "belongs to a mounted btrfs file system".into()));
            }
        }
        for (_, n) in &numbers {
            if let Some(h) = names_in(&block.join(n).join("holders")).first() {
                used.push((n.clone(), format!("belongs to {h} (LVM, RAID or encryption)")));
            }
        }
        used
    }

    /// Of the disks below the device: refused when one is in use, else a warning.
    fn judge_disks(&self, name: &str, refused: &mut Vec<Reason>, warnings: &mut Vec<Reason>) {
        let block = self.path("sys/class/block");
        let mine: Vec<String> = names_in(&block).into_iter().filter(|n| below(&block.join(n), name)).collect();
        if mine.is_empty() {
            return;
        }
        if let Some((d, how)) = self.disks_in_use().into_iter().find(|(d, _)| mine.contains(d)) {
            refused.push(reason(STORAGE, format!("Its disk {d} {how}.")));
            return;
        }
        let whole: Vec<&str> = mine.iter().filter(|n| !block.join(n).join("partition").exists()).map(String::as_str).collect();
        warnings.push(reason(
            "unmounted-disk",
            format!("The guest gets full write access to {}, which the host has not mounted.", whole.join(", ")),
        ));
    }

    fn judge_network(&self, name: &str, warnings: &mut Vec<Reason>) {
        let net = self.path("sys/class/net");
        let routed = self.routed();
        for i in names_in(&net).into_iter().filter(|i| below(&net.join(i), name)) {
            if routed.contains(&i) {
                warnings.push(reason("default-route", format!("{i} carries the host's default route: the host loses its network connection.")));
            } else if read(net.join(&i).join("operstate")) == "up" {
                warnings.push(reason("network", format!("{i} is up: the host loses this network connection.")));
            }
        }
    }

    /// The keyboards and mice below the device, as the kernel names them.
    fn judge_input(&self, name: &str, warnings: &mut Vec<Reason>) {
        let input = self.path("sys/class/input");
        let mut found = BTreeSet::new();
        for n in names_in(&input).into_iter().filter(|n| n.starts_with("input") && below(&input.join(n), name)) {
            // (keys: a keyboard has the letters, bits 16 to 50; a mouse or touchpad moves, and has its first button, 0x110)
            let words: Vec<u64> =
                read(input.join(&n).join("capabilities/key")).split_whitespace().rev().map(|w| u64::from_str_radix(w, 16).unwrap_or(0)).collect();
            let bit = |i: usize| words.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 == 1);
            let what = match (bit(30) && bit(44), bit(0x110)) {
                (true, _) => "keyboard",
                (_, true) => "mouse",
                _ => continue,
            };
            found.insert(format!("{what} \"{}\"", read(input.join(&n).join("name"))));
        }
        if !found.is_empty() {
            let list = found.into_iter().collect::<Vec<_>>().join(", ");
            warnings.push(reason("input", format!("The host loses its {list}.")));
        }
    }

    fn judge_display(&self, address: &str, refused: &mut Vec<Reason>, warnings: &mut Vec<Reason>) {
        let drm = self.path("sys/class/drm");
        let mine: Vec<String> = names_in(&drm).into_iter().filter(|n| below(&drm.join(n), address)).collect();
        let lit = mine.iter().find(|n| read(drm.join(n).join("enabled")) == "enabled");
        let nodes: Vec<String> = mine.iter().filter(|n| !n.contains('-')).map(|n| format!("/dev/dri/{n}")).collect();
        if let Some(c) = lit {
            let output = c.split_once('-').map(|(_, o)| o).unwrap_or(c);
            refused.push(reason("display", format!("This GPU drives the host's display (output {output}).")));
            return;
        }
        let who = if nodes.is_empty() { Vec::new() } else { self.holders(&nodes) };
        if !who.is_empty() {
            refused.push(reason("in-use", format!("This GPU is in use on the host by {}.", who.join(", "))));
            return;
        }
        let dir = self.path("sys/bus/pci/devices").join(address);
        if read(dir.join("boot_vga")) == "1" && link_name(dir.join("driver")).is_some_and(|d| d != "vfio-pci") {
            warnings.push(reason("boot-vga", "This is the host's boot GPU: the host's console has no output while it is attached."));
        }
    }

    // ---- PCI

    pub fn pci(&self) -> Vec<Pci> {
        let dir = self.path("sys/bus/pci/devices");
        let ids = self.ids("pci.ids");
        let classes = ids.split_once("\nC 00").map(|(_, c)| format!("C 00{c}")).unwrap_or_default();
        let iommu = self.iommu_on();
        let mut all: Vec<Pci> = names_in(&dir)
            .into_iter()
            .filter(|a| is_address(a))
            .map(|address| {
                let d = dir.join(&address);
                let word = |f: &str| format!("{:04x}", hex(d.join(f)));
                let (vendor, device, class) = (word("vendor"), word("device"), hex(d.join("class")));
                let (v, n) = ids_name(&ids, &vendor, &device);
                let (base, sub) = ids_name(&classes, &format!("C {:02x}", class >> 16), &format!("{:02x}", class >> 8 & 0xff));
                let class_name = sub.or(base).unwrap_or_else(|| format!("PCI device of class {:04x}", class >> 8));
                let name = match (v, n) {
                    (Some(v), Some(n)) => format!("{} {n}", short_vendor(&v)),
                    (Some(v), None) => format!("{} {class_name} {vendor}:{device}", short_vendor(&v)),
                    _ => format!("{class_name} {vendor}:{device}"),
                };
                let (mut refused, mut warnings) = (Vec::new(), Vec::new());
                if class >> 16 == 6 {
                    refused.push(reason("bridge", format!("{class_name}: a bridge is part of the host's chipset and can't be passed through.")));
                } else {
                    if class >> 16 == 3 {
                        self.judge_display(&address, &mut refused, &mut warnings);
                    }
                    self.judge_disks(&address, &mut refused, &mut warnings);
                    self.judge_network(&address, &mut warnings);
                    self.judge_input(&address, &mut warnings);
                    if hex(d.join("sriov_numvfs")) > 0 {
                        refused.push(reason("in-use", "Its SR-IOV virtual functions are enabled on the host."));
                    }
                }
                Pci { group: self.group(&address), driver: self.driver(&address), address, vendor, device, name, class, class_name, with: Vec::new(), refused, warnings }
            })
            .collect();
        let alone = all.clone();
        for p in all.iter_mut() {
            if !iommu {
                p.refused.insert(
                    0,
                    reason("iommu-off", "The IOMMU is off: enable VT-d (Intel) or AMD-Vi (AMD) in the firmware setup; on Intel add intel_iommu=on to the kernel command line."),
                );
                continue;
            }
            let Some(group) = p.group else {
                p.refused.push(reason("no-group", "The device has no IOMMU group: the kernel can't isolate it."));
                continue;
            };
            for o in alone.iter().filter(|o| o.group == Some(group) && o.address != p.address) {
                // (host bridges and PCIe ports stay with the host: the kernel allows them in a group it hands over)
                let stays = o.class >> 8 == 0x0604 || o.class >> 8 == 0x0600;
                if stays && o.driver.as_deref().is_none_or(|d| d == "pcieport") {
                    continue;
                }
                p.with.push(o.address.clone());
                if p.class >> 16 == 6 {
                    continue;
                }
                if let Some(r) = o.refused.first() {
                    p.refused.push(reason("group", format!("IOMMU group {group} also contains {} ({}). {}", o.name, o.address, r.text)));
                }
                p.warnings.extend(o.warnings.iter().map(|w| reason(w.code, format!("{} ({}), same IOMMU group: {}", o.name, o.address, w.text))));
            }
        }
        all
    }

    // ---- USB

    pub fn usb(&self) -> Vec<Usb> {
        let dir = self.path("sys/bus/usb/devices");
        let ids = self.ids("usb.ids");
        let vms = self.usb_of_vms();
        names_in(&dir)
            .into_iter()
            .filter(|n| is_port(n))
            .filter_map(|port| {
                let d = dir.join(&port);
                let class = hex(d.join("bDeviceClass"));
                if class == 9 {
                    return None; // (a hub: its devices are what one passes through)
                }
                let faces: Vec<PathBuf> = names_in(&d).into_iter().filter(|n| n.starts_with(&format!("{port}:"))).map(|n| d.join(n)).collect();
                let kinds: Vec<u32> = faces
                    .iter()
                    .map(|f| hex(f.join("bInterfaceClass")) << 16 | hex(f.join("bInterfaceSubClass")) << 8 | hex(f.join("bInterfaceProtocol")))
                    .collect();
                let mut drivers: Vec<String> = faces.iter().filter_map(|f| link_name(f.join("driver"))).collect();
                drivers.dedup();
                let (vendor, product) = (read(d.join("idVendor")), read(d.join("idProduct")));
                let (v, p) = ids_name(&ids, &vendor, &product);
                let made = Some(read(d.join("manufacturer"))).filter(|t| !t.is_empty()).or(v.map(|v| short_vendor(&v)));
                let what = Some(read(d.join("product"))).filter(|t| !t.is_empty()).or(p);
                let name = match (made, what) {
                    (Some(m), Some(w)) if w.starts_with(&m) => w,
                    (Some(m), Some(w)) => format!("{m} {w}"),
                    (Some(m), None) => format!("{m} USB device {vendor}:{product}"),
                    (None, Some(w)) => w,
                    _ => format!("USB device {vendor}:{product}"),
                };
                let has = |c: u32| kinds.iter().any(|k| k >> 16 == c);
                let bluetooth = class == 0xe0 || kinds.contains(&0xe00101);
                let class_name = match () {
                    _ if bluetooth => "Bluetooth",
                    _ if has(8) => "Mass storage",
                    _ if has(0xe) => "Video",
                    _ if has(1) => "Audio",
                    _ if has(3) => "HID",
                    _ if has(7) => "Printer",
                    _ if has(0xb) => "Smart card",
                    _ if has(2) || has(0xa) => "Communications",
                    _ if has(6) => "Still image",
                    _ => "USB device",
                };
                let (mut refused, mut warnings) = (Vec::new(), Vec::new());
                self.judge_disks(&port, &mut refused, &mut warnings);
                self.judge_network(&port, &mut warnings);
                self.judge_input(&port, &mut warnings);
                if bluetooth && drivers.iter().any(|d| d != "usbfs") {
                    warnings.push(reason("bluetooth", "The host loses this Bluetooth adapter and what is connected over it."));
                }
                let number = |f: &str| read(d.join(f)).parse::<u32>().unwrap_or(0);
                let node = format!("{:03}/{:03}", number("busnum"), number("devnum"));
                if let Some((_, who)) = vms.iter().find(|(n, _)| *n == node) {
                    refused.push(reason("in-use", format!("Another VM has the device: {who}.")));
                } else if drivers.iter().any(|d| d == "usbfs") {
                    refused.push(reason("in-use", "Another program or VM has the device open (usbfs)."));
                }
                Some(Usb {
                    bus: read(d.join("busnum")).parse().unwrap_or(0),
                    address: read(d.join("devnum")).parse().unwrap_or(0),
                    speed: read(d.join("speed")).parse().unwrap_or(0.0),
                    port,
                    vendor,
                    product,
                    name,
                    class_name,
                    drivers,
                    refused,
                    warnings,
                })
            })
            .collect()
    }
}

impl Pci {
    pub fn json(&self) -> Value {
        json!({
            "address": self.address, "name": self.name, "vendor": self.vendor, "device": self.device,
            "class": self.class_name, "class_code": format!("{:06x}", self.class), "group": self.group, "driver": self.driver,
            "group_with": self.with, "refused": reasons_json(&self.refused), "warnings": reasons_json(&self.warnings),
        })
    }
}

impl Usb {
    pub fn id(&self) -> String {
        format!("{}:{}", self.vendor, self.product)
    }

    /// Its file in /dev/bus/usb: "001/005".
    pub fn node(&self) -> String {
        format!("{:03}/{:03}", self.bus, self.address)
    }

    pub fn json(&self) -> Value {
        json!({
            "port": self.port, "bus": self.bus, "address": self.address, "vendor": self.vendor, "product": self.product,
            "name": self.name, "speed_mbps": self.speed, "class": self.class_name, "drivers": self.drivers,
            "refused": reasons_json(&self.refused), "warnings": reasons_json(&self.warnings),
        })
    }
}

/// The warnings the user has not accepted yet; an error's JSON for them, None when there are none.
pub fn open_warnings(warnings: &[Reason], accepted: &[String]) -> Option<Value> {
    let open: Vec<Reason> = warnings.iter().filter(|w| !accepted.iter().any(|a| a == w.code)).cloned().collect();
    (!open.is_empty()).then(|| {
        let text: Vec<&str> = open.iter().map(|w| w.text.as_str()).collect();
        json!({"ok": false, "error": text.join(" "), "warnings": reasons_json(&open)})
    })
}

pub fn refusal(refused: &[Reason]) -> Option<Value> {
    (!refused.is_empty()).then(|| {
        let text: Vec<&str> = refused.iter().map(|w| w.text.as_str()).collect();
        json!({"ok": false, "error": text.join(" "), "refused": reasons_json(refused)})
    })
}

#[cfg(test)]
pub(crate) mod tests;
