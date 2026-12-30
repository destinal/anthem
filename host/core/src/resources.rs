//! How much of the host a machine gets: the vCPUs and the RAM a new machine starts with, the range a control offers, and
//! what is said when more is allocated than the host can spare. The rule is written down in docs/DESIGN.md.
//!
//! A new machine's values are written into its machine.json: a machine that is there keeps what it has, on this host and
//! on another one.

use crate::{doctor, settings, vdisk};
use serde_json::{json, Value};

const GIB: u64 = 1 << 30;
/// What macOS 27's desktop needs at least.
pub const MIN_RAM_GB: u64 = 4;
/// More than this is given only where somebody asks for it: the guest's page cache fills any RAM it has, and the host
/// does not get it back while the machine runs.
const MOST_RAM_GB: u64 = 16;
const MOST_VCPUS: usize = 8;

/// The host's processor and memory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Host {
    pub threads: usize,
    /// physical cores
    pub cores: usize,
    /// bytes
    pub ram: u64,
}

impl Host {
    pub fn here() -> Host {
        let threads = doctor::threads().max(1);
        Host { threads, cores: cores().unwrap_or(threads).clamp(1, threads), ram: doctor::memory() }
    }

    /// The RAM that is built in: the kernel's MemTotal is some hundred MB less. 0: not known.
    fn ram_gb(&self) -> u64 {
        self.ram.div_ceil(GIB)
    }

    /// One vCPU for each physical core, 2 to 8 and an even number.
    pub fn vcpus(&self) -> usize {
        (self.cores & !1).clamp(2, MOST_VCPUS)
    }

    /// Half of the RAM, 4 to 16 GB and an even number.
    pub fn machine_ram_gb(&self) -> u64 {
        ((self.ram_gb() / 2) & !1).clamp(MIN_RAM_GB, MOST_RAM_GB)
    }

    /// What the host's own system and programs keep: a quarter of the RAM, 4 GB at least.
    fn reserve_gb(&self) -> u64 {
        (self.ram_gb() / 4).max(4)
    }

    /// The settings a new machine starts with, before anybody's own go over them.
    pub fn defaults(&self) -> [(&'static str, Value); 2] {
        [("cpus", json!(self.vcpus())), ("memory", json!(format!("{}G", self.machine_ram_gb())))]
    }

    /// The range of each control. Above "warn_above" `warnings` has something to say.
    pub fn limits(&self) -> Value {
        json!({
            "vcpus": {"min": 1, "max": self.threads, "default": self.vcpus(), "warn_above": self.cores},
            "ram_gb": {"min": MIN_RAM_GB, "max": self.ram_gb().max(MIN_RAM_GB), "default": self.machine_ram_gb(),
                       "warn_above": self.ram_gb().saturating_sub(self.reserve_gb())},
            "host": {"threads": self.threads, "cores": self.cores, "ram_gb": self.ram_gb()},
        })
    }

    /// What there is to say about these settings of a machine on this host. Nothing is refused.
    pub fn warnings(&self, set: &Value) -> Vec<String> {
        let mut out = Vec::new();
        let vcpus = settings::int(set, "cpus").max(0) as usize;
        if vcpus > self.threads {
            out.push(format!("{vcpus} vCPUs are more than the host's {} CPU threads: the guest gets slower, not faster", self.threads));
        } else if vcpus > self.cores {
            out.push(format!("{vcpus} vCPUs are more than the host's {} physical CPU cores: the host has little CPU time left while the guest is busy", self.cores));
        }
        let mib = settings::size_mib(&settings::text(set, "memory")).unwrap_or(0);
        let (host, spare) = (self.ram_gb(), self.ram_gb().saturating_sub(self.reserve_gb()));
        let shown = if mib % 1024 == 0 { format!("{} GB", mib / 1024) } else { format!("{mib} MB") };
        if mib < MIN_RAM_GB * 1024 {
            out.push(format!("{shown} of RAM: macOS needs {MIN_RAM_GB} GB at least for its desktop"));
        } else if host > 0 && mib >= host * 1024 {
            out.push(format!("{shown} of RAM is all the host has ({host} GB) or more: the machine may not start, or the host swaps heavily"));
        } else if host > 0 && mib > spare * 1024 {
            out.push(format!("{shown} of RAM leaves less than {} GB for the host ({host} GB): it may swap while the machine runs", self.reserve_gb()));
        }
        out
    }
}

/// Physical cores of the processors that are on; None where Linux doesn't say.
fn cores() -> Option<usize> {
    let mut seen = std::collections::BTreeSet::new();
    for cpu in std::fs::read_dir("/sys/devices/system/cpu").ok()?.flatten() {
        let at = cpu.path().join("topology");
        let of = |f: &str| std::fs::read_to_string(at.join(f)).ok().map(|s| s.trim().to_string());
        if let (Some(package), Some(core)) = (of("physical_package_id"), of("core_id")) {
            seen.insert((package, core));
        }
    }
    (!seen.is_empty()).then_some(seen.len())
}

/// Everything a window's controls need, and what is to be said about `wanted` ({"cpus", "memory", "disk_size": "200G"}).
pub fn offer(wanted: &Value) -> anyhow::Result<Value> {
    let host = Host::here();
    let free = doctor::disk_free(&crate::paths::machines());
    let mut set = json!({});
    for (k, v) in host.defaults() {
        let given = wanted.get(k).filter(|v| !v.is_null() && v.as_str() != Some(""));
        set[k] = match given {
            Some(g) => settings::check(k, g)?.unwrap_or_else(|| json!(settings::text(&Value::Null, k))),
            None => v,
        };
    }
    let mut says = host.warnings(&set);
    let disk = vdisk::chosen(wanted["disk_size"].as_str().unwrap_or(""), vdisk::MIN)?;
    says.extend(free.and_then(|f| vdisk::overcommitted(disk, f)));
    let mut out = host.limits();
    out["virtual_disk"] = vdisk::limits(free);
    out["warnings"] = json!(says);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(threads: usize, cores: usize, gb: u64) -> Host {
        // (as MemTotal has it: some of it is the firmware's and the kernel's)
        Host { threads, cores, ram: gb * GIB - 500 * (1 << 20) }
    }

    #[test]
    fn a_new_machine_gets_what_the_host_can_spare() {
        for (threads, cores, gb, vcpus, ram) in [
            (4, 2, 8, 2, 4),
            (4, 4, 8, 4, 4),
            (8, 4, 12, 4, 6),
            (12, 6, 16, 6, 8),
            (16, 8, 32, 8, 16),
            (20, 10, 64, 8, 16),
            (6, 5, 24, 4, 12),
            (1, 1, 4, 2, 4),
        ] {
            let h = host(threads, cores, gb);
            assert_eq!((h.vcpus(), h.machine_ram_gb()), (vcpus, ram), "{h:?}");
        }
    }

    #[test]
    fn the_defaults_themselves_give_no_warning() {
        for h in [host(4, 2, 8), host(4, 4, 8), host(8, 4, 12), host(12, 6, 16), host(20, 10, 64)] {
            let set: serde_json::Map<_, _> = h.defaults().into_iter().map(|(k, v)| (k.to_string(), v)).collect();
            assert_eq!(h.warnings(&Value::Object(set)), Vec::<String>::new(), "{h:?}");
        }
    }

    #[test]
    fn too_much_is_said_and_not_refused() {
        let h = host(16, 8, 16);
        let says = |cpus: u32, memory: &str| h.warnings(&json!({"cpus": cpus, "memory": memory})).join(" / ");
        assert_eq!(says(8, "12G"), "");
        assert!(says(12, "8G").contains("8 physical CPU cores"));
        assert!(says(32, "8G").contains("16 CPU threads"));
        assert!(says(8, "13G").contains("less than 4 GB for the host (16 GB)"));
        assert!(says(8, "16G").contains("all the host has"));
        assert!(says(8, "3500M").starts_with("3500 MB of RAM: macOS needs 4 GB"));
        // the bounds of the controls are those of the words
        let l = h.limits();
        assert_eq!((l["vcpus"]["warn_above"].as_u64(), l["ram_gb"]["warn_above"].as_u64(), l["ram_gb"]["max"].as_u64()), (Some(8), Some(12), Some(16)));
        // a host whose memory can't be read: nothing invented
        assert!(Host { threads: 8, cores: 4, ram: 0 }.warnings(&json!({"cpus": 4, "memory": "8G"})).is_empty());
    }

    #[test]
    fn this_host_is_read() {
        let h = Host::here();
        assert!(h.cores >= 1 && h.cores <= h.threads && h.ram > GIB, "{h:?}");
        let o = offer(&json!({"cpus": 4096 / 64, "memory": "4000G"})).unwrap();
        assert!(o["warnings"].to_string().contains("of RAM"), "{o}");
        assert!(offer(&json!({"memory": "a lot"})).is_err());
    }
}
