//! gpu=virtio-3d: which of this computer's Vulkan drivers the guest gets through Venus, and the
//! render node QEMU's display draws on.
//!
//! Venus hands the guest every Vulkan driver the host's loader finds, the processor's lavapipe as
//! well, and a guest takes the first it is given. So QEMU is started with VK_DRIVER_FILES naming the
//! one driver the machine is to have: a graphics card's (`gpu_vulkan=auto`: the first of NVIDIA,
//! AMD, Intel, then any other card, whose kernel driver has a render node here), or the one the
//! setting names. lavapipe only when it is asked for.

use anyhow::{bail, Result};
use std::path::{Path, PathBuf};

/// A driver's manifest (an ICD file) and what it is for.
#[derive(Clone, Debug, PartialEq)]
pub struct Icd {
    pub file: PathBuf,
    /// nvidia, amd, intel, lavapipe or other
    pub kind: &'static str,
    /// The kernel drivers of the cards it drives (a render node's device/driver), none for lavapipe.
    pub kernel: &'static [&'static str],
}

/// What the machine gets: VK_DRIVER_FILES and the render node for `-display egl-headless`.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub icd: PathBuf,
    pub kind: &'static str,
    pub rendernode: Option<PathBuf>,
}

/// The Vulkan loader's folders for drivers' manifests, in its order (the system's ones).
pub fn icd_dirs() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let home = env("HOME").unwrap_or_default();
    let mut dirs = vec![PathBuf::from(env("XDG_CONFIG_HOME").unwrap_or(format!("{home}/.config")))];
    dirs.extend(env("XDG_CONFIG_DIRS").unwrap_or("/etc/xdg".into()).split(':').map(PathBuf::from));
    dirs.push("/etc".into());
    dirs.push(PathBuf::from(env("XDG_DATA_HOME").unwrap_or(format!("{home}/.local/share"))));
    dirs.extend(env("XDG_DATA_DIRS").unwrap_or("/usr/local/share:/usr/share".into()).split(':').map(PathBuf::from));
    dirs.into_iter().map(|d| d.join("vulkan/icd.d")).collect()
}

/// What a driver library is, by its name. None: not one a machine can be given (Mesa's Venus and
/// other guest-side drivers, Windows' dzn).
fn classify(library: &str) -> Option<(&'static str, &'static [&'static str])> {
    let name = Path::new(library).file_name()?.to_string_lossy().to_lowercase();
    Some(match name.as_str() {
        n if n.contains("nvidia") => ("nvidia", &["nvidia"]),
        n if n.contains("nouveau") => ("nvidia", &["nouveau"]),
        n if n.contains("radeon") || n.contains("amdvlk") => ("amd", &["amdgpu", "radeon"]),
        n if n.contains("intel") => ("intel", &["i915", "xe"]),
        n if n.contains("lvp") => ("lavapipe", &[]),
        n if n.contains("virtio") || n.contains("gfxstream") || n.contains("dzn") => return None,
        _ => ("other", &[]),
    })
}

/// The drivers in these folders, 64-bit ones only, each file once (the first folder that has a name wins).
pub fn icds(dirs: &[PathBuf]) -> Vec<Icd> {
    let mut out: Vec<Icd> = Vec::new();
    let mut seen = Vec::new();
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(d) else { continue };
        let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
        files.sort();
        for f in files {
            let name = f.file_name().unwrap_or_default().to_os_string();
            if seen.contains(&name) {
                continue;
            }
            seen.push(name);
            let Ok(text) = std::fs::read_to_string(&f) else { continue };
            let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
            let lib = json["ICD"]["library_path"].as_str().unwrap_or_default();
            // (32-bit drivers' manifests sit beside the 64-bit ones; the 64-bit QEMU cannot load them)
            if lib.contains("lib32") || lib.contains("i386") || f.to_string_lossy().contains("i686") {
                continue;
            }
            if let Some((kind, kernel)) = classify(lib) {
                out.push(Icd { file: f, kind, kernel });
            }
        }
    }
    out
}

/// The render nodes there are, each with its kernel driver: (/dev/dri/renderD128, "nvidia").
pub fn render_nodes(sys_drm: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(sys_drm) else { return out };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.starts_with("renderD") {
            continue;
        }
        if let Ok(driver) = std::fs::read_link(e.path().join("device/driver")) {
            let driver = driver.file_name().unwrap_or_default().to_string_lossy().to_string();
            out.push((PathBuf::from("/dev/dri").join(&name), driver));
        }
    }
    out.sort();
    out
}

/// The driver `wanted` (a gpu_vulkan value) among these, with its render node.
pub fn choose(wanted: &str, icds: &[Icd], nodes: &[(PathBuf, String)]) -> Result<Choice> {
    let node_of = |i: &Icd| nodes.iter().find(|(_, d)| i.kernel.contains(&d.as_str())).map(|(p, _)| p.clone());
    let cards = || icds.iter().filter(|i| i.kind != "lavapipe");
    let found = match wanted {
        "auto" => ["nvidia", "amd", "intel", "other"].iter().find_map(|k| cards().find(|i| i.kind == *k && node_of(i).is_some())),
        "lavapipe" => icds.iter().find(|i| i.kind == "lavapipe"),
        k => cards().find(|i| i.kind == k && node_of(i).is_some()).or_else(|| cards().find(|i| i.kind == k)),
    };
    let Some(i) = found else {
        let have: Vec<&str> = icds.iter().map(|i| i.kind).collect();
        let have = if have.is_empty() { "none".to_string() } else { have.join(", ") };
        match wanted {
            "auto" => bail!(
                "gpu=virtio-3d found no Vulkan driver for a graphics card of this computer (drivers found: {have}). \
                 Install your card's Vulkan driver, or set gpu_vulkan=lavapipe (the processor draws: slow, for tests)"
            ),
            "lavapipe" => bail!("gpu_vulkan=lavapipe: Mesa's lavapipe is not installed (Debian: mesa-vulkan-drivers; Arch: vulkan-swrast)"),
            k => bail!("gpu_vulkan={k}: no Vulkan driver of that kind is installed here (drivers found: {have})"),
        }
    };
    // lavapipe draws on the processor: the display may use any render node (QEMU takes the first then)
    let rendernode = if i.kind == "lavapipe" { None } else { node_of(i) };
    Ok(Choice { icd: i.file.clone(), kind: i.kind, rendernode })
}

/// The choice for this computer.
pub fn for_machine(wanted: &str) -> Result<Choice> {
    choose(wanted, &icds(&icd_dirs()), &render_nodes(Path::new("/sys/class/drm")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icd(file: &str, lib: &str) -> Icd {
        let (kind, kernel) = classify(lib).unwrap();
        Icd { file: file.into(), kind, kernel }
    }

    #[test]
    fn drivers_are_told_apart_by_their_library() {
        assert_eq!(classify("libGLX_nvidia.so.0").unwrap().0, "nvidia");
        assert_eq!(classify("/usr/lib/libvulkan_radeon.so").unwrap().0, "amd");
        assert_eq!(classify("/usr/lib/libvulkan_intel.so").unwrap().0, "intel");
        assert_eq!(classify("/usr/lib/libvulkan_lvp.so").unwrap().0, "lavapipe");
        assert_eq!(classify("/usr/lib/libvulkan_asahi.so").unwrap().0, "other");
        assert!(classify("/usr/lib/libvulkan_virtio.so").is_none());
    }

    #[test]
    fn auto_takes_the_card_and_never_lavapipe() {
        let icds = vec![icd("/i/lvp_icd.json", "libvulkan_lvp.so"), icd("/i/nvidia_icd.json", "libGLX_nvidia.so.0")];
        let nodes = vec![(PathBuf::from("/dev/dri/renderD128"), "nvidia".to_string())];
        let c = choose("auto", &icds, &nodes).unwrap();
        assert_eq!((c.icd.to_str().unwrap(), c.kind), ("/i/nvidia_icd.json", "nvidia"));
        assert_eq!(c.rendernode, Some(PathBuf::from("/dev/dri/renderD128")));
        // only lavapipe: auto refuses rather than give the guest the processor
        assert!(choose("auto", &icds[..1], &nodes).is_err());
        let l = choose("lavapipe", &icds, &nodes).unwrap();
        assert_eq!((l.kind, l.rendernode), ("lavapipe", None));
    }

    #[test]
    fn auto_skips_a_driver_without_its_card() {
        // Intel's and NVIDIA's drivers installed, only an AMD card... and its driver
        let icds = vec![
            icd("/i/intel_icd.json", "libvulkan_intel.so"),
            icd("/i/nvidia_icd.json", "libGLX_nvidia.so.0"),
            icd("/i/radeon_icd.json", "libvulkan_radeon.so"),
        ];
        let nodes = vec![(PathBuf::from("/dev/dri/renderD129"), "amdgpu".to_string())];
        let c = choose("auto", &icds, &nodes).unwrap();
        assert_eq!((c.kind, c.rendernode), ("amd", Some(PathBuf::from("/dev/dri/renderD129"))));
        assert!(choose("auto", &icds[..2], &nodes).is_err());
    }

    #[test]
    fn manifests_are_read_from_the_folders() {
        let d = std::env::temp_dir().join(format!("anthem-vulkan-{}", std::process::id()));
        let (a, b) = (d.join("a"), d.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let write = |p: PathBuf, lib: &str| std::fs::write(p, format!(r#"{{"ICD": {{"library_path": "{lib}"}}}}"#)).unwrap();
        write(a.join("nvidia_icd.json"), "libGLX_nvidia.so.0");
        write(b.join("nvidia_icd.json"), "/elsewhere/libGLX_nvidia.so.0");
        write(b.join("lvp_icd.x86_64.json"), "/usr/lib/libvulkan_lvp.so");
        write(b.join("lvp_icd.i686.json"), "/usr/lib32/libvulkan_lvp.so");
        write(b.join("virtio_icd.json"), "libvulkan_virtio.so");
        let found = icds(&[a.clone(), b.clone()]);
        let _ = std::fs::remove_dir_all(&d);
        let files: Vec<_> = found.iter().map(|i| i.file.clone()).collect();
        assert_eq!(files, vec![a.join("nvidia_icd.json"), b.join("lvp_icd.x86_64.json")]);
    }
}
