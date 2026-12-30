//! This computer, checked before a first machine: `anthem doctor`, and the first step of the
//! window's set-up. Each check says what it found and why it matters; nothing here changes the
//! computer.
//!
//! Gathering (`gather`: files, programs) is kept apart from judging (`judge`: facts in, checks
//! out), so that the levels can be tested from made-up facts.

use crate::paths;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The QEMU release build.sh builds (its QEMU_TAG; a test keeps the two in step).
pub const QEMU_VERSION: &str = "11.1.4";

/// How a check came out. Only `Stop` keeps a machine from running.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Ok,
    Info,
    Warn,
    Stop,
}

impl Level {
    pub fn word(self) -> &'static str {
        match self {
            Level::Ok => "ok",
            Level::Info => "info",
            Level::Warn => "warn",
            Level::Stop => "stop",
        }
    }
}

/// One row: `says` is the finding in a line, `detail` why it matters and what to do.
#[derive(Clone, Debug)]
pub struct Check {
    pub id: &'static str,
    pub what: &'static str,
    pub level: Level,
    pub says: String,
    pub detail: String,
}

impl Check {
    pub(crate) fn new(id: &'static str, what: &'static str, level: Level, says: impl Into<String>, detail: impl Into<String>) -> Check {
        Check { id, what, level, says: says.into(), detail: detail.into() }
    }

    pub fn json(&self) -> Value {
        json!({"id": self.id, "what": self.what, "level": self.level.word(), "says": self.says, "detail": self.detail})
    }
}

/// Whether a device file is there, and whether this user may open it for reading and writing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Device {
    Absent,
    NoAccess,
    Open,
}

#[derive(Clone, Debug)]
pub struct Facts {
    pub cpu: String,
    /// /proc/cpuinfo's flags of the first processor
    pub flags: Vec<String>,
    pub threads: usize,
    /// bytes
    pub memory: u64,
    pub work: PathBuf,
    /// bytes free where the work folder is (or will be)
    pub disk_free: Option<u64>,
    pub kvm: Device,
    pub udmabuf: Device,
    pub vhost_vsock: Device,
    /// (the program, it is Anthem's own, what its --version says)
    pub qemu: Option<(PathBuf, bool, String)>,
    pub firmware: Option<PathBuf>,
    pub qemu_img: Option<PathBuf>,
    pub virtiofsd: Option<PathBuf>,
    /// the kernel has an IOMMU switched on (PCI devices can be passed to a machine)
    pub iommu: bool,
    /// The Vulkan driver a machine would get (gpu_vulkan=auto) and where it is, or why there is none
    pub vulkan: std::result::Result<(&'static str, String), String>,
    pub versions: Vec<VersionFact>,
}

/// A version of macOS Anthem can set up, as far as it is here.
#[derive(Clone, Debug)]
pub struct VersionFact {
    /// "macOS 27.3 (26C62)"
    pub label: String,
    pub ready: bool,
    pub begun: bool,
    /// what the rest of its set-up needs of the disk, in GB
    pub needs_gb: u64,
}

const GIB: u64 = 1 << 30;

/// The processor features macOS 27's kernel is known to need of the processor it is shown.
const NEEDED_FLAGS: &[&str] = &["sse4_2", "avx", "avx2", "fma", "bmi2", "movbe", "popcnt"];

/// "QEMU emulator version 11.1.4 (v11.1.4-dirty)" -> "11.1.4"
pub fn qemu_version(said: &str) -> Option<String> {
    let rest = said.split("version ").nth(1)?;
    let v: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    (!v.is_empty()).then_some(v)
}

fn gib(bytes: u64) -> String {
    format!("{:.0} GB", bytes as f64 / GIB as f64)
}

/// The versions of macOS: which are set up, and whether the others would fit on the disk.
fn versions(f: &Facts) -> Check {
    let free = f.disk_free.map(|n| n / GIB);
    let fits = |v: &VersionFact| free.is_none_or(|free| free >= v.needs_gb);
    let says: Vec<String> = f
        .versions
        .iter()
        .map(|v| match (v.ready, v.begun) {
            (true, _) => format!("{} is set up", v.label),
            (_, begun) => format!(
                "{}{} needs about {} GB{}",
                v.label,
                if begun { " is begun and" } else { "" },
                v.needs_gb,
                if fits(v) { "" } else { ", more than is free" }
            ),
        })
        .collect();
    let level = if f.versions.iter().any(|v| v.begun && !v.ready && !fits(v)) {
        Level::Warn
    } else if f.versions.iter().any(|v| v.ready) {
        Level::Ok
    } else {
        Level::Info
    };
    Check::new(
        "macos",
        "macOS",
        level,
        says.join("; "),
        "anthem versions says what each is; anthem setup macos=BUILD sets one up beside the others.",
    )
}

pub fn judge(f: &Facts) -> Vec<Check> {
    let mut out = Vec::new();
    out.push(match f.kvm {
        Device::Open => Check::new("kvm", "Virtualization (KVM)", Level::Ok, "/dev/kvm is there and open to you", "The machines run on KVM."),
        Device::NoAccess => Check::new(
            "kvm",
            "Virtualization (KVM)",
            Level::Stop,
            "/dev/kvm is there, but you may not use it",
            "Add yourself to the group kvm (sudo usermod -aG kvm $USER), then log out and in again.",
        ),
        Device::Absent => Check::new(
            "kvm",
            "Virtualization (KVM)",
            Level::Stop,
            "this computer has no /dev/kvm",
            "The machines need KVM: a Linux kernel with it, on a processor with virtualization (VT-x or AMD-V) switched on in the firmware setup.",
        ),
    });
    let missing: Vec<&str> = NEEDED_FLAGS.iter().copied().filter(|n| !f.flags.iter().any(|h| h == n)).collect();
    out.push(if missing.is_empty() {
        Check::new(
            "cpu",
            "Processor",
            Level::Ok,
            format!("{} ({} threads)", f.cpu, f.threads),
            "It has what macOS 27's kernel asks of a processor.",
        )
    } else {
        Check::new(
            "cpu",
            "Processor",
            Level::Warn,
            format!("{}: without {}", f.cpu, missing.join(", ")),
            "macOS 27 is built for processors with these features (Intel Haswell or later, AMD Zen or later); it may not start here.",
        )
    });
    if f.threads < 4 {
        out.push(Check::new(
            "threads",
            "Processor threads",
            Level::Warn,
            format!("{} threads", f.threads),
            "A machine is slow with fewer than 4 vCPUs.",
        ));
    }
    out.push(if f.memory >= 12 * GIB {
        Check::new("memory", "Memory", Level::Ok, gib(f.memory), "A new machine gets half of it, 4 to 16 GB, unless set otherwise.")
    } else if f.memory >= 8 * GIB {
        Check::new(
            "memory",
            "Memory",
            Level::Warn,
            gib(f.memory),
            "A new machine gets half of it, 4 GB at least: little is left for the host while one runs.",
        )
    } else {
        Check::new(
            "memory",
            "Memory",
            Level::Stop,
            gib(f.memory),
            "Too little for a macOS machine beside this computer's own system (8 GB at least, 16 GB to work with).",
        )
    });
    out.push(match f.disk_free {
        Some(n) if n >= 60 * GIB => Check::new("disk", "Disk space", Level::Ok, format!("{} free in {}", gib(n), f.work.display()), "A system is about 40 GB; each machine made from it keeps only what it changes."),
        Some(n) if n >= 10 * GIB => Check::new(
            "disk",
            "Disk space",
            Level::Warn,
            format!("{} free in {}", gib(n), f.work.display()),
            "Enough for machines made from a system kept elsewhere; how much building one here needs is said under \"macOS\" (ANTHEM_WORK puts the work folder elsewhere).",
        ),
        Some(n) => Check::new("disk", "Disk space", Level::Stop, format!("{} free in {}", gib(n), f.work.display()), "Too little for a machine's disk (ANTHEM_WORK puts the work folder elsewhere)."),
        None => Check::new("disk", "Disk space", Level::Info, format!("could not be asked for {}", f.work.display()), ""),
    });
    out.push(versions(f));
    out.push(match &f.qemu {
        Some((p, true, said)) => match qemu_version(said) {
            Some(v) if v == QEMU_VERSION => Check::new("qemu", "QEMU", Level::Ok, format!("Anthem's own, {v} ({})", p.display()), "It has the changes macOS needs for modern VirtIO devices."),
            v => Check::new(
                "qemu",
                "QEMU",
                Level::Warn,
                format!("{} says it is version {}", p.display(), v.as_deref().unwrap_or("unknown")),
                format!("Anthem's changes are made for QEMU {QEMU_VERSION}; build.sh builds that one."),
            ),
        },
        Some((p, false, said)) => Check::new(
            "qemu",
            "QEMU",
            Level::Warn,
            format!("the system's, {} ({})", qemu_version(said).as_deref().unwrap_or("version unknown"), p.display()),
            "macOS does not find modern VirtIO devices in a stock QEMU: machines then need disk_bus=nvme nic=e1000e sound=off input=usb gpu=std. build.sh builds Anthem's own.",
        ),
        None => Check::new("qemu", "QEMU", Level::Stop, "qemu-system-x86_64 was not found", "build.sh builds Anthem's own; the system's package also starts machines, without modern VirtIO devices."),
    });
    out.push(match &f.firmware {
        Some(p) => Check::new("firmware", "UEFI firmware", Level::Ok, p.display().to_string(), "Anathema's loader is a UEFI program."),
        None => Check::new(
            "firmware",
            "UEFI firmware",
            Level::Stop,
            "not found",
            "Install OVMF (Debian and Ubuntu: the package ovmf; Arch: edk2-ovmf; Fedora: edk2-ovmf).",
        ),
    });
    out.push(match &f.qemu_img {
        Some(p) => Check::new("qemu-img", "Disk images", Level::Ok, p.display().to_string(), "Makes a new machine's disk."),
        None => Check::new(
            "qemu-img",
            "Disk images",
            Level::Stop,
            "qemu-img was not found",
            "It comes with QEMU (Debian: qemu-utils); build.sh builds it too.",
        ),
    });
    out.push(match &f.virtiofsd {
        Some(p) => Check::new(
            "virtiofsd",
            "Shared folders",
            Level::Ok,
            p.display().to_string(),
            "A folder of this computer in a machine (share=FOLDER).",
        ),
        None => Check::new(
            "virtiofsd",
            "Shared folders",
            Level::Info,
            "virtiofsd is not installed",
            "Only needed for share=FOLDER (the package virtiofsd).",
        ),
    });
    let optional = |id: &'static str, what: &'static str, d: Device, path: &str, good: &str, load: &str| match d {
        Device::Open => Check::new(id, what, Level::Ok, format!("{path} is open to you"), good.to_string()),
        Device::NoAccess => Check::new(
            id,
            what,
            Level::Info,
            format!("{path} is there, but you may not use it"),
            format!("{good} It usually belongs to the group kvm."),
        ),
        Device::Absent => Check::new(id, what, Level::Info, format!("no {path}"), format!("{good} {load}")),
    };
    out.push(optional(
        "udmabuf",
        "Display without copies",
        f.udmabuf,
        "/dev/udmabuf",
        "Needed for gpu=virtio with gpu_blob=on.",
        "sudo modprobe udmabuf",
    ));
    out.push(match &f.vulkan {
        _ if matches!(f.qemu, Some((_, false, _))) => {
            Check::new("vulkan", "Guest graphics", Level::Ok, "gpu=auto: Standard VGA", "macOS finds a virtio-gpu only in Anthem's own QEMU.")
        }
        Ok((kind, at)) if crate::graphics::proven(kind) => {
            Check::new("vulkan", "Guest graphics", Level::Ok, format!("gpu=auto: virtio-gpu with 3D acceleration (Vulkan driver {kind})"), at.clone())
        }
        // (not named in the line itself: it is a card gpu=auto does not use)
        Ok((kind, at)) => Check::new(
            "vulkan",
            "Guest graphics",
            Level::Ok,
            "gpu=auto: virtio-gpu, 2D",
            format!("3D acceleration is on by default with AMD graphics only. gpu=virtio-3d turns it on with this host's Vulkan driver: {kind}, {at}"),
        ),
        Err(why) => Check::new(
            "vulkan",
            "Guest graphics",
            Level::Ok,
            "gpu=auto: virtio-gpu, 2D",
            format!("gpu=virtio-3d needs a Vulkan driver for a graphics card: {why}"),
        ),
    });
    out.push(optional(
        "vsock",
        "Host-guest sockets",
        f.vhost_vsock,
        "/dev/vhost-vsock",
        "Needed for vsock=on.",
        "sudo modprobe vhost_vsock",
    ));
    out.push(if f.iommu {
        Check::new("iommu", "PCI passthrough", Level::Ok, "the kernel has an IOMMU switched on", "A PCI device of this computer can be given to a machine (VFIO).")
    } else {
        Check::new(
            "iommu",
            "PCI passthrough",
            Level::Info,
            "no IOMMU is switched on",
            "Only needed to give a PCI device of this computer to a machine: VT-d or AMD-Vi in the firmware setup, and intel_iommu=on on Intel.",
        )
    });
    out
}

/// The worst level, as `anthem doctor`'s exit status: 0 fine, 1 a warning, 2 a stop.
pub fn exit_code(checks: &[Check]) -> i32 {
    match checks.iter().map(|c| c.level).max() {
        Some(Level::Stop) => 2,
        Some(Level::Warn) => 1,
        _ => 0,
    }
}

/// A result as text, a line each.
pub fn text_of(v: &Value) -> String {
    let mut s = String::from("Your computer\n");
    for c in v["checks"].as_array().into_iter().flatten() {
        s.push_str(&format!(
            "  {:<5} {:<10} {}\n",
            c["level"].as_str().unwrap_or(""),
            c["id"].as_str().unwrap_or(""),
            c["says"].as_str().unwrap_or("")
        ));
        if c["level"] != "ok" && !c["detail"].as_str().unwrap_or("").is_empty() {
            s.push_str(&format!("                   {}\n", c["detail"].as_str().unwrap_or("")));
        }
    }
    s.push_str(match v["exit"].as_i64().unwrap_or(0) {
        0 => "All good\n",
        1 => "Ready, with warnings\n",
        _ => "A problem here stops machines from running (the lines marked stop)\n",
    });
    s
}

// ---- gathering

fn device(path: &str) -> Device {
    if !Path::new(path).exists() {
        Device::Absent
    } else if std::fs::OpenOptions::new().read(true).write(true).open(path).is_ok() {
        Device::Open
    } else {
        Device::NoAccess
    }
}

fn cpuinfo(key: &str) -> Option<String> {
    let text = std::fs::read_to_string("/proc/cpuinfo").ok()?;
    text.lines().find(|l| l.starts_with(key)).and_then(|l| l.split_once(':')).map(|(_, v)| v.trim().to_string())
}

pub(crate) fn threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0)
}

pub(crate) fn memory() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|t| t.lines().find(|l| l.starts_with("MemTotal:")).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()))
        .map(|kb| kb * 1024)
        .unwrap_or(0)
}

/// The nearest folder that is there, from `p` up.
fn existing(p: &Path) -> PathBuf {
    let mut p = p.to_path_buf();
    while !p.exists() {
        if !p.pop() {
            return PathBuf::from("/");
        }
    }
    p
}

pub(crate) fn disk_free(dir: &Path) -> Option<u64> {
    let c = std::ffi::CString::new(existing(dir).as_os_str().as_encoded_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statvfs(c.as_ptr(), &mut st) } == 0).then(|| st.f_bavail * st.f_frsize)
}

pub fn gather() -> Facts {
    let work = paths::work();
    let qemu = paths::qemu().ok().map(|(p, own)| {
        let said = std::process::Command::new(&p)
            .arg("--version")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).lines().next().unwrap_or("").to_string());
        (p, own, said.unwrap_or_default())
    });
    let beside = qemu.as_ref().and_then(|(q, _, _)| q.parent().map(|d| d.join("qemu-img"))).filter(|p| p.is_file());
    Facts {
        cpu: cpuinfo("model name").unwrap_or_else(|| "unknown processor".into()),
        flags: cpuinfo("flags").map(|f| f.split_whitespace().map(str::to_string).collect()).unwrap_or_default(),
        threads: threads(),
        memory: memory(),
        disk_free: disk_free(&work),
        work,
        kvm: device("/dev/kvm"),
        udmabuf: device("/dev/udmabuf"),
        vhost_vsock: device("/dev/vhost-vsock"),
        qemu,
        firmware: paths::firmware().map(|(code, _)| code),
        qemu_img: beside.or_else(|| paths::on_path("qemu-img")),
        virtiofsd: paths::helper("virtiofsd"),
        iommu: std::fs::read_dir("/sys/class/iommu").map(|d| d.count() > 0).unwrap_or(false),
        vulkan: crate::graphics::vulkan_here().and_then(|kind| {
            let c = crate::vulkan::for_machine(kind).map_err(|e| format!("{e:#}"))?;
            let node = c.rendernode.map(|n| format!(", {}", n.display())).unwrap_or_default();
            Ok((kind, format!("{}{node}", c.icd.display())))
        }),
        versions: [crate::release::version()]
            .iter()
            .map(|v| {
                let p = crate::release::plan();
                VersionFact { label: v.label(), ready: p["ready"] == true, begun: v.begun(), needs_gb: p["needs_gb"].as_u64().unwrap_or(0) }
            })
            .collect(),
    }
}

/// What only 3D takes is no warning where gpu=auto gives a guest none.
fn only_3d(mut checks: Vec<Check>, on: bool) -> Vec<Check> {
    for c in checks.iter_mut().filter(|c| !on && c.level == Level::Warn) {
        c.level = Level::Info;
    }
    checks
}

/// {"checks": [...], "exit": 0 | 1 | 2}
pub fn run() -> Value {
    let mut checks = judge(&gather());
    // zero copy for gpu=virtio-3d, for 1920x1080 frames (zerocopy.rs)
    #[cfg(target_os = "linux")]
    {
        let kind = crate::graphics::vulkan_here().ok();
        let node = kind.and_then(|k| crate::vulkan::for_machine(k).ok()).and_then(|c| c.rendernode);
        let zero = crate::zerocopy::judge(&crate::zerocopy::gather(node.as_deref()), 1920, 1080);
        checks.extend(only_3d(zero, kind.is_some_and(crate::graphics::proven)));
    }
    json!({"checks": checks.iter().map(Check::json).collect::<Vec<_>>(), "exit": exit_code(&checks)})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> Facts {
        Facts {
            cpu: "A Processor".into(),
            flags: NEEDED_FLAGS.iter().map(|f| f.to_string()).collect(),
            threads: 16,
            memory: 32 * GIB,
            work: PathBuf::from("/w"),
            disk_free: Some(500 * GIB),
            kvm: Device::Open,
            udmabuf: Device::Open,
            vhost_vsock: Device::Open,
            qemu: Some((
                PathBuf::from("/w/qemu/build/qemu-system-x86_64"),
                true,
                format!("QEMU emulator version {QEMU_VERSION} (v{QEMU_VERSION}-dirty)"),
            )),
            firmware: Some(PathBuf::from("/usr/share/OVMF/OVMF_CODE_4M.fd")),
            qemu_img: Some(PathBuf::from("/usr/bin/qemu-img")),
            virtiofsd: Some(PathBuf::from("/usr/lib/virtiofsd")),
            iommu: true,
            vulkan: Ok(("nvidia", "/usr/share/vulkan/icd.d/nvidia_icd.json, /dev/dri/renderD128".into())),
            versions: vec![
                VersionFact { label: "macOS 1".into(), ready: true, begun: true, needs_gb: 60 },
                VersionFact { label: "macOS 2".into(), ready: false, begun: false, needs_gb: 140 },
            ],
        }
    }

    #[test]
    fn a_version_that_would_not_fit() {
        let says = |f: &Facts| judge(f).into_iter().find(|c| c.id == "macos").unwrap();
        let mut f = good();
        assert_eq!((says(&f).level, says(&f).says.as_str()), (Level::Ok, "macOS 1 is set up; macOS 2 needs about 140 GB"));
        f.disk_free = Some(100 * GIB);
        assert!(says(&f).level == Level::Ok && says(&f).says.ends_with("more than is free"));
        // (one that is begun cannot go on)
        f.versions[1].begun = true;
        assert_eq!(says(&f).level, Level::Warn);
    }

    /// A card gpu=auto leaves alone is not named as the one guests get, and what only 3D takes does not warn there.
    #[test]
    fn graphics_as_automatic_takes_them() {
        let says = |v| judge(&Facts { vulkan: v, ..good() }).into_iter().find(|c| c.id == "vulkan").unwrap().says;
        assert_eq!(says(Ok(("nvidia", "/icd".into()))), "gpu=auto: virtio-gpu, 2D");
        assert_eq!(says(Err("none".into())), "gpu=auto: virtio-gpu, 2D");
        let stock = judge(&Facts { qemu: Some(("/usr/bin/qemu-system-x86_64".into(), false, "QEMU emulator version 11.2.0".into())), ..good() });
        assert_eq!(stock.into_iter().find(|c| c.id == "vulkan").unwrap().says, "gpu=auto: Standard VGA");
        assert!(says(Ok(("amd", "/icd".into()))).contains("3D acceleration (Vulkan driver amd)"));
        let warn = || vec![Check::new("zc-list", "", Level::Warn, "", ""), Check::new("zc-dev", "", Level::Ok, "", "")];
        assert_eq!(only_3d(warn(), false).iter().map(|c| c.level).collect::<Vec<_>>(), [Level::Info, Level::Ok]);
        assert_eq!(only_3d(warn(), true)[0].level, Level::Warn);
    }

    fn level(checks: &[Check], id: &str) -> Level {
        checks.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("no check {id}")).level
    }

    #[test]
    fn a_good_computer_passes() {
        let c = judge(&good());
        assert_eq!(exit_code(&c), 0, "{:?}", c.iter().filter(|c| c.level > Level::Info).collect::<Vec<_>>());
    }

    #[test]
    fn what_stops_and_what_warns() {
        let mut f = good();
        f.kvm = Device::NoAccess;
        assert_eq!(level(&judge(&f), "kvm"), Level::Stop);
        let mut f = good();
        f.qemu = Some((PathBuf::from("/usr/bin/qemu-system-x86_64"), false, "QEMU emulator version 10.0.2".into()));
        assert_eq!(level(&judge(&f), "qemu"), Level::Warn);
        assert_eq!(exit_code(&judge(&f)), 1);
        f.qemu = None;
        assert_eq!(exit_code(&judge(&f)), 2);
        let mut f = good();
        f.flags.retain(|x| x != "avx2");
        assert_eq!(level(&judge(&f), "cpu"), Level::Warn);
        // what only some settings need never stops a machine
        let mut f = good();
        (f.udmabuf, f.vhost_vsock, f.virtiofsd, f.iommu) = (Device::Absent, Device::NoAccess, None, false);
        assert_eq!(exit_code(&judge(&f)), 0);
        let mut f = good();
        f.disk_free = Some(5 * GIB);
        assert_eq!(level(&judge(&f), "disk"), Level::Stop);
    }

    #[test]
    fn versions() {
        assert_eq!(qemu_version("QEMU emulator version 11.1.4 (v11.1.4-dirty)").as_deref(), Some("11.1.4"));
        assert_eq!(qemu_version("nothing"), None);
    }

    /// build.sh builds the QEMU this file expects.
    #[test]
    fn the_version_is_build_shs() {
        let sh = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build.sh")).unwrap();
        assert!(sh.contains(&format!("QEMU_TAG=v{QEMU_VERSION}")), "build.sh's QEMU_TAG is not v{QEMU_VERSION}");
    }
}
