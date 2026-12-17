//! Zero copy for gpu=virtio-3d: what this computer needs for a guest to show (and hand Venus) its own memory without a
//! copy, checked, and the fixes offered.
//!
//! A guest that composites into its own pages scans them out as a virtio-gpu blob of guest memory. QEMU makes a
//! dma-buf of those pages (udmabuf) for the display (and, through virglrenderer, for Venus), which needs:
//! - guest RAM in a memfd (Anthem's plan gives every gpu=virtio-3d machine one);
//! - the udmabuf driver (built into the kernel or a module) and /dev/udmabuf open to the user;
//! - its list_limit at least the pages of a frame (a 1920x1080 frame of scattered 4 KiB pages is about 2025 entries;
//!   3840x2160 about 8100; the kernel's default is 1024) and size_limit_mb at least a frame's size;
//! - read and write access to the graphics card's render node.
//!
//! These checks cover scanout prerequisites. A vendor ID cannot establish whether Venus and the selected
//! Vulkan memory type can import a particular dma-buf.
//!
//! Without these the guest is told nothing (fw_cfg opt/anthem/guestblob is left out) and copies its frames, as
//! before: never a broken display. `judge` is kept apart from `gather` so that it can be tested from made-up facts;
//! `fixes` gives the commands `anthem host-setup` runs with sudo (shown first).

use crate::doctor::{Check, Device, Level};
use std::path::Path;

/// The udmabuf driver.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Udmabuf {
    /// part of the kernel
    BuiltIn,
    /// a module, loaded
    Loaded,
    /// a module there, not loaded
    NotLoaded,
    /// neither
    Missing,
}

#[derive(Clone, Debug)]
pub struct Facts {
    pub udmabuf: Udmabuf,
    pub dev: Device,
    pub list_limit: Option<u32>,
    pub size_limit_mb: Option<u32>,
    pub render: Option<(String, Device)>,
    /// the render node's PCI vendor
    pub vendor: Option<u16>,
}

/// Entries udmabuf takes for a frame of this size at worst (every 4 KiB page apart, one more for an offset).
pub fn pages_for(width: u32, height: u32) -> u32 {
    ((width as u64 * height as u64 * 4).div_ceil(4096) + 1) as u32
}

/// MiB of a frame of this size, rounded up.
pub fn mib_for(width: u32, height: u32) -> u32 {
    (width as u64 * height as u64 * 4).div_ceil(1 << 20) as u32
}

/// The values install-able: list_limit and size_limit_mb at least the frame's, at least 16384 and 64.
pub fn wanted(width: u32, height: u32) -> (u32, u32) {
    (pages_for(width, height).max(16384), mib_for(width, height).max(64))
}

const PARAMS: &str = "/sys/module/udmabuf/parameters";

fn param(name: &str) -> Option<u32> {
    std::fs::read_to_string(Path::new(PARAMS).join(name)).ok()?.trim().parse().ok()
}

fn device(path: &str) -> Device {
    if !Path::new(path).exists() {
        Device::Absent
    } else if std::fs::OpenOptions::new().read(true).write(true).open(path).is_ok() {
        Device::Open
    } else {
        Device::NoAccess
    }
}

pub fn gather(render_node: Option<&Path>) -> Facts {
    let release = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default().trim().to_string();
    let modules = Path::new("/lib/modules").join(&release);
    let builtin = std::fs::read_to_string(modules.join("modules.builtin")).unwrap_or_default();
    // (a loaded module has an initstate in sysfs, a built-in one has not; modules.builtin may be left out of a
    // distribution's kernel package)
    let sys = Path::new("/sys/module/udmabuf");
    let udmabuf = if builtin.lines().any(|l| l.ends_with("/udmabuf.ko")) || (sys.exists() && !sys.join("initstate").exists()) {
        Udmabuf::BuiltIn
    } else if sys.exists() {
        Udmabuf::Loaded
    } else if std::fs::read_to_string(modules.join("modules.dep")).unwrap_or_default().lines().any(|l| l.contains("/udmabuf.ko")) {
        Udmabuf::NotLoaded
    } else {
        Udmabuf::Missing
    };
    let render = render_node.map(|n| (n.display().to_string(), device(&n.to_string_lossy())));
    let vendor = render_node.and_then(|n| {
        let name = n.file_name()?.to_string_lossy().to_string();
        let v = std::fs::read_to_string(format!("/sys/class/drm/{name}/device/vendor")).ok()?;
        u16::from_str_radix(v.trim().trim_start_matches("0x"), 16).ok()
    });
    Facts { udmabuf, dev: device("/dev/udmabuf"), list_limit: param("list_limit"), size_limit_mb: param("size_limit_mb"), render, vendor }
}

/// The checks for a guest showing `width` x `height`.
pub fn judge(f: &Facts, width: u32, height: u32) -> Vec<Check> {
    let mut out = Vec::new();
    let what = "Zero copy: udmabuf";
    let fix = "anthem host-setup sets it up (it shows the commands it runs with sudo first)";
    out.push(match f.udmabuf {
        Udmabuf::BuiltIn => Check::new("zc-udmabuf", what, Level::Ok, "built into the kernel", ""),
        Udmabuf::Loaded => Check::new("zc-udmabuf", what, Level::Ok, "a module, loaded", ""),
        Udmabuf::NotLoaded => {
            Check::new("zc-udmabuf", what, Level::Warn, "a module, not loaded", format!("Guests copy their frames until it is. {fix}"))
        }
        Udmabuf::Missing => Check::new(
            "zc-udmabuf",
            what,
            Level::Warn,
            "this kernel has no udmabuf",
            "Guests copy their frames (a kernel with CONFIG_UDMABUF has it)",
        ),
    });
    let what = "Zero copy: /dev/udmabuf";
    out.push(match f.dev {
        Device::Open => Check::new("zc-dev", what, Level::Ok, "open to you", ""),
        Device::NoAccess => {
            Check::new("zc-dev", what, Level::Warn, "there, but not open to you", format!("Guests copy their frames. {fix}"))
        }
        Device::Absent => Check::new("zc-dev", what, Level::Warn, "not there", "Guests copy their frames (udmabuf not loaded or missing)"),
    });
    let (pages, mib) = (pages_for(width, height), mib_for(width, height));
    if let Some(l) = f.list_limit {
        let what = "Zero copy: udmabuf list_limit";
        out.push(if l >= pages {
            Check::new("zc-list", what, Level::Ok, format!("{l} (a {width}x{height} frame needs {pages})"), "")
        } else {
            Check::new(
                "zc-list",
                what,
                Level::Warn,
                format!("{l}: a {width}x{height} frame needs {pages}"),
                format!("A guest's frame in its own memory cannot be shown without a copy. {fix}"),
            )
        });
    }
    if let Some(m) = f.size_limit_mb {
        let what = "Zero copy: udmabuf size_limit_mb";
        out.push(if m >= mib {
            Check::new("zc-size", what, Level::Ok, format!("{m} (a {width}x{height} frame is {mib})"), "")
        } else {
            Check::new(
                "zc-size",
                what,
                Level::Warn,
                format!("{m}: a {width}x{height} frame is {mib}"),
                format!("Guests copy their frames. {fix}"),
            )
        });
    }
    if let Some((node, d)) = &f.render {
        let what = "Zero copy: render node";
        out.push(match d {
            Device::Open => Check::new("zc-render", what, Level::Ok, format!("{node}, open to you"), ""),
            _ => Check::new(
                "zc-render",
                what,
                Level::Warn,
                format!("{node} is not open to you"),
                "gpu=virtio-3d needs it (the group render on most systems)",
            ),
        });
    }
    let what = "Zero copy: how Venus takes guest memory";
    out.push(match f.vendor {
        Some(0x10de) => Check::new(
            "zc-route",
            what,
            Level::Info,
            "NVIDIA dma-buf import depends on the driver and memory type",
            "The RTX 5060 Ti accepted an imported udmabuf. This check does not test Vulkan import.",
        ),
        Some(0x1002) => Check::new("zc-route", what, Level::Info, "AMD: by its dma-buf", ""),
        Some(0x8086) => Check::new("zc-route", what, Level::Info, "Intel: by its dma-buf", ""),
        Some(v) => Check::new("zc-route", what, Level::Info, format!("vendor {v:#06x}: by its dma-buf where the driver takes it"), ""),
        None => Check::new("zc-route", what, Level::Info, "no graphics card known", ""),
    });
    out
}

/// Everything a guest's own frames need is there: Anthem tells the guest (fw_cfg opt/anthem/guestblob).
pub fn usable(f: &Facts, width: u32, height: u32) -> bool {
    matches!(f.udmabuf, Udmabuf::BuiltIn | Udmabuf::Loaded)
        && f.dev == Device::Open
        && f.list_limit.is_some_and(|l| l >= pages_for(width, height))
        && f.size_limit_mb.is_some_and(|m| m >= mib_for(width, height))
        && f.render.as_ref().is_none_or(|(_, d)| *d == Device::Open)
}

/// One fix: what it is for, the command (run with sudo), and what goes to its standard input.
#[derive(Clone, Debug, PartialEq)]
pub struct Fix {
    pub why: String,
    pub command: Vec<String>,
    pub input: Option<String>,
}

fn fix(why: &str, command: &[&str], input: Option<String>) -> Fix {
    Fix { why: why.to_string(), command: command.iter().map(|w| w.to_string()).collect(), input }
}

/// The fixes for what `judge` finds missing, for frames up to `width` x `height`, in order.
pub fn fixes(f: &Facts, width: u32, height: u32) -> Vec<Fix> {
    let mut out = Vec::new();
    let (list, size) = wanted(width, height);
    // Persisting one change must not shrink the other limit at the next boot.
    let list = list.max(f.list_limit.unwrap_or_default());
    let size = size.max(f.size_limit_mb.unwrap_or_default());
    let module = matches!(f.udmabuf, Udmabuf::Loaded | Udmabuf::NotLoaded);
    if f.udmabuf == Udmabuf::NotLoaded {
        out.push(fix(
            "load udmabuf now with the requested limits",
            &["modprobe", "udmabuf", &format!("list_limit={list}"), &format!("size_limit_mb={size}")],
            None,
        ));
        out.push(fix(
            "load udmabuf at every start",
            &["tee", "/etc/modules-load.d/anthem-udmabuf.conf"],
            Some("# Anthem: guests' own frames shown without a copy (gpu=virtio-3d)\nudmabuf\n".into()),
        ));
    }
    let low_list = f.list_limit.is_some_and(|l| l < pages_for(width, height));
    let low_size = f.size_limit_mb.is_some_and(|m| m < mib_for(width, height));
    if f.udmabuf == Udmabuf::NotLoaded || low_list || low_size {
        if module {
            out.push(fix(
                "udmabuf's limits at every load",
                &["tee", "/etc/modprobe.d/anthem-udmabuf.conf"],
                Some(format!("# Anthem: a frame of guest memory is up to {list} pages, {size} MiB\noptions udmabuf list_limit={list} size_limit_mb={size}\n")),
            ));
        } else if f.udmabuf == Udmabuf::BuiltIn {
            out.push(fix(
                "udmabuf's limits at every start (it is built into the kernel)",
                &["tee", "/etc/tmpfiles.d/anthem-udmabuf.conf"],
                Some(format!(
                    "# Anthem: a frame of guest memory is up to {list} pages, {size} MiB\nw {PARAMS}/list_limit - - - - {list}\nw {PARAMS}/size_limit_mb - - - - {size}\n"
                )),
            ));
        }
        if low_list {
            out.push(fix("list_limit now", &["tee", &format!("{PARAMS}/list_limit")], Some(format!("{list}\n"))));
        }
        if low_size {
            out.push(fix("size_limit_mb now", &["tee", &format!("{PARAMS}/size_limit_mb")], Some(format!("{size}\n"))));
        }
    }
    if f.dev == Device::NoAccess {
        out.push(fix(
            "/dev/udmabuf for the group kvm (as /dev/kvm)",
            &["tee", "/etc/udev/rules.d/70-anthem-udmabuf.rules"],
            Some("# Anthem: guests' own frames shown without a copy\nKERNEL==\"udmabuf\", GROUP=\"kvm\", MODE=\"0660\"\n".into()),
        ));
        out.push(fix("the rule now", &["udevadm", "control", "--reload"], None));
        out.push(fix("the rule now", &["udevadm", "trigger", "--name-match=udmabuf"], None));
    }
    out
}

/// `anthem host-setup`: the fixes said, then (unless `dry_run`; with `yes` or a typed y) run with sudo.
pub fn host_setup(width: u32, height: u32, dry_run: bool, yes: bool) -> anyhow::Result<()> {
    use std::io::Write;
    let node = crate::vulkan::for_machine("auto").ok().and_then(|c| c.rendernode);
    let f = gather(node.as_deref());
    for c in judge(&f, width, height) {
        println!("{:5} {}: {}", c.level.word(), c.what, c.says);
    }
    let all = fixes(&f, width, height);
    if all.is_empty() {
        println!("nothing to set up for {width}x{height} frames");
        return Ok(());
    }
    println!("\nWhat would be run, with sudo:");
    for x in &all {
        println!("  # {}", x.why);
        match &x.input {
            Some(t) => {
                println!("  sudo {} <<'EOF'\n{}  EOF", x.command.join(" "), t.lines().map(|l| format!("  {l}\n")).collect::<String>())
            }
            None => println!("  sudo {}", x.command.join(" ")),
        }
    }
    if dry_run {
        return Ok(());
    }
    if !yes {
        print!("Run these? [y/N] ");
        std::io::stdout().flush()?;
        let mut a = String::new();
        std::io::stdin().read_line(&mut a)?;
        if !a.trim().eq_ignore_ascii_case("y") {
            println!("nothing was changed");
            return Ok(());
        }
    }
    for x in &all {
        let mut c = std::process::Command::new("sudo");
        c.args(&x.command);
        if x.input.is_some() {
            c.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null());
        }
        let mut child = c.spawn()?;
        if let (Some(t), Some(mut i)) = (&x.input, child.stdin.take()) {
            i.write_all(t.as_bytes())?;
        }
        let st = child.wait()?;
        if !st.success() {
            anyhow::bail!("sudo {} failed ({st})", x.command.join(" "));
        }
    }
    println!("done; anthem doctor shows the result");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> Facts {
        Facts {
            udmabuf: Udmabuf::BuiltIn,
            dev: Device::Open,
            list_limit: Some(16384),
            size_limit_mb: Some(64),
            render: Some(("/dev/dri/renderD128".into(), Device::Open)),
            vendor: Some(0x10de),
        }
    }

    #[test]
    fn frame_sizes() {
        assert_eq!(pages_for(1920, 1080), 2026);
        assert_eq!(pages_for(3840, 2160), 8101);
        assert_eq!(mib_for(3840, 2160), 32);
        assert_eq!(wanted(7680, 4320), (32401, 127));
    }

    #[test]
    fn a_ready_computer() {
        let f = good();
        assert!(usable(&f, 3840, 2160));
        assert!(judge(&f, 3840, 2160).iter().all(|c| c.level <= Level::Info));
        assert!(fixes(&f, 3840, 2160).is_empty());
        assert!(judge(&f, 1920, 1080).iter().any(|c| c.id == "zc-route" && c.says.contains("dma-buf import")));
    }

    #[test]
    fn the_kernel_default_limit() {
        let f = Facts { list_limit: Some(1024), ..good() };
        assert!(!usable(&f, 1920, 1080));
        assert!(judge(&f, 1920, 1080).iter().any(|c| c.id == "zc-list" && c.level == Level::Warn));
        let x = fixes(&f, 1920, 1080);
        assert_eq!(x[0].command, ["tee", "/etc/tmpfiles.d/anthem-udmabuf.conf"]);
        assert!(x[0].input.as_ref().unwrap().contains("list_limit - - - - 16384"));
        assert_eq!(x[1].command[1], "/sys/module/udmabuf/parameters/list_limit");
    }

    #[test]
    fn raising_one_limit_preserves_the_other() {
        let f = Facts { list_limit: Some(1024), size_limit_mb: Some(256), ..good() };
        let x = fixes(&f, 1920, 1080);
        assert!(x[0].input.as_ref().unwrap().contains("size_limit_mb - - - - 256"));
        let f = Facts { udmabuf: Udmabuf::Loaded, list_limit: Some(65536), size_limit_mb: Some(1), ..good() };
        let x = fixes(&f, 1920, 1080);
        assert!(x[0].input.as_ref().unwrap().contains("list_limit=65536 size_limit_mb=64"));
    }

    #[test]
    fn a_module() {
        let f = Facts { udmabuf: Udmabuf::NotLoaded, dev: Device::Absent, list_limit: None, size_limit_mb: None, ..good() };
        assert!(!usable(&f, 1920, 1080));
        let x = fixes(&f, 1920, 1080);
        assert_eq!(x[0].command, ["modprobe", "udmabuf", "list_limit=16384", "size_limit_mb=64"]);
        assert!(x.iter().any(|x| x.command == ["tee", "/etc/modprobe.d/anthem-udmabuf.conf"]
            && x.input.as_ref().unwrap().contains("list_limit=16384 size_limit_mb=64")));
        assert!(!x.iter().any(|x| x.command[1].starts_with("/etc/tmpfiles.d")));
    }

    #[test]
    fn no_access() {
        let f = Facts { dev: Device::NoAccess, ..good() };
        assert!(!usable(&f, 1920, 1080));
        let x = fixes(&f, 1920, 1080);
        assert!(x[0].input.as_ref().unwrap().contains("KERNEL==\"udmabuf\", GROUP=\"kvm\""));
    }

    #[test]
    fn no_udmabuf_at_all() {
        let f = Facts { udmabuf: Udmabuf::Missing, dev: Device::Absent, list_limit: None, size_limit_mb: None, ..good() };
        assert!(!usable(&f, 1920, 1080));
        assert!(fixes(&f, 1920, 1080).is_empty());
        assert!(judge(&f, 1920, 1080).iter().any(|c| c.id == "zc-udmabuf" && c.says.contains("no udmabuf")));
    }
}
