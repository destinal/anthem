//! The engine: an Anathema checkout, whose pipeline builds what a machine starts from. Anthem
//! does not build sticks itself; it runs Anathema's own step for it (70-stick-portable.sh) with the
//! switches a machine's settings ask for, in a build folder of Anthem's own, and puts the result
//! into the machine. The checkout and the user's pipeline folders are read, never written to.
//!
//! What the stick build needs, kept in the work folder's `work.json` under "engine":
//! - `checkout`: the Anathema repository;
//! - `kdk`: the folder with Apple's Kernel Debug Kit as Anathema's pipeline extracts it
//!   (its KDK_DIR: k_26C5056a/kdk_files/System/Library/...), for the kernel and Apple's kexts;
//! - `sdk`: a MacOSX.sdk with Kernel.framework's headers (Anathema's fetch_kernel_headers.py),
//!   for building Anathema's own kexts.
//!
//! Both of Apple's come from Apple under Apple's licences, through Anathema's tools, which ask the
//! user to read and accept them; nothing here downloads either.

use crate::machine::Machine;
use crate::{paths, settings};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub(crate) const PIPELINE: &str = "tools/m27/r273/pipeline";
const STICK_STEP: &str = "70-stick-portable.sh";
/// The build the pipeline is for: the KDK's folder is named after it.
const BUILD: &str = "26C5056a";

#[derive(Clone, Debug, PartialEq)]
pub struct Engine {
    pub checkout: PathBuf,
    pub kdk: PathBuf,
    pub sdk: PathBuf,
}

fn work_json() -> Value {
    std::fs::read(paths::work_file())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn path_of(v: &Value) -> PathBuf {
    PathBuf::from(v.as_str().unwrap_or(""))
}

/// What is written down, whether or not it is all there (`describe` says).
pub fn load() -> Option<Engine> {
    let e = &work_json()["engine"];
    e.is_object().then(|| Engine { checkout: path_of(&e["checkout"]), kdk: path_of(&e["kdk"]), sdk: path_of(&e["sdk"]) })
}

pub(crate) fn kernel_of(kdk: &Path) -> PathBuf {
    kdk.join(format!("k_{BUILD}/kdk_files/System/Library/Kernels/kernel"))
}

pub(crate) fn headers_of(sdk: &Path) -> PathBuf {
    sdk.join("System/Library/Frameworks/Kernel.framework/Headers")
}

/// `export KEY=value` in a pipeline folder's config.local.sh, with $WORK and ~ filled in.
fn exported(config: &str, key: &str, work: &Path) -> Option<PathBuf> {
    let line = config
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .find_map(|l| l.strip_prefix("export ")?.strip_prefix(key)?.strip_prefix('='))?;
    let v = line.split_whitespace().next()?.trim_matches(['"', '\'']);
    let v = v.replace("${WORK}", &work.to_string_lossy()).replace("$WORK", &work.to_string_lossy());
    let v = match v.strip_prefix("~/") {
        Some(rest) => std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(rest),
        None => PathBuf::from(v),
    };
    Some(v)
}

/// Changes what is written down. `changes`: {"checkout": PATH, "kdk": PATH, "sdk": PATH}, and
/// "work": a folder Anathema's pipeline has worked in, from which the KDK and the SDK are taken
/// where they are there. Each is checked before anything is written.
pub fn set(changes: &Value) -> Result<Engine> {
    let Some(changes) = changes.as_object() else { bail!("the engine is set with KEY=PATH: checkout, work, kdk, sdk") };
    let mut e = load().unwrap_or(Engine { checkout: PathBuf::new(), kdk: PathBuf::new(), sdk: PathBuf::new() });
    let full = |v: &Value| -> Result<PathBuf> {
        let p = path_of(v);
        std::fs::canonicalize(&p).with_context(|| format!("there is no {}", p.display()))
    };
    for (k, v) in changes {
        match k.as_str() {
            "checkout" => {
                let p = full(v)?;
                if !p.join(PIPELINE).join(STICK_STEP).is_file() {
                    bail!("{} is not an Anathema checkout with the Linux pipeline ({PIPELINE}/{STICK_STEP} is not there)", p.display());
                }
                e.checkout = p;
            }
            "work" => {
                let w = full(v)?;
                let config = std::fs::read_to_string(w.join("config.local.sh")).unwrap_or_default();
                let kdk = exported(&config, "KDK_DIR", &w).unwrap_or_else(|| w.join("kdk"));
                let sdk = w.join("sdk/MacOSX.sdk");
                let (has_kdk, has_sdk) = (kernel_of(&kdk).is_file(), headers_of(&sdk).is_dir());
                if !has_kdk && !has_sdk {
                    bail!(
                        "{} has neither an extracted KDK ({}) nor the SDK's kernel headers ({})",
                        w.display(),
                        kernel_of(&kdk).display(),
                        headers_of(&sdk).display()
                    );
                }
                if has_kdk {
                    e.kdk = kdk;
                }
                if has_sdk {
                    e.sdk = sdk;
                }
            }
            "kdk" => {
                let p = full(v)?;
                if !kernel_of(&p).is_file() {
                    bail!(
                        "{} is not a KDK folder as Anathema's pipeline extracts it: there is no {}",
                        p.display(),
                        kernel_of(&p).display()
                    );
                }
                e.kdk = p;
            }
            "sdk" => {
                let p = full(v)?;
                if !headers_of(&p).is_dir() {
                    bail!("{} is not a MacOSX.sdk with the kernel's headers: there is no {}", p.display(), headers_of(&p).display());
                }
                e.sdk = p;
            }
            other => bail!("the engine has checkout, work, kdk and sdk, not \"{other}\""),
        }
    }
    let mut w = work_json();
    w["engine"] = json!({"checkout": e.checkout, "kdk": e.kdk, "sdk": e.sdk});
    std::fs::create_dir_all(paths::work())?;
    std::fs::write(paths::work_file(), crate::jsonfmt::to_string(&w))?;
    Ok(e)
}

pub(crate) fn git(checkout: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").arg("-C").arg(checkout).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
}

/// The programs the stick build runs.
const TOOLS: &[(&str, &str)] = &[
    ("bash", "the pipeline's steps"),
    ("python3", "the pipeline's steps"),
    ("cargo", "Anathema's loader, its kext linker and kext collection builder"),
    ("clang", "Anathema's kexts"),
    ("mkfs.vfat", "the stick's file system (dosfstools)"),
    ("mcopy", "files into the stick's image (mtools)"),
    ("md5sum", "the pipeline's checks"),
];

pub(crate) fn tool(name: &str) -> Option<PathBuf> {
    paths::on_path(name).or_else(|| ["/usr/sbin", "/sbin"].iter().map(|d| Path::new(d).join(name)).find(|p| p.is_file()))
}

/// What is set, what the checkout can do, and what is missing, in words.
pub fn describe() -> Value {
    let Some(e) = load() else {
        return json!({"set": false, "missing": ["No engine is set: anthem engine set checkout=<an Anathema checkout> work=<its pipeline's work folder>"]});
    };
    let pipeline = e.checkout.join(PIPELINE);
    let step = std::fs::read_to_string(pipeline.join(STICK_STEP)).unwrap_or_default();
    let can = json!({
        "stick": !step.is_empty(),
        // (the switches of the stick build Anthem's settings turn on, and the driver gpu=virtio needs)
        "headless": step.contains("M27_HEADLESS"),
        "framebuffer": step.contains("M27_FB"),
        "virtio_gpu": e.checkout.join("tools/m27/kext/AnathemaFB/hw_virtio.cpp").is_file(),
        "extra_kexts": step.contains("M27_KC_EXTRA_ROOTS"),
        "vtd": step.contains("M27_VTD"),
        "laptop": step.contains("M27_LAPTOP"),
    });
    let mut missing = Vec::new();
    if step.is_empty() {
        missing.push(format!("{} is not an Anathema checkout with the Linux pipeline", e.checkout.display()));
    } else if can["headless"] == false {
        missing.push(
            "this checkout's stick build has no M27_HEADLESS: it is older than the serial and VirtIO kexts a machine needs".to_string(),
        );
    }
    if !kernel_of(&e.kdk).is_file() {
        missing.push(format!("no extracted Kernel Debug Kit {BUILD} (kdk=FOLDER; Anathema: anathema-media kdk fetch and extract)"));
    }
    if !headers_of(&e.sdk).is_dir() {
        missing.push("no MacOSX.sdk with the kernel's headers (sdk=FOLDER; Anathema: tools/m27/kext/fetch_kernel_headers.py)".to_string());
    }
    let tools: serde_json::Map<String, Value> = TOOLS.iter().map(|(t, _)| (t.to_string(), json!(tool(t)))).collect();
    for (t, what) in TOOLS {
        if tool(t).is_none() {
            missing.push(format!("the program {t} is not installed ({what})"));
        }
    }
    json!({
        "set": true, "checkout": e.checkout, "kdk": e.kdk, "sdk": e.sdk,
        "commit": git(&e.checkout, &["rev-parse", "--short", "HEAD"]), "branch": git(&e.checkout, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "changed": git(&e.checkout, &["status", "--porcelain", "--untracked-files=no"]).map(|s| s.lines().count()).unwrap_or(0),
        "can": can, "tools": tools, "missing": missing,
    })
}

/// boot-uuid in the stick's anathema/xargs.txt: the volume the loader tells the kernel to start from.
pub fn boot_uuid(stick: &Path) -> Result<String> {
    let mtype = tool("mtype").ok_or_else(|| anyhow!("the program mtype is not installed (mtools): it reads the stick's image"))?;
    let out = Command::new(mtype).env("MTOOLS_SKIP_CHECK", "1").arg("-i").arg(stick).arg("::/anathema/xargs.txt").output()?;
    if !out.status.success() {
        bail!("{} has no anathema/xargs.txt: {}", stick.display(), String::from_utf8_lossy(&out.stderr).trim());
    }
    uuid_in(&String::from_utf8_lossy(&out.stdout)).ok_or_else(|| anyhow!("{}'s xargs.txt has no boot-uuid", stick.display()))
}

fn uuid_in(xargs: &str) -> Option<String> {
    let u = xargs.split_whitespace().find_map(|w| w.strip_prefix("boot-uuid="))?;
    let ok =
        u.len() == 36 && u.chars().enumerate().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() });
    (ok && u.chars().any(|c| c != '0' && c != '-')).then(|| u.to_uppercase())
}

/// The stick build's switches for a machine's settings.
pub fn stick_switches(set: &Value) -> Vec<(&'static str, String)> {
    // every machine: Anathema's kexts built here, the serial and VirtIO kexts and pvpanic (M27_HEADLESS:
    // the name is the pipeline's, a desktop needs them as well), Ethernet, every processor
    let mut env =
        vec![("M27_KEXT_LINUX", "1".to_string()), ("M27_HEADLESS", "1".into()), ("M27_NET", "1".into()), ("M27_CPUS", "0".into())];
    if settings::text(set, "iommu") == "on" {
        // VT-d instead of dart=0: the stick keeps the DMAR table visible (experimental)
        env.push(("M27_VTD", "1".into()));
    }
    if settings::text(set, "gpu") == "virtio" {
        // AnathemaFB takes the display over (anfb=1), which its virtio-gpu backend needs
        env.push(("M27_FB", "1".into()));
        env.push(("M27_ANFB", "1".into()));
    }
    if settings::on(set, "laptop") {
        // Anathema's drivers for a battery, a lid, the panel's brightness, the touchpad
        env.push(("M27_LAPTOP", "1".into()));
    }
    // the Ethernet card's driver, where it is not one every stick has (AnathemaGbE, with M27_NET, drives e1000e
    // and i219): the switch of the stick build that adds it
    match settings::text(set, "nic").as_str() {
        "rtl8111" | "rtl8111h" => env.push(("M27_NET_RE", "1".into())),
        "rtl8125" => env.push(("M27_NET_RGE", "1".into())),
        "i226" => env.push(("M27_NET_IGC", "1".into())),
        "i210" | "i350" | "igb" => env.push(("M27_NET_EM", "1".into())),
        "aqc107" | "aqc113" => env.push(("M27_NET_AQ", "1".into())),
        "bcm57766" => env.push(("M27_NET_BGE", "1".into())),
        "ar8171" => env.push(("M27_NET_ALC", "1".into())),
        "rtl8126" => env.push(("M27_NET_RGE", "1".into())),
        "x550" | "x520" => env.push(("M27_NET_IX", "1".into())),
        "rtl8153" | "rtl8156" => env.push(("M27_NET_URE", "1".into())),
        "ax88179" => env.push(("M27_NET_AXEN", "1".into())),
        "yukon" => env.push(("M27_NET_MSK", "1".into())),
        _ => {}
    }
    if matches!(settings::text(set, "wifi").as_str(), "ax200" | "ax201") {
        // AnxWiFi80211: a real macOS Wi-Fi interface, so System Settings and the menu bar scan and join
        env.push(("M27_WIFI", "native".into()));
    }
    env
}

/// Runs a command to its end. What it says on either stream is written to `log` and given to `say`
/// a line at a time: (the line, whether it is a passing one - a progress line ended by a carriage
/// return, as curl draws them - that the next one replaces). Err with its last lines.
pub(crate) fn run_watched(cmd: &mut Command, log: &Path, say: &dyn Fn(&str, bool)) -> Result<()> {
    use std::io::{Read, Write};
    // The checkout chooses its own Rust (rust-toolchain.toml, with the UEFI target for the loader).
    // A program started by cargo has cargo's choice in its environment, which would win over the
    // checkout's: the loader's target was then "missing" (2026-12-14).
    for k in ["RUSTUP_TOOLCHAIN", "CARGO", "RUSTC", "RUSTDOC", "RUSTFLAGS", "CARGO_MANIFEST_DIR"] {
        cmd.env_remove(k);
    }
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(log)?;
    // (one pipe for both: the steps log to standard error)
    let (mut reader, writer) = std::io::pipe()?;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(writer.try_clone()?)
        .stderr(writer)
        .spawn()
        .with_context(|| format!("starting {:?}", cmd.get_program()))?;
    // (the command's own copies of the pipe's writing end are the only ones left: reading ends with it)
    drop(std::mem::replace(cmd, Command::new("true")));
    let mut last: Vec<String> = Vec::new();
    let mut line: Vec<u8> = Vec::new();
    let mut buf = [0u8; 8192];
    let take = |line: &mut Vec<u8>, passing: bool, file: &mut std::fs::File, last: &mut Vec<String>| {
        let text = String::from_utf8_lossy(line).trim_end().to_string();
        line.clear();
        if text.is_empty() {
            return;
        }
        say(&text, passing);
        if !passing {
            let _ = writeln!(file, "{text}");
            last.push(text);
            if last.len() > 8 {
                last.remove(0);
            }
        }
    };
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        for &b in &buf[..n] {
            match b {
                b'\n' => take(&mut line, false, &mut file, &mut last),
                b'\r' => take(&mut line, true, &mut file, &mut last),
                _ => line.push(b),
            }
        }
    }
    take(&mut line, false, &mut file, &mut last);
    let st = child.wait()?;
    if !st.success() {
        bail!("it failed ({st}); its log is {}:\n{}", log.display(), last.join("\n"));
    }
    Ok(())
}

fn run_logged(cmd: &mut Command, log: &Path, say: &dyn Fn(&str)) -> Result<()> {
    run_watched(cmd, log, &|line, passing| {
        if !passing {
            say(line)
        }
    })
}

/// Builds the machine's stick anew for its settings and puts it in the machine's folder (the one
/// before is kept as stick.prev.img). The machine has to be off.
pub fn build_stick(m: &mut Machine, say: &dyn Fn(&str)) -> Result<Value> {
    let e = load().ok_or_else(|| anyhow!("no engine is set (anthem engine set checkout=... work=...)"))?;
    let d = describe();
    if let Some(first) = d["missing"].as_array().and_then(|a| a.first()).and_then(Value::as_str) {
        bail!("the engine cannot build a stick yet: {first} (anthem engine)");
    }
    if settings::text(m.settings(), "gpu") == "virtio" && d["can"]["virtio_gpu"] == false {
        bail!("gpu=virtio needs AnathemaFB's virtio-gpu backend, which this Anathema checkout ({}) does not have", e.checkout.display());
    }
    if settings::on(m.settings(), "iommu") && d["can"]["vtd"] == false {
        // (its stick would boot with dart=0, and macOS would leave the IOMMU unused without a word)
        bail!("iommu=on needs a stick built for VT-d (M27_VTD), which this Anathema checkout ({}) does not have", e.checkout.display());
    }
    if settings::on(m.settings(), "laptop") && d["can"]["laptop"] == false {
        bail!(
            "laptop=on needs a stick with Anathema's laptop drivers (M27_LAPTOP), which this Anathema checkout ({}) does not have",
            e.checkout.display()
        );
    }
    if m.running() {
        bail!("switch the machine off first: its stick is read while it starts");
    }
    let uuid = boot_uuid(&m.stick())?;
    let home = paths::work().join("engine");
    let (build, target) = (home.join("build"), home.join("target"));
    std::fs::create_dir_all(&build)?;
    // one build at a time in the build folder
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(home.join("build.lock"))?;
    if lock.try_lock().is_err() {
        say("Another stick is being built: waiting for it");
        lock.lock()?;
    }
    let log = m.dir.join("stick-build.log");
    let _ = std::fs::remove_file(&log);
    let kextld = target.join("release/anathema-kextld");
    say("Anathema's kext linker (anathema-kextld)");
    let mut cargo = Command::new("cargo");
    cargo
        .args(["build", "--release", "-q", "-p", "anathema-kc", "--bin", "anathema-kextld"])
        .current_dir(&e.checkout)
        .env("CARGO_TARGET_DIR", &target);
    run_logged(&mut cargo, &log, say).context("building anathema-kextld")?;
    std::fs::write(build.join("target_uuid"), format!("{uuid}\n"))?;
    let switches = stick_switches(m.settings());
    say(&format!("The stick ({STICK_STEP} {})", switches.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" ")));
    let mut step = Command::new("bash");
    step.arg(e.checkout.join(PIPELINE).join(STICK_STEP))
        .env("WORK", &build)
        .env("DEB", "local")
        .env("DEBDIR", build.join("deb"))
        .env("KDK_DIR", &e.kdk)
        .env("SDK", &e.sdk)
        .env("KEXTLD", &kextld)
        .env("CARGO_TARGET_DIR", &target)
        .envs(switches.iter().map(|(k, v)| (*k, v.as_str())));
    // (switches of a shell this was started from must not leak into the build)
    for k in [
        "M27_WIFI",
        "M27_FB",
        "M27_ANFB",
        "M27_LAPTOP",
        "M27_KC_EXTRA_ROOTS",
        "M27_AMFI_POLICY",
        "M27_CRASH_DETAIL",
        "ACCEL_KEXT",
        "ACPI_KEXT",
        "USBMAP_KEXT",
        "LOADER_EFI",
    ] {
        if !switches.iter().any(|(s, _)| *s == k) {
            step.env_remove(k);
        }
    }
    run_logged(&mut step, &log, say).context("building the stick")?;
    let made = build.join("stick/stick.img");
    let got = boot_uuid(&made).context("the stick that was built")?;
    if got != uuid {
        bail!("the stick that was built starts from volume {got}, not this machine's {uuid}");
    }
    let new = m.dir.join("stick.img.new");
    std::fs::copy(&made, &new)?;
    let _ = std::fs::rename(m.stick(), m.dir.join("stick.prev.img"));
    std::fs::rename(&new, m.stick())?;
    let about = json!({"built": crate::machine::now(), "engine": d["commit"], "boot_uuid": uuid,
                       "switches": switches.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<serde_json::Map<_, _>>()});
    m.meta["stick"] = about.clone();
    m.save()?;
    say(&format!("The stick is in place; the one before it is {}", m.dir.join("stick.prev.img").display()));
    Ok(about)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_uuid_in_the_loaders_arguments() {
        assert_eq!(
            uuid_in("-v keepsyms=1 boot-uuid=96ff3b73-d914-4135-b7c8-1319de894f26 anfb=1").as_deref(),
            Some("96FF3B73-D914-4135-B7C8-1319DE894F26")
        );
        // the placeholder of a stick that was never given its volume
        assert_eq!(uuid_in("boot-uuid=00000000-0000-0000-0000-000000000000"), None);
        assert_eq!(uuid_in("-v"), None);
        assert_eq!(uuid_in("boot-uuid=nonsense"), None);
    }

    #[test]
    fn a_pipeline_folders_settings() {
        let w = Path::new("/data/m27");
        let c = "# settings\nexport WORK=/data/m27\nexport KDK_DIR=$WORK/kdk   # the kits\nexport DEB=local\n";
        assert_eq!(exported(c, "KDK_DIR", w), Some(PathBuf::from("/data/m27/kdk")));
        assert_eq!(exported(c, "SDK", w), None);
        assert_eq!(exported("export KDK_DIR=\"/k\"", "KDK_DIR", w), Some(PathBuf::from("/k")));
    }

    #[test]
    fn switches_follow_the_settings() {
        let has = |set: Value, k: &str| stick_switches(&set).iter().any(|(s, _)| *s == k);
        assert!(has(json!({}), "M27_HEADLESS") && !has(json!({}), "M27_FB"));
        assert!(has(json!({"gpu": "virtio"}), "M27_FB"));
        assert!(has(json!({"laptop": "on"}), "M27_LAPTOP") && !has(json!({"laptop_lid": "on"}), "M27_LAPTOP"));
        assert!(has(json!({"wifi": "ax200"}), "M27_WIFI") && !has(json!({}), "M27_WIFI"));
    }
}
