//! The engine: an Anathema checkout, whose pipeline builds what a machine starts from. Anthem
//! does not build sticks itself; it runs Anathema's own step for it (70-stick-portable.sh) with the
//! switches a machine's settings ask for, in a build folder of Anthem's own, and puts the result
//! into the machine. The checkout and the user's pipeline folders are read, never written to.
//!
//! There is an engine for each build of macOS (versions.rs): a checkout's loader fits one kernel. What
//! the stick build needs is kept in the work folder's `work.json`, under "engine" for 26C5056a (as
//! before there was a choice) and under "engines" by build for the others:
//! - `checkout`: the Anathema repository;
//! - `kdk`: the folder with Apple's Kernel Debug Kit as Anathema's pipeline extracts it
//!   (its KDK_DIR: k_26C5056a/kdk_files/System/Library/...), for the kernel and Apple's kexts;
//! - `sdk`: a MacOSX.sdk with Kernel.framework's headers (Anathema's fetch_kernel_headers.py),
//!   for building Anathema's own kexts. It is not of a build: that tool takes Apple's newest
//!   public SDK whatever the checkout is for, so an engine without one uses another engine's.
//!
//! Both of Apple's come from Apple under Apple's licences, through Anathema's tools, which ask the
//! user to read and accept them; nothing here downloads either.

use crate::machine::Machine;
use crate::versions::{self, Version};
use crate::{paths, settings};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub(crate) const PIPELINE: &str = "tools/m27/r273/pipeline";
const STICK_STEP: &str = "70-stick-portable.sh";

#[derive(Clone, Debug, PartialEq)]
pub struct Engine {
    pub checkout: PathBuf,
    pub kdk: PathBuf,
    pub sdk: PathBuf,
}

pub(crate) fn work_json() -> Value {
    std::fs::read(paths::work_file())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn path_of(v: &Value) -> PathBuf {
    PathBuf::from(v.as_str().unwrap_or(""))
}

/// A version's entry in work.json.
fn entry<'a>(w: &'a Value, v: &Version) -> &'a Value {
    if v.build == versions::FIRST {
        &w["engine"]
    } else {
        &w["engines"][&v.build]
    }
}

/// The builds work.json has an engine for.
pub(crate) fn builds_named() -> Vec<String> {
    let w = work_json();
    let others = w["engines"].as_object().into_iter().flatten().filter(|(_, e)| e.is_object()).map(|(b, _)| b.clone());
    w["engine"].is_object().then(|| versions::FIRST.to_string()).into_iter().chain(others).collect()
}

/// What is written down for a version, whether or not it is all there (`describe` says).
pub fn load(v: &Version) -> Option<Engine> {
    let w = work_json();
    let e = entry(&w, v);
    let read = |e: &Value| Engine { checkout: path_of(&e["checkout"]), kdk: path_of(&e["kdk"]), sdk: path_of(&e["sdk"]) };
    let mut mine = e.is_object().then(|| read(e))?;
    if !headers_of(&mine.sdk).is_dir() {
        mine.sdk = shared_sdk().unwrap_or(mine.sdk);
    }
    Some(mine)
}

/// The kernel headers some engine here has: they serve every version.
pub(crate) fn shared_sdk() -> Option<PathBuf> {
    let w = work_json();
    builds_named().iter().map(|b| path_of(&entry(&w, &Version::of(b))["sdk"])).find(|s| headers_of(s).is_dir())
}

/// The kernel in a folder of Kernel Debug Kits, for the kit of this build.
pub(crate) fn kernel_of(kdk: &Path, build: &str) -> PathBuf {
    kdk.join(format!("k_{build}/kdk_files/System/Library/Kernels/kernel"))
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
/// where they are there. Each is checked before anything is written. "macos": the version it is the
/// engine of; without it, the one the checkout itself is for, else versions::engine_default.
pub fn set(changes: &Value) -> Result<Version> {
    let Some(changes) = changes.as_object() else { bail!("the engine is set with KEY=PATH: checkout, work, kdk, sdk") };
    if changes.keys().all(|k| k == "macos") {
        bail!("the engine is set with checkout=, work=, kdk= or sdk=; macos= only says of which version");
    }
    let full = |v: &Value| -> Result<PathBuf> {
        let p = path_of(v);
        std::fs::canonicalize(&p).with_context(|| format!("there is no {}", p.display()))
    };
    let named = changes.get("macos").and_then(Value::as_str).filter(|b| !b.is_empty());
    // the version first: a Kernel Debug Kit is looked for under its build
    let checkout = changes.get("checkout").map(full).transpose()?;
    let version = match (&checkout, named) {
        (Some(c), named) => {
            let (build, _) = versions::builds_of(c);
            if let Some(n) = named.filter(|n| *n != build) {
                bail!("{} is an Anathema for macOS {build}, not for {n}: its loader fits that build's kernel only", c.display());
            }
            Version::of(&build)
        }
        (None, Some(n)) => Version::named(n)?,
        (None, None) => versions::engine_default(),
    };
    let mut e = load(&version).unwrap_or(Engine { checkout: PathBuf::new(), kdk: PathBuf::new(), sdk: PathBuf::new() });
    let kit = match &checkout {
        Some(c) => versions::builds_of(c).1,
        None => version.kdk(),
    };
    for (k, v) in changes {
        match k.as_str() {
            "macos" => {}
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
                let (has_kdk, has_sdk) = (kernel_of(&kdk, &kit).is_file(), headers_of(&sdk).is_dir());
                if !has_kdk && !has_sdk {
                    bail!(
                        "{} has neither an extracted KDK ({}) nor the SDK's kernel headers ({})",
                        w.display(),
                        kernel_of(&kdk, &kit).display(),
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
                if !kernel_of(&p, &kit).is_file() {
                    bail!(
                        "{} is not a KDK folder as Anathema's pipeline extracts it: there is no {}",
                        p.display(),
                        kernel_of(&p, &kit).display()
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
            other => bail!("the engine has macos, checkout, work, kdk and sdk, not \"{other}\""),
        }
    }
    let mut w = work_json();
    let written = json!({"checkout": e.checkout, "kdk": e.kdk, "sdk": e.sdk});
    if version.build == versions::FIRST {
        w["engine"] = written;
    } else {
        w["engines"][&version.build] = written;
    }
    std::fs::create_dir_all(paths::work())?;
    std::fs::write(paths::work_file(), crate::jsonfmt::to_string(&w))?;
    Ok(version)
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

/// In a version's target folder: the checkout its programs were built from.
const BUILT_FROM: &str = "anthem-checkout";

/// The programs in `target` are this checkout's. (One without a note is from before there was a note: taken
/// for the checkout that is named.)
pub(crate) fn built_from(target: &Path, checkout: &Path) -> bool {
    std::fs::read_to_string(target.join(BUILT_FROM)).map_or(true, |had| Path::new(had.trim_end()) == checkout)
}

/// Makes `target` the folder this checkout is built into: emptied where another was. Cargo tells what is to be
/// built anew by the files' times, and two checkouts of one repository look the same to it: a program of the
/// one before was left in place (seen 2026-12-15: an anathema-media without the new checkout's commands).
pub(crate) fn build_into(target: &Path, checkout: &Path) -> Result<()> {
    if !built_from(target, checkout) {
        std::fs::remove_dir_all(target).with_context(|| format!("emptying {}", target.display()))?;
    }
    std::fs::create_dir_all(target)?;
    std::fs::write(target.join(BUILT_FROM), format!("{}\n", checkout.display()))?;
    Ok(())
}

/// What is set for a version, what its checkout can do, and what is missing, in words.
pub fn describe(v: &Version) -> Value {
    let macos = json!({"build": v.build, "kdk": v.kdk(), "name": v.name(), "label": v.label(), "state": v.state()});
    let Some(e) = load(v) else {
        let missing = format!(
            "No engine is set for {}: anthem engine set checkout=<an Anathema checkout for {}> work=<its pipeline's work folder>",
            v.label(),
            v.build
        );
        return json!({"set": false, "macos": macos, "missing": [missing]});
    };
    let (build, kit) = versions::builds_of(&e.checkout);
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
        // system disks with Vulkan in them (Venus for gpu=virtio-3d, lavapipe everywhere): setup's images step
        "vulkan": std::fs::read_to_string(pipeline.join("92-vm-images.sh")).unwrap_or_default().contains("M27_VULKAN"),
    });
    let mut missing = Vec::new();
    if step.is_empty() {
        missing.push(format!("{} is not an Anathema checkout with the Linux pipeline", e.checkout.display()));
    } else if can["headless"] == false {
        missing.push(
            "this checkout's stick build has no M27_HEADLESS: it is older than the serial and VirtIO kexts a machine needs".to_string(),
        );
    }
    if !step.is_empty() && build != v.build {
        // (it was one for this build when it was named, and has moved on since)
        missing.push(format!(
            "{} is for macOS {build} now, not for {}: name another checkout for {} (anthem engine set checkout=...); \
             naming this one again makes it the engine of {build}",
            e.checkout.display(),
            v.build,
            v.build
        ));
    }
    if !kernel_of(&e.kdk, &kit).is_file() {
        missing.push(format!("no extracted Kernel Debug Kit {kit} (kdk=FOLDER; Anathema: anathema-media kdk fetch and extract)"));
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
        "set": true, "macos": macos, "checkout": e.checkout, "kdk": e.kdk, "sdk": e.sdk,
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
    let gpu = settings::text(set, "gpu");
    if matches!(gpu.as_str(), "virtio" | "virtio-3d" | "auto") {
        // AnathemaFB takes the display over (anfb=1), which its virtio-gpu backend needs (virtio-3d: the same GPU,
        // its 3D not used by macOS yet)
        env.push(("M27_FB", "1".into()));
        env.push(("M27_ANFB", "1".into()));
    }
    if matches!(gpu.as_str(), "virtio-3d" | "auto") {
        // what Vulkan through Venus needs on the stick (AnathemaFB's virtio-gpu 3D; the driver itself is in the
        // system disk: images made with M27_VULKAN, see setup's images step). Checkouts without it ignore it.
        env.push(("M27_VULKAN", "venus".into()));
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
/// before is kept as stick.prev.img). The machine has to be off. It is made from the build the machine's
/// setting `macos` says, by default the one of the system on its disk.
pub fn build_stick(m: &mut Machine, say: &dyn Fn(&str)) -> Result<Value> {
    if m.suspended() {
        bail!(
            "the machine is suspended, and its saved guest has its stick open: anthem resume {} and stop it, or anthem stop {} --discard",
            m.id,
            m.id
        );
    }
    let about = m.macos();
    let v = Version::named(&about.wanted)?;
    say(&format!("From {}{}", v.label(), if about.disk.is_none() { " (which build is on the disk is not known)" } else { "" }));
    if let Some(note) = about.note_before_build() {
        say(&note);
    }
    let d = describe(&v);
    let e = load(&v).ok_or_else(|| anyhow!("{}", d["missing"][0].as_str().unwrap_or("no engine is set")))?;
    if let Some(first) = d["missing"].as_array().and_then(|a| a.first()).and_then(Value::as_str) {
        bail!("the engine cannot build a stick yet: {first} (anthem engine macos={})", v.build);
    }
    let gpu = settings::text(m.settings(), "gpu");
    if (gpu == "virtio" || gpu == "virtio-3d") && d["can"]["virtio_gpu"] == false {
        bail!("gpu={gpu} needs AnathemaFB's virtio-gpu backend, which this Anathema checkout ({}) does not have", e.checkout.display());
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
    m.needs_stick()?;
    let uuid = boot_uuid(&m.stick())?;
    let home = v.engine_home();
    let (build, target) = (home.join("build"), home.join("target"));
    std::fs::create_dir_all(&build)?;
    // one build at a time in the build folder
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(home.join("build.lock"))?;
    if lock.try_lock().is_err() {
        say("Another stick is being built: waiting for it");
        lock.lock()?;
    }
    if !built_from(&target, &e.checkout) && crate::setup::running(&v) {
        bail!("set-up of {} is running with another checkout than the one named now: its programs are in use. Wait for its end", v.label());
    }
    build_into(&target, &e.checkout)?;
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
    crate::identity::carry(&m.stick(), &new, &m.dir).context("carrying the machine identity over to the new stick")?;
    let _ = std::fs::rename(m.stick(), m.dir.join("stick.prev.img"));
    std::fs::rename(&new, m.stick())?;
    let about = json!({"built": crate::machine::now(), "macos": v.build, "engine": d["commit"], "boot_uuid": uuid,
                       "switches": switches.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<serde_json::Map<_, _>>()});
    m.meta["stick"] = about.clone();
    m.save()?;
    say(&format!("The stick is in place; the one before it is {}", m.dir.join("stick.prev.img").display()));
    if settings::on(m.settings(), "stick_writable") && m.writable_stick().is_file() {
        say(&format!(
            "The machine starts from its writable copy of the stick still (stick_writable=on, with the guest's changes): anthem tweak {} stick=fresh copies this one",
            m.id
        ));
    }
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
        assert!(has(json!({"gpu": "virtio"}), "M27_FB") && has(json!({"gpu": "virtio-3d"}), "M27_ANFB"));
        assert!(has(json!({"gpu": "virtio-3d"}), "M27_VULKAN") && !has(json!({"gpu": "virtio"}), "M27_VULKAN"));
        assert!(has(json!({"gpu": "auto"}), "M27_VULKAN") && has(json!({"gpu": "auto"}), "M27_ANFB"));
        assert!(has(json!({"laptop": "on"}), "M27_LAPTOP") && !has(json!({"laptop_lid": "on"}), "M27_LAPTOP"));
        assert!(has(json!({"wifi": "ax200"}), "M27_WIFI") && !has(json!({}), "M27_WIFI"));
    }
}
