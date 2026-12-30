//! gpu=auto, the graphics card of a new machine: the fastest one that is proven on a host like this one, chosen at each
//! start. virtio-gpu with 3D where the host can draw for the guest, else virtio-gpu 2D, else the standard VGA that every
//! guest has a driver for. A start never fails because of it: what is missing is a reason to take the next one, said in the
//! run's log and in the machine's state. A card named in the settings (gpu=virtio-3d) is taken as it is, or refused.

use crate::machine::Machine;
use crate::{settings, vulkan};
use serde_json::{json, Value};
use std::path::Path;

pub const AUTO: &str = "auto";

/// The host drivers whose 3D has drawn macOS 27.3's desktop with no boot argument (docs/gpu-3d.md has the runs).
const PROVEN_3D: &[&str] = &["amd"];

/// What the host has, as far as the choice asks.
pub struct Here {
    /// Anthem's own QEMU (macOS finds a modern VirtIO device in no other)
    pub own_qemu: bool,
    /// its virtio-vga-gl is built in
    pub gl: bool,
    /// the host's Vulkan driver a guest would get, or why there is none
    pub vulkan: Result<&'static str, String>,
    /// /dev/udmabuf can be used
    pub udmabuf: bool,
}

/// The host's Vulkan driver of a kind (a gpu_vulkan value) if QEMU can draw with it now, or why not.
fn usable(kind: &str) -> Result<&'static str, String> {
    vulkan::for_machine(kind).map_err(|e| format!("{e:#}")).and_then(|c| match &c.rendernode {
        Some(n) if !crate::qemu::rw(&n.to_string_lossy()) => Err(format!("no read and write access to {}", n.display())),
        None if kind != "lavapipe" => Err(format!("no render node for the Vulkan driver {}", c.icd.display())),
        _ => Ok(c.kind),
    })
}

/// The Vulkan driver gpu_vulkan=auto would take for a guest on this host, or why there is none.
pub fn vulkan_here() -> Result<&'static str, String> {
    first_proven(AUTO, usable)
}

/// gpu=auto turns 3D on with this Vulkan driver.
pub fn proven(kind: &str) -> bool {
    PROVEN_3D.contains(&kind)
}

/// Why a system's machines have Standard VGA and not gpu=auto. None: they have gpu=auto, or nothing is known.
pub fn std_why(system: &Value) -> Option<&'static str> {
    (system["drivers"].is_array() && system["defaults"].is_object() && system["defaults"]["gpu"] != AUTO)
        .then_some("Standard VGA: this Anathema version does not enable its virtio-gpu driver by default (0.2.0 does)")
}

/// What gpu=auto takes in a machine still to be made of this system, {"card", "why"}, for a window.
pub fn for_new(system: &Value) -> Value {
    let (program, own) = crate::paths::qemu().unwrap_or_default();
    let set = json!({"gpu": AUTO});
    let (card, why) = choose(&set, system, &Here::look(&set, &program, own));
    json!({"card": card, "why": why})
}

/// Whether that QEMU has virtio-vga-gl. A window asks every second: QEMU is asked once, until its file changes.
fn has_gl(program: &Path) -> bool {
    type Known = std::collections::HashMap<(std::path::PathBuf, Option<std::time::SystemTime>), bool>;
    static KNOWN: std::sync::Mutex<Option<Known>> = std::sync::Mutex::new(None);
    let key = (program.to_path_buf(), std::fs::metadata(program).and_then(|m| m.modified()).ok());
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    *known.get_or_insert_with(Known::new).entry(key).or_insert_with(|| crate::qemu::device_help(program).contains("\"virtio-vga-gl\""))
}

impl Here {
    fn look(set: &Value, program: &Path, own_qemu: bool) -> Here {
        let vulkan = first_proven(&settings::text(set, "gpu_vulkan"), usable);
        Here { own_qemu, gl: has_gl(program), vulkan, udmabuf: crate::qemu::rw("/dev/udmabuf") }
    }
}

/// A host with two graphics cards (a laptop's): the one whose 3D is proven, else what gpu_vulkan=auto takes.
fn first_proven(asked: &str, usable: impl Fn(&str) -> Result<&'static str, String>) -> Result<&'static str, String> {
    let proven = PROVEN_3D.iter().filter(|_| asked == AUTO).find_map(|k| usable(k).ok());
    proven.map_or_else(|| usable(asked), Ok)
}

/// The card, and why it is not a faster one.
pub fn choose(set: &Value, system: &Value, here: &Here) -> (&'static str, Option<String>) {
    let std = |why: &str| ("std", Some(why.to_string()));
    if !system["drivers"].is_array() {
        return std("which drivers the guest has is not known; gpu=virtio takes it anyway");
    }
    if !settings::offered(system, "gpu", "virtio") {
        return std("the guest has no virtio-gpu driver");
    }
    if settings::on(set, "iommu") {
        return std("iommu=on does not go with VirtIO devices");
    }
    if !here.own_qemu {
        return std("macOS needs Anthem's own QEMU for a virtio-gpu");
    }
    let flat = |why: String| ("virtio", Some(why));
    if !settings::offered(system, "gpu", "virtio-3d") {
        return flat("the guest has no 3D driver".into());
    }
    if settings::on(set, "qemu_window") {
        return flat("qemu_window=on does not go with 3D".into());
    }
    if !here.gl {
        return flat("this QEMU is built without virtio-gpu 3D".into());
    }
    match &here.vulkan {
        Err(why) => flat(why.clone()),
        Ok(kind) if settings::text(set, "gpu_vulkan") == AUTO && !PROVEN_3D.contains(kind) => {
            flat(format!("3D is not proven on this host's Vulkan driver ({kind}); gpu=virtio-3d takes it anyway"))
        }
        Ok(_) => ("virtio-3d", None),
    }
}

/// The machine with gpu=auto replaced by the card it gets, and why it is not a faster one; None: its card is named.
/// `failed`: why the 3D that was tried a moment ago did not start.
pub fn resolved(m: &Machine, program: &Path, own: bool, failed: Option<&str>) -> Option<(Machine, &'static str, Option<String>)> {
    if settings::text(m.settings(), "gpu") != AUTO {
        return None;
    }
    let mut here = Here::look(m.settings(), program, own);
    if let Some(why) = failed {
        here.vulkan = Err(format!("QEMU did not start with 3D: {why}"));
    }
    let (gpu, why) = choose(m.settings(), &m.meta["system"], &here);
    let mut meta = m.meta.clone();
    meta["settings"]["gpu"] = json!(gpu);
    if let ("virtio-3d", Ok(kind)) = (gpu, &here.vulkan) {
        // (the driver that was chosen, not the first one there is)
        meta["settings"]["gpu_vulkan"] = json!(kind);
    }
    if gpu == "virtio" && !here.udmabuf {
        meta["settings"]["gpu_blob"] = json!("off");
    }
    Some((Machine { id: m.id.clone(), dir: m.dir.clone(), meta }, gpu, why))
}

/// The machine's file of a start that 3D failed: what QEMU said, and when. It stays until a start with 3D runs.
const FAILED: &str = "3d-failed.json";

/// Written by the run: 3D that gpu=auto chose did not start (`Some`), or it runs (None).
pub fn remember(m: &Machine, failed: Option<&str>) {
    let file = m.dir.join(FAILED);
    let _ = match failed {
        Some(why) => std::fs::write(file, json!({"why": why, "at": crate::machine::now()}).to_string()),
        None => std::fs::remove_file(file),
    };
}

/// For a window: {"auto", "card": the one it runs with, or would start with, "why": why gpu=auto took no faster one,
/// "failed": {"why", "at"} of the last start whose 3D QEMU could not start}. `run`: the state of its run, if it runs.
pub fn status(m: &Machine, run: Option<&Value>) -> Value {
    let named = settings::text(m.settings(), "gpu");
    let auto = named == AUTO;
    let failed = || std::fs::read(m.dir.join(FAILED)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let (card, why) = match run {
        // (null: a run that has not written it down yet)
        Some(r) => (r["gpu"].clone(), r["gpu_why"].clone()),
        None if auto => {
            let chosen = settings::text(m.settings(), "qemu");
            let (program, own) = if chosen.is_empty() { crate::paths::qemu().unwrap_or_default() } else { (chosen.into(), true) };
            resolved(m, &program, own, None).map_or((Value::Null, Value::Null), |r| (json!(r.1), json!(r.2)))
        }
        None => (json!(named), Value::Null),
    };
    let why = match std_why(&m.meta["system"]) {
        Some(w) if card == "std" && !auto && m.meta["kind"] != "installer" => json!(w),
        _ => why,
    };
    json!({"auto": auto, "card": card, "why": why, "failed": if auto { failed() } else { None }})
}

/// The card in a QEMU command line.
pub fn card_of(args: &[String]) -> &'static str {
    let has = |d: &str| args.iter().any(|a| a.starts_with(d));
    if has("virtio-vga-gl") || has("virtio-gpu-gl") {
        "virtio-3d"
    } else if has("virtio-vga") || has("virtio-gpu") {
        "virtio"
    } else {
        "std"
    }
}

/// The card a machine has: the one it runs with, or would start with.
pub fn card(m: &Machine) -> String {
    let named = settings::text(m.settings(), "gpu");
    if named != AUTO {
        return named;
    }
    // (a run's state file goes with the run)
    let run = std::fs::read(m.run_dir().join(crate::runner::STATE_FILE)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    if let Some(running) = run.as_ref().and_then(|r| r["gpu"].as_str()) {
        return running.to_string();
    }
    let chosen = settings::text(m.settings(), "qemu");
    let (program, own) = if chosen.is_empty() { crate::paths::qemu().unwrap_or_default() } else { (chosen.into(), true) };
    resolved(m, &program, own, None).map_or("std", |r| r.1).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(kind: Result<&'static str, String>) -> Here {
        Here { own_qemu: true, gl: true, vulkan: kind, udmabuf: true }
    }

    #[test]
    fn of_two_cards_the_proven_one() {
        let two = |k: &str| match k {
            "auto" | "nvidia" => Ok("nvidia"),
            "amd" => Ok("amd"),
            _ => Err("not here".to_string()),
        };
        assert_eq!(first_proven("auto", two), Ok("amd"));
        assert_eq!(first_proven("nvidia", two), Ok("nvidia"), "one asked for by name stays");
        let one = |k: &str| if k == "auto" { Ok("intel") } else { Err("not here".to_string()) };
        assert_eq!(first_proven("auto", one), Ok("intel"));
    }

    /// 0.1.5's virtio-gpu driver needs a boot argument: its machines have Standard VGA, and that is said with the reason.
    #[test]
    fn standard_vga_is_said_with_its_reason() {
        let old = json!({"drivers": ["nvme"], "defaults": {"nic": "e1000e"}});
        let new = json!({"drivers": ["nvme", "virtio-gpu"], "defaults": {"gpu": AUTO}});
        assert!(std_why(&old).unwrap().starts_with("Standard VGA: ") && std_why(&new).is_none() && std_why(&json!({})).is_none());
        let of = |system: &Value, gpu: &str| {
            let m = Machine { id: "g".into(), dir: "/nonexistent".into(), meta: json!({"settings": {"gpu": gpu}, "system": system}) };
            status(&m, None)["why"].clone()
        };
        assert_eq!(of(&old, "std"), json!(std_why(&old)));
        assert_eq!((of(&new, "std"), of(&old, "virtio")), (Value::Null, Value::Null), "a card set by hand needs no reason");
    }

    #[test]
    fn a_failed_3d_start_is_known_until_one_runs() {
        let dir = std::env::temp_dir().join(format!("anthem-3d-failed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut m = Machine { id: "g".into(), dir: dir.clone(), meta: json!({"settings": {"gpu": "auto"}}) };
        let run = json!({"gpu": "virtio", "gpu_why": "QEMU did not start with 3D: egl: no config"});
        assert_eq!(status(&m, Some(&run))["failed"], Value::Null);
        remember(&m, Some("egl: no config"));
        let s = status(&m, Some(&run));
        assert_eq!((&s["card"], &s["why"], &s["failed"]["why"]), (&json!("virtio"), &run["gpu_why"], &json!("egl: no config")));
        // switched off it is still known, for the next start; not once a card is named
        assert_eq!(status(&m, None)["failed"]["why"], "egl: no config");
        m.meta["settings"]["gpu"] = json!("virtio");
        assert_eq!(status(&m, None), json!({"auto": false, "card": "virtio", "why": null, "failed": null}));
        m.meta["settings"]["gpu"] = json!("auto");
        remember(&m, None);
        assert_eq!(status(&m, None)["failed"], Value::Null);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_fastest_card_the_host_and_the_guest_can_do() {
        let new = json!({"drivers": ["AnathemaFB", "AnathemaMetal"], "defaults": {}});
        let set = json!({"gpu": "auto"});
        let gpu = |set: &Value, system: &Value, h: &Here| choose(set, system, h);
        assert_eq!(gpu(&set, &new, &here(Ok("amd"))), ("virtio-3d", None));
        // the host cannot: 2D, with the reason
        let (g, why) = gpu(&set, &new, &here(Err("no Vulkan driver".into())));
        assert_eq!((g, why.as_deref()), ("virtio", Some("no Vulkan driver")));
        assert_eq!(gpu(&set, &new, &Here { gl: false, ..here(Ok("amd")) }).0, "virtio");
        assert_eq!(gpu(&json!({"gpu": "auto", "qemu_window": "on"}), &new, &here(Ok("amd"))).0, "virtio");
        // a driver nobody has seen macOS's desktop with: only when it is asked for by name
        let (g, why) = gpu(&set, &new, &here(Ok("lavapipe")));
        assert_eq!(g, "virtio");
        assert!(why.unwrap().contains("lavapipe"));
        // the guest cannot, or the QEMU: the standard VGA
        assert_eq!(gpu(&set, &json!({"drivers": ["AnathemaFB"], "defaults": {}}), &here(Ok("amd"))).0, "virtio");
        assert_eq!(gpu(&set, &json!({"drivers": [], "defaults": {}}), &here(Ok("amd"))).0, "std");
        assert_eq!(gpu(&set, &Value::Null, &here(Ok("amd"))).0, "std");
        assert_eq!(gpu(&set, &new, &Here { own_qemu: false, ..here(Ok("amd")) }).0, "std");
        assert_eq!(gpu(&json!({"gpu": "auto", "iommu": "on"}), &new, &here(Ok("amd"))).0, "std");
    }
}
