//! macOS the way Anathema's released installer makes it: the published installer image is fetched, checked against
//! Anathema's signature, and the engine inside it (anathema-core, a static program with everything it needs beside it) builds
//! the system disk here. No checkout, no compiler. The version of macOS is the one the release is for.
//!
//! It is a set-up like the others (setup.rs: the job, its events file, the licence's answer, `stop`), under the
//! name "release" where they have a build of macOS, in `<work>/release` (previews "experimental", channel.rs):
//!   engine/VERSION/     the engine, taken out of the image; installer.img, the image itself (`installer_image`)
//!   system/cache, out   what the engine fetched and made so far; gone once the disk is made
//!   system/disk.img     the system disk: partitioned as the installer partitions a PC's, with its own boot partition
//!   system/state.json   the release and macOS version, the account's name, which licence text was accepted

use crate::settings;
use crate::setup::{self, Licence, Say};
use crate::{vdisk, versions::Version};
use anyhow::{anyhow, bail, ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{BufRead, Read, Write};
use std::os::unix::fs::{FileExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub mod channel;
mod revoked;
pub mod parts;

/// What stands for the stable release where the others have a build of macOS (the previews': channel.rs).
pub const BUILD: &str = "release";

/// A version that Anathema's installer makes, of either channel.
pub fn is(build: &str) -> bool {
    channel::Channel::of_build(build).is_some()
}

/// Far above a real SHA256SUMS (2 KB).
const MAX_SUMS: u64 = 64 * 1024;
/// Free space for all of it, the finished disk included (in GiB; 0.1.5 and 0.2.0 measured: docs/DESIGN.md).
const NEEDS_GB: u64 = 72;

pub const ABOUT: &str = "The newest macOS that Anathema supports: downloaded from Apple and assembled on this host, as Anathema's installer does it on a PC.";

/// Where everything comes from: said by the wizard and by `anthem setup`, in these words.
pub const FROM_APPLE: &str = "macOS is always downloaded from Apple to this host, after you have accepted Apple's licence, and assembled here. One of Apple's components does not come from Apple's servers: the Kernel Debug Kit, with the kernel and Apple's drivers. Anathema's installer downloads it from a copy on GitHub that is not Apple's, and verifies it against a fixed checksum. Anthem never contains or distributes any of this.";
pub const FROM_ANATHEMA: &str = "Anathema's own components (installer, translator, drivers, graphics) are downloaded from Anathema's release page.";
pub const BUILT_HERE: &str = "Anathema's own components (engine, translator, drivers, graphics) are built on this host from source. Its companion app, which only a Mac can build, comes from Anathema's release page.";

/// Which of the two is true here.
pub fn from_anathema() -> &'static str {
    if parts::building() { BUILT_HERE } else { FROM_ANATHEMA }
}

pub struct Step {
    pub id: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    pub minutes: u32,
}

const STEPS: [Step; 5] = [
    Step { id: "get", title: "Anathema's installer", about: "The published installer (150 to 300 MB) with Anathema's own parts, checked against Anathema's signature.", minutes: 1 },
    // only where the user chose it (parts.rs). Its time: PARTS_MINUTES
    Step { id: "parts", title: "Anathema's components", about: "The engine, the translator, the drivers and the graphics, built from Anathema's source code. This keeps the CPU busy: 71 to 106 minutes were measured on a PC with 20 threads, longer on others.", minutes: 90 },
    Step { id: "fetch", title: "macOS from Apple", about: "About 10 GB from Apple's servers.", minutes: 15 },
    Step { id: "make", title: "Preparing macOS for this host", about: "Unpacks macOS and recompiles its arm64 programs to x86-64. Done once, not for every virtual machine.", minutes: 15 },
    Step { id: "disk", title: "The system disk", about: "The base image: every virtual machine is a linked clone of it.", minutes: 6 },
];

fn steps() -> Vec<&'static Step> {
    STEPS.iter().filter(|s| s.id != "parts" || parts::building()).collect()
}

/// Who logs in on the new system. The password is never written down here: it goes to the engine's standard input.
#[derive(Clone, Default)]
pub struct Account {
    pub user: String,
    pub full_name: String,
    pub password: String,
    /// Anybody who opens the machine is logged in.
    pub autologin: bool,
    /// Anthem's helper (`HELPER`) is put into the new system: a command line there as its administrator, without a password.
    pub helper: bool,
    /// The system disk's virtual size in bytes (vdisk.rs); 0: the default.
    pub disk: u64,
}

/// The program inside macOS that Anthem copies files, opens shared folders and sets the clock with (guest/adbd). Whoever
/// reaches it is root there and it asks for nothing: it is only in a system whose owner said so. It is reached through the
/// machine's own console and through a port of 127.0.0.1, never from another computer.
const HELPER: &[u8] = include_bytes!("../../../guest/adbd/nocry-adbd");

/// What the choice gives and what it costs, in the window and on the command line.
pub const HELPER_ABOUT: &str = "For copying files in and out, shared folders that open by themselves, and the right time after a suspend. Any program and any user of this host can then do anything in this macOS, without its password. Without it, those three are missing. It can't be changed later: a macOS with another choice is set up in a work folder of its own (the README says how).";

impl Account {
    pub fn from_json(v: &Value) -> Result<Account> {
        let word = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let a = Account { user: word("user"), full_name: word("full_name"), password: word("password"), autologin: v["autologin"] == true, helper: v["helper"] == true,
            disk: vdisk::chosen(&word("disk_size"), vdisk::MIN)? };
        a.check()?;
        Ok(a)
    }

    pub fn to_json(&self) -> Value {
        json!({"user": self.user, "full_name": self.full_name, "password": self.password, "autologin": self.autologin, "helper": self.helper, "disk_size": if self.disk == 0 { String::new() } else { format!("{}G", self.disk / vdisk::GIB) }})
    }

    /// Said before anything is fetched; the engine has the last word.
    pub fn check(&self) -> Result<()> {
        let ok = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-.".contains(c);
        if self.user.is_empty() || !self.user.starts_with(|c: char| c.is_ascii_lowercase()) || !self.user.chars().all(ok) {
            bail!("The account name has to start with a small letter and may have small letters, digits, \"-\", \"_\" and \".\" in it");
        }
        if self.password.is_empty() || self.password.contains(['\n', '\r', '\0']) {
            bail!("The account needs a password");
        }
        Ok(())
    }
}

fn home() -> PathBuf {
    version().home()
}

/// The channel's that is meant (channel.rs).
pub fn version() -> Version {
    channel::now().version()
}

fn sys() -> PathBuf {
    version().system_dir()
}

/// The system disk, once it is made.
pub fn disk() -> Option<PathBuf> {
    Some(sys().join("disk.img")).filter(|d| d.is_file())
}

fn state() -> Value {
    std::fs::read(sys().join("state.json")).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_else(|| json!({}))
}

fn note(key: &str, value: Value) -> Result<()> {
    let mut s = state();
    s[key] = value;
    let new = sys().join("state.json.new");
    std::fs::write(&new, crate::jsonfmt::to_string(&s))?;
    Ok(std::fs::rename(new, sys().join("state.json"))?)
}

/// "macOS 27.3 (26C62), Anathema 0.1.3"; with parts built here "macOS 27.3 (26C62), Anathema 0.2.0 built from 615a3daa2"
pub fn label() -> String {
    let l = label_of(&state(), parts::building() && disk().is_none());
    if channel::now() == channel::Channel::Stable { l } else { format!("{l} (Experimental)") }
}

/// `building`: there is no system yet and Anathema's parts are to be built here. Until they are, the state's "version" is only the release whose
/// companion app is used, and the version the build will have is "built_version" (known once the source is here).
fn label_of(s: &Value, building: bool) -> String {
    let by = match s["made_with"].as_str().and_then(parts::commit_of) {
        Some(commit) => Some(s["built_version"].as_str().map_or_else(|| format!("{commit} built here"), |v| format!("{v} built from {commit}"))),
        None => s[if building && s["made_with"].is_null() { "built_version" } else { "version" }].as_str().map(str::to_string),
    };
    match (s["macos"].as_str(), by) {
        (Some(m), Some(v)) => format!("{} ({m}), Anathema {v}", Version::of(m).name()),
        (None, Some(v)) => format!("macOS, Anathema {v}"),
        _ => "macOS 27".into(),
    }
}

/// The engine's folder of a release, once it is whole.
fn engine(version: &str) -> PathBuf {
    home().join("engine").join(version)
}

/// The installer image as published, for a machine that is to be installed by hand. None: not fetched yet.
pub fn installer_image() -> Option<PathBuf> {
    state()["version"].as_str().map(|v| engine(v).join("installer.img")).filter(|p| p.is_file())
}

/// The engine the system is made with: the released one, or the one built here.
fn engine_name() -> Option<String> {
    if parts::building() { parts::built() } else { state()["version"].as_str().map(str::to_string) }
}

fn engine_has(option: &str) -> bool {
    let s = state();
    let of = if parts::building() { &s["built"]["options"] } else { &s["options"] };
    of.as_array().is_some_and(|o| o.iter().any(|x| x == option))
}

/// What a machine on this system needs other than the settings' defaults: the released system has the drivers of a PC. Its
/// disk is NVMe, its network card Intel's; Apple's VirtIO driver is in it only where the engine can add it (--virtio).
/// adb is on where Anthem's helper is in the system, and pvpanic with it: the engine adds both drivers for it.
pub fn machine_settings(by_hand: bool) -> Value {
    let (s, on) = (state(), |b: bool| if b { "on" } else { "off" });
    let helper = !by_hand && s["helper"] == true;
    let mut set = if !by_hand && s["virtio"] == true {
        json!({"adb": on(helper)})
    } else {
        json!({"adb": on(helper), "disk_bus": "nvme", "nic": "e1000e", "sound": "hda", "pvpanic": on(helper)})
    };
    // (a machine an installer runs in keeps the card every system has a driver for)
    if !by_hand && s["virtio_gpu"] == true {
        set["gpu"] = json!(crate::graphics::AUTO);
    }
    set
}

/// Whether AnathemaFB takes a virtio-gpu, and its 3D, without a boot argument (Anathema 0.2.0; before it: anfb=1 only).
fn takes_virtio_gpu(assets: &Path) -> bool {
    let has = |t: &[u8], w: &str| t.windows(w.len()).any(|x| x == w.as_bytes());
    std::fs::read(assets.join("AnathemaFB.kext/Contents/MacOS/AnathemaFB"))
        .is_ok_and(|t| has(&t, "taken by default (no anfb boot-arg") && has(&t, "virtio: 3D on by default"))
}

/// The drivers in the system an engine makes: those it carries (it takes them all), and what its helper brings. The settings
/// of a machine offer only what there is a driver for (settings.rs, `offered`).
fn drivers(assets: &Path, helper: bool) -> Vec<String> {
    let mut d: Vec<String> = std::fs::read_dir(assets)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some(e.file_name().to_str()?.strip_suffix(".kext").or(e.file_name().to_str()?.strip_suffix(".bundle"))?.to_string()))
        .collect();
    if helper {
        d.extend(["AppleVirtIO", "ApplePVPanic", settings::HELPER].map(String::from));
    }
    d.sort();
    d
}

/// What a new machine keeps of the system it is made from: the drivers, and the settings that are its defaults.
pub fn machine_system(by_hand: bool) -> Value {
    let s = state();
    let drivers = if by_hand { json!(engine_name().map(|e| drivers(&engine(&e).join("assets"), false))) } else { s["drivers"].clone() };
    json!({"drivers": drivers, "defaults": machine_settings(by_hand)})
}

/// The settings of a machine still to be made from this disk image, or an installer medium ("installer"), and what gpu=auto
/// would take in it on this host: {"settings": settings.rs `describe_for`, "gpu_auto": {"card", "why"}, "gpu_std": why its default is
/// Standard VGA, or null}.
pub fn new_machine(source: &str) -> Value {
    let by_hand = source == "installer";
    let of = if by_hand { Some(channel::now()) } else { channel::of_disk(Path::new(source)) };
    let system = of.map_or(Value::Null, |c| c.with(|| machine_system(by_hand)));
    json!({"settings": settings::describe_for(&system, &json!({})), "defaults": settings::defaults_of(&system), "gpu_auto": crate::graphics::for_new(&system),
        "gpu_std": if by_hand { None } else { crate::graphics::std_why(&system) }})
}

fn done(id: &str) -> bool {
    let s = state();
    disk().is_some() || (id == "get" && s["version"].as_str().is_some_and(|v| engine(v).join("anathema-core").is_file())) || match id {
            "parts" => parts::built().is_some(),
            // (what one engine began, another does not go on with)
            "fetch" | "make" => s["done"][id] == true && engine_name().is_some_and(|e| s["made_with"].as_str().is_none_or(|m| m == e)),
            _ => false,
        }
}

pub fn plan() -> Value {
    let v = version();
    let left: Vec<&Step> = steps().into_iter().filter(|s| !done(s.id)).collect();
    json!({
        "macos": v.json(), "channel": channel::describe(), "versions": crate::versions::describe(), "system": sys(), "free_gb": setup::free_gb(&sys()),
        "steps": steps().iter().map(|s| json!({"id": s.id, "title": s.title, "about": s.about, "minutes": minutes(s),
            "licence": licence_of(s.id, !state()["licence"].is_null(), (parts::building() && !done("parts")).then(parts::has_sdk)), "state": if done(s.id) { "done" } else { "todo" }})).collect::<Vec<_>>(),
        "next": left.first().map(|s| s.id), "minutes_left": left.iter().map(|s| minutes(s)).sum::<u32>(), "ready": disk().is_some(),
        "systems": setup::systems(&v), "gpu_std": disk().and_then(|_| crate::graphics::std_why(&machine_system(false))), "running": setup::running(&v), "left_behind": setup::left_behind(),
        "needs_gb": if disk().is_some() || setup::running(&v) { 0 } else { needs_gb() }, "account": state()["user"], "account_name": state()["full_name"], "wants": state()["wants"],
        // (null: not known before the installer is here)
        "autologin": engine_name().is_some().then(|| engine_has("--autologin") || engine_has("--test-autologin")),
        "helper": engine_name().is_some().then(|| engine_has("--test-vm")), "helper_about": HELPER_ABOUT, "virtual_disk": vdisk::limits(setup::free_gb(&sys()).map(|g| g * vdisk::GIB)), "installer": installer_image(),
        "from_apple": FROM_APPLE, "from_anathema": from_anathema(),
        "parts": {"build": parts::building(), "checkout": parts::checkout(), "from": parts::from(),
                  "missing": if parts::building() && !done("parts") { parts::missing() } else { Vec::new() }},
    })
}

/// The licence a step still asks for: none any more once its text was accepted. Where the parts are built, theirs asks for
/// macOS' too, before the long build. `parts`: they are still to be built, and whether the SDK's headers are here.
fn licence_of(id: &str, accepted: bool, parts: Option<bool>) -> Option<&'static str> {
    match (id, parts) {
        ("parts", Some(_)) | ("fetch", None) if !accepted => Some("Apple's software licence for macOS"),
        ("parts", Some(false)) => Some("Apple's licence for the macOS SDK"),
        _ => None,
    }
}

fn needs_gb() -> u64 {
    let parts = if parts::building() && !done("parts") { parts::NEEDS_GB } else { 0 };
    NEEDS_GB.saturating_sub(used_gb()) + parts
}

fn enough_room(anyway: bool) -> Result<()> {
    let plan = plan();
    if let (Some(free), Some(needs), false) = (plan["free_gb"].as_u64(), plan["needs_gb"].as_u64(), anyway) {
        ensure!(free >= needs, "There are {free} GB free in {}, and macOS needs {needs} GB more while it is prepared (about 29 GB stay)", sys().display());
    }
    Ok(())
}

/// There is one system disk in a work folder, and machines lie on it: it is not made anew with other choices. `asked`: what
/// was asked for that a finished set-up can't take in any more.
pub fn refuse_changes(asked: &[&str]) -> Result<()> {
    let Some(disk) = disk().filter(|_| !asked.is_empty()) else { return Ok(()) };
    let s = state();
    let user = s["user"].as_str().map(|u| format!(", account {u}, {} Anthem's helper", if s["helper"] == true { "with" } else { "without" })).unwrap_or_default();
    bail!(
        "macOS is set up here already ({}{user}), and that can't be changed afterwards: nothing was done with {}. For a macOS with other choices \
         take a new, empty work folder: ANTHEM_WORK=FOLDER anthem setup run ... (the window: ANTHEM_WORK=FOLDER anthem-gui). It needs its own room \
         and time; the machines you have stay in {} and go on working",
        label_of(&s, false), asked.join(", "), disk.ancestors().nth(3).unwrap_or(&disk).display()
    )
}

/// Only its owner looks into the folder: the system disk has the account's password in it (a hash, and with autologin
/// macOS's own readable form).
fn private(dir: &Path) -> Result<()> {
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).with_context(|| dir.display().to_string())
}

/// The set-up as a job of its own (setup.rs), which goes on when this program ends. None: only the installer is fetched.
pub fn start_job(account: Option<&Account>) -> Result<()> {
    if let Some(r) = setup::running_any() {
        bail!("a set-up of {} is running already", r.label());
    }
    refuse_changes(if account.is_some() { &["the new account"] } else { &[] })?;
    if let Some(a) = account.filter(|_| !done("make")) {
        a.check()?;
    }
    if account.is_some() && parts::building() && !done("parts") {
        parts::check()?;
    }
    enough_room(account.is_none())?;
    let line = account.map(|a| a.to_json().to_string());
    setup::spawn_job(&version(), account.is_none().then_some("get"), &[], line.as_deref())
}

/// What an earlier, stopped run has on the disk already.
fn used_gb() -> u64 {
    fn sum(d: &Path) -> u64 {
        use std::os::unix::fs::MetadataExt;
        std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => sum(&e.path()),
            Ok(m) => m.blocks() * 512,
            Err(_) => 0,
        }).sum()
    }
    (sum(&sys().join("cache")) + sum(&sys().join("out"))) / 1_000_000_000
}

/// Everything not done yet. The caller holds nothing; one run at a time, as with the other set-ups.
pub fn run(anyway: bool, only: Option<&str>, account: &dyn Fn() -> Result<Account>, say: Say, ask: &dyn Fn(&Licence) -> bool, job: bool) -> Result<()> {
    let outer = say;
    let say: Say = &|v: &Value| {
        let mut v = v.clone();
        v["t"] = json!(crate::machine::now());
        outer(&v);
    };
    let v = version();
    if let Some(o) = only.filter(|o| !steps().iter().any(|s| s.id == *o)) {
        bail!("there is no step \"{o}\" (anthem setup lists them)");
    }
    if let Some(other) = setup::running_any().filter(|o| *o != v) {
        bail!("a set-up of {} is running: one at a time", other.label());
    }
    if disk().is_some() {
        // (a run that was stopped right after the disk had its name left these)
        let _ = std::fs::remove_dir_all(sys().join("out"));
        parts::tidy();
        private(&sys())?;
        say(&json!({"kind": "begin", "pid": std::process::id(), "job": job, "system": sys(), "macos": v.build}));
        say(&json!({"kind": "line", "id": "disk", "text": format!("{} is set up already; nothing was changed", label())}));
        return Ok(());
    }
    if parts::building() && !done("parts") && only.is_none_or(|o| o == "parts") {
        parts::check()?;
    }
    enough_room(anyway || only == Some("get"))?;
    std::fs::create_dir_all(sys())?;
    private(&sys())?;
    let _lock = setup::hold(&v)?.ok_or_else(|| anyhow!("a set-up is running already in {}", sys().display()))?;
    say(&json!({"kind": "begin", "pid": std::process::id(), "job": job, "system": sys(), "macos": v.build}));
    // (asked for before the long downloads, not after them)
    let account = if done("make") || only.is_some_and(|o| o != "make") { Account::default() } else { account()? };
    if !account.user.is_empty() {
        note("user", json!(account.user))?;
        note("full_name", json!(account.full_name))?;
        note("wants", json!({"autologin": account.autologin, "helper": account.helper, "disk_gb": account.disk / vdisk::GIB}))?;
    }
    if only.is_none_or(|o| o != "get") {
        // (what was started stays as it was started, whatever is proposed to others later)
        parts::settle()?;
    }
    let steps = steps();
    if parts::building() && !done("parts") && only.is_none_or(|o| o == "parts") {
        // (before the first download: the installer is of no use to who wants to build and can't)
        if let Err(why) = parts::source() {
            let s = steps.iter().position(|s| s.id == "parts").unwrap_or(0);
            let step = |state: &str| json!({"kind": "step", "id": "parts", "title": steps[s].title, "about": steps[s].about, "minutes": steps[s].minutes, "n": s + 1, "of": steps.len(), "state": state});
            say(&step("start"));
            let mut e = step("failed");
            e["error"] = json!(format!("{why:#}"));
            say(&e);
            return Err(why);
        }
    }
    for (n, s) in steps.iter().enumerate().filter(|(_, s)| only.is_none_or(|o| o == s.id)) {
        let event = |state: &str| json!({"kind": "step", "id": s.id, "title": s.title, "about": s.about, "minutes": minutes(s), "n": n + 1, "of": steps.len(), "state": state});
        if done(s.id) {
            say(&event("skipped"));
            continue;
        }
        say(&event("start"));
        let t0 = std::time::Instant::now();
        let log = sys().join(format!("{}.log", s.id));
        let r = match s.id {
            "get" => get(say),
            "parts" => parts::build(&log, say, ask),
            "fetch" => fetch(&log, say, ask),
            "make" => make(&account, &log, say),
            _ => write_disk(&log, say),
        };
        let mut e = event(if r.is_ok() { "done" } else { "failed" });
        e["seconds"] = json!(t0.elapsed().as_secs());
        if let Err(why) = &r {
            e["error"] = json!(format!("{why:#}"));
            e["log"] = json!(log);
        } else if s.id != "disk" {
            let mut d = state()["done"].clone();
            if !d.is_object() {
                d = json!({});
            }
            d[s.id] = json!(true);
            if matches!(s.id, "fetch" | "make") {
                note("made_with", json!(engine_name()))?;
            }
            note("done", d)?;
        }
        say(&e);
        r.with_context(|| format!("the step \"{}\"", s.title))?;
    }
    Ok(())
}

// ---- the installer: fetched, checked, unpacked

/// A setting of our own tests: another key, files that lie on this computer already. Programs that users get don't look
/// for them (only a debug build, or one made with RUSTFLAGS="--cfg anthem_test", does).
fn test_setting(name: &str) -> Option<String> {
    if cfg!(any(debug_assertions, anthem_test)) { std::env::var(name).ok().filter(|v| !v.is_empty()) } else { None }
}

/// base64, the standard alphabet with padding: a key or a signature.
fn base64(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut bits, mut n) = (Vec::new(), 0u32, 0);
    let t = text.trim();
    if t.len() % 4 != 0 {
        return None;
    }
    for c in t.trim_end_matches('=').bytes() {
        let v = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".iter().position(|a| *a == c)? as u32;
        bits = bits << 6 | v;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    Some(out)
}

/// Whether `sig` is `key`'s signature over `data`.
fn signed(data: &[u8], sig: &[u8], key: &str) -> Result<()> {
    let key: [u8; 32] = base64(key).and_then(|k| k.try_into().ok()).context("the key is not an Ed25519 key")?;
    let sig: [u8; 64] = std::str::from_utf8(sig).ok().and_then(base64).and_then(|s| s.try_into().ok()).context("the release's signature is damaged")?;
    ed25519_dalek::VerifyingKey::from_bytes(&key)?
        .verify_strict(data, &ed25519_dalek::Signature::from_bytes(&sig))
        .map_err(|_| anyhow!("the release's signature is not Anathema's: nothing of it is used"))?;
    Ok(())
}

/// SHA256SUMS under its signature: the version it names and the digest of `name`. Nothing of the text is read before the
/// signature over it is good.
fn verified(sums: &[u8], sig: &[u8], key: &str, name: &dyn Fn(&str) -> String) -> Result<(String, String)> {
    signed(sums, sig, key)?;
    let text = std::str::from_utf8(sums)?;
    let version = text.lines().next().and_then(|l| l.strip_prefix("version:")).context("the release does not say its version")?.trim().to_string();
    ensure!(channel::Channel::Experimental.order(&version).is_some(), "the release has a strange version");
    let name = name(&version);
    let digest = text.lines().skip(1).find_map(|l| l.split_once(char::is_whitespace).filter(|(_, n)| n.trim_start().trim_start_matches('*') == name).map(|(d, _)| d.to_ascii_lowercase()));
    let digest = digest.filter(|d| d.len() == 64 && d.bytes().all(|c| c.is_ascii_hexdigit())).with_context(|| format!("the release has no {name}"))?;
    Ok((version, digest))
}

/// `from`: an address, or a folder with the release's files (ANTHEM_RELEASE_FROM, for a copy that is here already; it is
/// checked like any other).
fn open(from: &str, at: u64) -> Result<(Box<dyn Read>, Option<u64>)> {
    if !from.starts_with("https://") {
        let mut f = std::fs::File::open(from).with_context(|| from.to_string())?;
        std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(at))?;
        let n = f.metadata()?.len();
        return Ok((Box::new(f), Some(n)));
    }
    let agent: ureq::Agent = ureq::Agent::config_builder().https_only(true).timeout_connect(Some(std::time::Duration::from_secs(20))).timeout_recv_response(Some(std::time::Duration::from_secs(60))).build().into();
    let mut q = agent.get(from).header("User-Agent", "curl/8");
    if at > 0 {
        q = q.header("Range", &format!("bytes={at}-"));
    }
    let r = q.call().with_context(|| format!("fetching {from}: is this host connected to the internet?"))?;
    ensure!(at == 0 || r.status() == 206, "the download can't be continued");
    let n = r.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse::<u64>().ok()).map(|n| n + at);
    Ok((Box::new(Live::new(r.into_body().into_reader(), std::time::Duration::from_secs(60))), n))
}

/// A download that notices when nothing comes any more (a connection can go silent without ending): it is read by a
/// thread of its own, and waited for only so long.
struct Live {
    from: std::sync::mpsc::Receiver<std::io::Result<Vec<u8>>>,
    now: std::io::Cursor<Vec<u8>>,
    patience: std::time::Duration,
}

impl Live {
    fn new(mut r: impl Read + Send + 'static, patience: std::time::Duration) -> Live {
        let (to, from) = std::sync::mpsc::sync_channel(4);
        std::thread::spawn(move || loop {
            let mut b = vec![0; 1 << 18];
            let got = r.read(&mut b).map(|n| {
                b.truncate(n);
                b
            });
            let last = !got.as_ref().is_ok_and(|b| !b.is_empty());
            if to.send(got).is_err() || last {
                return;
            }
        });
        Live { from, now: Default::default(), patience }
    }
}

impl Read for Live {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        use std::sync::mpsc::RecvTimeoutError::{Disconnected, Timeout};
        if self.now.position() == self.now.get_ref().len() as u64 {
            self.now = std::io::Cursor::new(match self.from.recv_timeout(self.patience) {
                Ok(b) => b?,
                // (the end was read already)
                Err(Disconnected) => return Ok(0),
                Err(Timeout) => {
                    let text = format!("nothing has arrived for {} seconds. What is here is kept: try again", self.patience.as_secs());
                    return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, text));
                }
            });
        }
        self.now.read(buf)
    }
}

/// Whether a download that could not be continued is worth beginning anew: the server answered, only not with the rest.
/// Without a connection the half that is here is kept.
fn answered(why: &anyhow::Error) -> bool {
    why.downcast_ref::<ureq::Error>().is_none_or(|e| matches!(e, ureq::Error::StatusCode(_)))
}

fn small(from: &str) -> Result<Vec<u8>> {
    let mut b = Vec::new();
    open(from, 0)?.0.take(MAX_SUMS + 1).read_to_end(&mut b)?;
    ensure!(b.len() as u64 <= MAX_SUMS, "{from} is too big");
    Ok(b)
}

fn sha256(path: &Path) -> Result<String> {
    let mut h = Sha256::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut h)?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn get(say: Say) -> Result<()> {
    let line = |t: String| say(&json!({"kind": "line", "id": "get", "text": t}));
    line(from_anathema().into());
    let from = channel::now().source();
    // (first of all: without a key a channel fetches nothing)
    let key = from.key().context("there is no key to check this channel's releases with")?;
    let base = match from.folder() {
        Some(f) => f,
        None => {
            let mut b = Vec::new();
            open(from.releases(), 0)?.0.take(32 << 20).read_to_end(&mut b)?;
            let v = from.newest(&serde_json::from_slice(&b).context("GitHub's list of releases")?).with_context(|| format!("no published installer was found in the {} channel", from.name()))?;
            format!("{}/installer-v{v}", from.downloads())
        }
    };
    let name = |v: &str| format!("anathema-online-installer-{v}-x86_64.img.zst");
    let (version, digest) = verified(&small(&format!("{base}/SHA256SUMS"))?, &small(&format!("{base}/SHA256SUMS.sig"))?, &key, &name)?;
    ensure!(from.order(&version).is_some(), "Anathema {version} is a preview, and the {} channel doesn't take one", from.name());
    ensure!(!base.starts_with(from.downloads()) || base.ends_with(&format!("/installer-v{version}")), "the release is of another version than its name says");
    line(format!("Anathema {version}: signature verified"));
    revoked::check(&version)?;
    if channel::now().self_built() {
        line("Of this release only the companion app and the licence texts are used; the rest is built here".into());
    }
    let dir = home().join("engine");
    std::fs::create_dir_all(&dir)?;
    // one fetched half goes on where it stopped; a wrong one is said and thrown away
    let part = dir.join(format!("{digest}.part"));
    let have = part.metadata().map(|m| m.len()).unwrap_or(0);
    let from = format!("{base}/{}", name(&version));
    if have == 0 || sha256(&part)? != digest {
        let (mut r, total) = open(&from, have).or_else(|why| {
            if have == 0 || !answered(&why) {
                return Err(why);
            }
            let _ = std::fs::remove_file(&part);
            open(&from, 0)
        })?;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&part)?;
        let mut n = f.metadata()?.len();
        let mut buf = vec![0u8; 1 << 20];
        let mut told = std::time::Instant::now();
        loop {
            let k = r.read(&mut buf).context("the download stopped")?;
            if k == 0 {
                break;
            }
            f.write_all(&buf[..k])?;
            n += k as u64;
            if told.elapsed().as_millis() > 300 {
                told = std::time::Instant::now();
                say(&json!({"kind": "status", "id": "get", "text": format!("{} of {} MB", n / 1_000_000, total.unwrap_or(n) / 1_000_000)}));
            }
        }
        f.sync_all()?;
        if sha256(&part)? != digest {
            let _ = std::fs::remove_file(&part);
            bail!("the installer that arrived is not the one Anathema signed (damaged on the way, or changed): it was thrown away. Try again");
        }
    }
    let new = dir.join(format!("{version}.new"));
    let _ = std::fs::remove_dir_all(&new);
    std::fs::create_dir_all(&new)?;
    let img = new.join("installer.img");
    let mut z = Frames::new(std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(&part)?));
    std::io::copy(&mut z, &mut std::fs::File::create(&img)?).context("unpacking the installer")?;
    let boot = boot_program(&std::fs::File::open(&img)?).context("the installer image")?;
    let n = unpack(Frames::new(section(&boot, b".initrd").context("the installer's boot program")?), &new)?;
    ensure!(new.join("anathema-core").is_file() && new.join("assets/m27aot").is_file(), "there is no engine in the installer");
    line(format!("{n} files of the installer's engine"));
    let options = options(&new)?;
    let place = dir.join(&version);
    let _ = std::fs::remove_dir_all(&place);
    std::fs::rename(&new, &place)?;
    let _ = std::fs::remove_file(&part);
    note("options", json!(options))?;
    note("version", json!(version))
}

/// Which of the options Anthem would like the engine in `dir` has.
fn options(dir: &Path) -> Result<Vec<&'static str>> {
    let help = std::process::Command::new(dir.join("anathema-core")).output().context("starting Anathema's engine")?;
    let help = String::from_utf8_lossy(&[help.stdout, help.stderr].concat()).into_owned();
    ensure!(help.contains("write-stick"), "this version of Anathema's engine is made differently: Anthem has to be updated for it");
    let mut has: Vec<&str> = ["--autologin", "--pci", "--virtio"].into_iter().filter(|o| help.contains(&format!("[{o}"))).collect();
    // (these two are not in its help; the words are in the program where it knows them)
    let program = std::fs::read(dir.join("anathema-core"))?;
    has.extend(HIDDEN.iter().filter(|(_, sign)| program.windows(sign.len()).any(|w| w == sign.as_bytes())).map(|(o, _)| *o));
    Ok(has)
}

const HIDDEN: &[(&str, &str)] = &[("--image-from", "--image-from is entries or tree"), ("--test-autologin", "test-autologin"), ("--test-vm", "--test-vm needs assets/nocry-adbd")];

/// zstd frames one after another, as one stream.
struct Frames<R: BufRead> {
    from: Option<R>,
    now: Option<ruzstd::decoding::StreamingDecoder<R, ruzstd::decoding::FrameDecoder>>,
}

impl<R: BufRead> Frames<R> {
    fn new(from: R) -> Self {
        Frames { from: Some(from), now: None }
    }
}

impl<R: BufRead> Read for Frames<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            if let Some(d) = &mut self.now {
                let n = d.read(buf)?;
                if n > 0 || buf.is_empty() {
                    return Ok(n);
                }
                self.from = self.now.take().map(|d| d.into_inner());
            }
            let Some(mut r) = self.from.take() else { return Ok(0) };
            if r.fill_buf()?.is_empty() {
                return Ok(0);
            }
            self.now = Some(ruzstd::decoding::StreamingDecoder::new(r).map_err(std::io::Error::other)?);
        }
    }
}

fn le(b: &[u8], at: usize, n: usize) -> Result<u64> {
    let s = at.checked_add(n).and_then(|e| b.get(at..e)).context("cut short")?;
    Ok(s.iter().rev().fold(0, |v, x| v << 8 | *x as u64))
}

/// EFI/BOOT/BOOTX64.EFI out of the image: the first partition of its GPT, FAT32.
fn boot_program(img: &std::fs::File) -> Result<Vec<u8>> {
    let read = |at: u64, n: usize| -> Result<Vec<u8>> {
        let mut b = vec![0; n];
        img.read_exact_at(&mut b, at)?;
        Ok(b)
    };
    ensure!(read(512, 8)? == b"EFI PART", "it has no partition table");
    let start = le(&read(1024 + 32, 8)?, 0, 8)?.checked_mul(512).context("its partition table")?;
    let b = read(start, 512)?;
    let (sector, per, reserved, fats, fat_len, root) = (le(&b, 11, 2)?, b[13] as u64, le(&b, 14, 2)?, b[16] as u64, le(&b, 36, 4)?, le(&b, 44, 4)?);
    ensure!(sector == 512 && per.is_power_of_two() && fat_len > 0 && fat_len < 1 << 20, "its first partition is not FAT32");
    let fat = read(start + reserved * 512, fat_len as usize * 512)?;
    let data = start + (reserved + fats * fat_len) * 512;
    let chain = |first: u64, max: u64| -> Result<Vec<u8>> {
        let (mut c, mut out) = (first, Vec::new());
        while (2..0x0fff_fff8).contains(&c) {
            ensure!((out.len() as u64) < max + per * 512, "a file in it is damaged");
            out.extend(read(data + (c - 2) * per * 512, per as usize * 512)?);
            c = le(&fat, c as usize * 4, 4)? & 0x0fff_ffff;
        }
        Ok(out)
    };
    let mut at = (root, 0);
    for name in [b"EFI        ", b"BOOT       ", b"BOOTX64 EFI"] {
        let dir = chain(at.0, 1 << 20)?;
        let e = dir.chunks_exact(32).take_while(|e| e[0] != 0).find(|e| e[11] & 0x0f != 0x0f && &e[..11] == name).context("it has no boot program")?;
        at = (le(e, 20, 2)? << 16 | le(e, 26, 2)?, le(e, 28, 4)?);
    }
    let mut f = chain(at.0, at.1)?;
    ensure!(f.len() as u64 >= at.1, "its boot program is cut short");
    f.truncate(at.1 as usize);
    Ok(f)
}

/// A section of a PE program.
fn section<'a>(pe: &'a [u8], name: &[u8]) -> Result<&'a [u8]> {
    let h = le(pe, 0x3c, 4)? as usize;
    ensure!(pe.get(h..h + 4) == Some(b"PE\0\0"), "it is no program");
    let table = h + 24 + le(pe, h + 20, 2)? as usize;
    for i in 0..le(pe, h + 6, 2)? as usize {
        let s = pe.get(table + i * 40..table + i * 40 + 40).context("cut short")?;
        if s[..8].split(|c| *c == 0).next() == Some(name) {
            let (size, raw, at) = (le(s, 8, 4)?, le(s, 16, 4)?, le(s, 20, 4)? as usize);
            return pe.get(at..at + size.min(raw) as usize).context("cut short");
        }
    }
    bail!("it has no {}", String::from_utf8_lossy(name))
}

/// The files under opt/anathema out of cpio archives (newc) that follow one another, as an initramfs has them.
fn unpack(mut r: impl Read, to: &Path) -> Result<usize> {
    const IN: &str = "opt/anathema/";
    let mut files = 0;
    let mut word = [0u8; 4];
    loop {
        // between two archives there are only zeros
        match r.read_exact(&mut word) {
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(files),
            x => x?,
        }
        if word == [0; 4] {
            continue;
        }
        let mut h = [0u8; 106];
        r.read_exact(&mut h)?;
        ensure!(word == *b"0707" && &h[..2] == b"01", "the installer's archive is damaged");
        let field = |i: usize| -> Result<u64> { Ok(u64::from_str_radix(std::str::from_utf8(&h[2 + i * 8..10 + i * 8])?, 16)?) };
        let (mode, size, name_len) = (field(1)?, field(6)?, field(11)?);
        ensure!((1..4096).contains(&name_len), "the installer's archive is damaged");
        let mut name = vec![0; (name_len as usize + 110).next_multiple_of(4) - 110];
        r.read_exact(&mut name)?;
        let name = String::from_utf8_lossy(&name[..name_len as usize - 1]).into_owned();
        let padded = size.next_multiple_of(4);
        let rest = name.trim_start_matches("./").strip_prefix(IN).map(str::to_string);
        if let Some(rest) = rest.filter(|_| mode & 0o170000 == 0o100000) {
            ensure!(rest.split('/').all(|p| !p.is_empty() && p != "." && p != ".."), "a strange name in the installer: {name}");
            let path = to.join(&rest);
            std::fs::create_dir_all(path.parent().unwrap_or(to))?;
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?;
            let n = std::io::copy(&mut (&mut r).take(size), &mut f)?;
            ensure!(n == size, "the installer's archive is cut short");
            f.set_permissions(std::fs::Permissions::from_mode(if mode & 0o111 != 0 { 0o755 } else { 0o644 }))?;
            std::io::copy(&mut (&mut r).take(padded - size), &mut std::io::sink())?;
            files += 1;
        } else {
            let n = std::io::copy(&mut (&mut r).take(padded), &mut std::io::sink())?;
            ensure!(n == padded, "the installer's archive is cut short");
        }
    }
}

// ---- the engine at work

/// How far a download or a copy is. "left_s": what it takes by its own estimate, so that the time left in all is no less.
fn bytes(id: &str, done: f64, total: f64, eta: Option<f64>) -> Value {
    let eta = eta.filter(|s| *s >= 1.0);
    let left = eta.map(|s| format!(", about {} min left", (s / 60.0).ceil())).unwrap_or_default();
    json!({"kind": "status", "id": id, "text": format!("{:.1} of {:.1} GB{left}", done / 1e9, total / 1e9), "left_s": eta})
}

/// The engine's name for what it does now. The disk image is written with its command for a USB stick, and named after that.
fn title(id: &str, of: &str) -> String {
    match (id, of) {
        ("disk", "Writing the stick") => "Writing the disk image".into(),
        ("disk", "Reading the stick back") => "Verifying the disk image".into(),
        ("disk", _) => of.replace("USB stick", "disk image").replace("stick", "disk image"),
        _ => of.into(),
    }
}

/// Runs the engine and passes on what it says. Ok(None): it ended well; Ok(Some(event)): it stopped at a licence.
fn drive(args: &[String], stdin: Option<&str>, id: &str, log: &Path, say: Say, seen: &mut dyn FnMut(&Value)) -> Result<Option<Value>> {
    // (Apple's licence is asked for before the long build: the released engine does that)
    let name = engine_name().or_else(|| state()["version"].as_str().map(str::to_string));
    let dir = engine(&name.context("the installer is not here yet")?);
    let tmp = sys().join("tmp");
    std::fs::create_dir_all(&tmp)?;
    let mut log = std::fs::OpenOptions::new().create(true).append(true).open(log)?;
    let mut child = std::process::Command::new(dir.join("anathema-core"))
        .args(args)
        .current_dir(sys())
        // (/tmp is memory on many computers, and the engine's files are large)
        .env("TMPDIR", &tmp)
        .stdin(if stdin.is_some() { std::process::Stdio::piped() } else { std::process::Stdio::null() })
        .stdout(std::process::Stdio::piped())
        .stderr(log.try_clone()?)
        .spawn()
        .context("starting Anathema's engine")?;
    if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
        pipe.write_all(text.as_bytes())?;
    }
    let (mut licence, mut error) = (None, None);
    let mut told: Option<std::time::Instant> = None;
    for l in std::io::BufReader::new(child.stdout.take().context("the engine's output")?).lines() {
        let l = l?;
        let Ok(e) = serde_json::from_str::<Value>(&l) else {
            writeln!(log, "{l}")?;
            continue;
        };
        seen(&e);
        match e["event"].as_str().unwrap_or("") {
            "progress" => {
                let last = e["done"] == e["total"];
                if !last && told.is_some_and(|t| t.elapsed().as_millis() < 300) {
                    continue;
                }
                told = Some(std::time::Instant::now());
                let (done, total) = (e["done"].as_f64().unwrap_or(0.0), e["total"].as_f64().unwrap_or(0.0));
                if e["unit"] == "bytes" {
                    say(&bytes(id, done, total, e["eta_s"].as_f64()));
                } else {
                    say(&json!({"kind": "progress", "id": id, "done": done as u64, "total": total as u64, "what": e["unit"]}));
                }
                continue;
            }
            "step" => say(&json!({"kind": "line", "id": id, "text": title(id, e["title"].as_str().unwrap_or(""))})),
            "log" if e["level"] == "warn" => say(&json!({"kind": "line", "id": id, "text": e["text"]})),
            "license" => licence = Some(e.clone()),
            "error" => error = Some(e.clone()),
            _ => {}
        }
        writeln!(log, "{l}")?;
    }
    let status = child.wait()?;
    if status.success() {
        return Ok(None);
    }
    stopped(licence, error).with_context(|| format!("Anathema's engine ended early ({status})"))?
}

/// What an engine that ended with a failure stopped at: Apple's licence, to be put to the user, or an error in words. It shows the
/// licence each time, also when the yes to it came along: only its last word says whether that is why it stopped.
fn stopped(licence: Option<Value>, error: Option<Value>) -> Option<Result<Option<Value>>> {
    let Some(e) = error else { return licence.map(|l| Ok(Some(l))) };
    if e["code"] == "license" && licence.is_some() {
        return Some(Ok(licence));
    }
    let text = e["text"].as_str().unwrap_or("Anathema's engine stopped");
    if e["code"] == "fetch" {
        return Some(Err(anyhow!("the download broke off: is this host connected to the internet? What is here is kept: start set-up again to go on")));
    }
    let hint = e["hint"].as_str().filter(|h| !h.is_empty()).map(|h| format!(" ({h})")).unwrap_or_default();
    Some(Err(anyhow!("{text}{hint}")))
}

fn words(w: &[&str]) -> Vec<String> {
    w.iter().map(|s| s.to_string()).collect()
}

fn fetch_words() -> Vec<String> {
    let mut w = words(&["fetch", "--cache", "cache"]);
    // a copy of what Apple's servers have, made by Anathema's own tool; the engine checks every block of it
    if let Some(m) = test_setting("ANTHEM_RELEASE_MEDIA") {
        w.extend(["--media".into(), m]);
    }
    w
}

fn fetch(log: &Path, say: Say, ask: &dyn Fn(&Licence) -> bool) -> Result<()> {
    say(&json!({"kind": "line", "id": "fetch", "text": FROM_APPLE}));
    let base = fetch_words();
    let mut build = None;
    let mut seen = |e: &Value| {
        if e["event"] == "fetched" {
            build = e["build"].as_str().map(str::to_string);
        }
    };
    loop {
        let accepted = state()["licence"].as_str().map(str::to_string);
        let mut args = base.clone();
        if let Some(sha) = &accepted {
            args.extend(["--accept-license".into(), "--license-sha256".into(), sha.clone()]);
        }
        let Some(l) = drive(&args, None, "fetch", log, say, &mut seen)? else { break };
        agree("fetch", &l, say, ask)?;
    }
    if let Some(b) = build {
        note("macos", json!(b))?;
    }
    Ok(())
}

/// Apple's licence as the engine shows it, put to the user by the step that runs.
fn agree(id: &str, l: &Value, say: Say, ask: &dyn Fn(&Licence) -> bool) -> Result<()> {
    let (sha, text) = (l["sha256"].as_str().unwrap_or("").to_string(), l["text"].as_str().unwrap_or("").to_string());
    ensure!(!sha.is_empty() && !text.is_empty() && state()["licence"] != json!(sha), "Apple's licence could not be read");
    let file = sys().join("licence-macos.txt");
    std::fs::write(&file, &text)?;
    let l = Licence { what: "Apple's software licence for macOS".into(), text, sha256: sha.clone(), file };
    say(&json!({"kind": "licence", "id": id, "what": l.what, "file": l.file, "sha256": l.sha256}));
    ensure!(ask(&l), "{} was not accepted: macOS was not downloaded", l.what);
    note("licence", json!(sha))
}

/// Asks about Apple's licence now, before anything long begins; an engine without a yes shows it and stops.
fn apple_licence(log: &Path, say: Say, ask: &dyn Fn(&Licence) -> bool) -> Result<()> {
    if state()["licence"].is_null() {
        if let Some(l) = drive(&fetch_words(), None, "parts", log, say, &mut |_| ())? {
            agree("parts", &l, say, ask)?;
        }
    }
    Ok(())
}

/// The PCI devices the engine is told of (--pci): those Anthem's machines have, not this computer's.
const DEVICES: &str = "8086:29c0,8086:2918,8086:2922,8086:2930,1b36:000d,1b36:0010,8086:10d3,1234:1111,1af4:1050,1af4:1041,1af4:1042,1af4:1043,1af4:1059,1af4:1053";

/// Programs translated at the same time: two threads stay for the user.
fn jobs() -> usize {
    if let Some(n) = test_setting("ANTHEM_RELEASE_JOBS").and_then(|n| n.parse().ok()) {
        return n;
    }
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).saturating_sub(2).clamp(1, 32)
}

/// About how long a step takes here. Measured on 2026-12-28: the parts 71 minutes with 14 jobs on a PC that was busy with other
/// work too, 106 on 2026-12-29 (no formula for fewer threads). Preparing: 16 to 38 minutes with 18 jobs, 21 to 26 with 0.1.5;
/// about a third of it is translating, which is all that gets faster with more threads. The disk: 5 to 8 minutes.
fn minutes(s: &Step) -> u32 {
    if s.id == "make" { 16 + 100 / jobs() as u32 } else { s.minutes }
}

/// The volume straight from the lists of what belongs in it, as the installer does it on a PC: the same volume, without a
/// second copy of 11 GB on the way.
fn no_second_copy(engine_can: bool) -> Vec<String> {
    if engine_can { words(&["--image-from", "entries"]) } else { Vec::new() }
}

fn make(account: &Account, log: &Path, say: Say) -> Result<()> {
    let jobs = jobs();
    let mut args = words(&["build", "--cache", "cache", "--out", "out", "--assets"]);
    args.push(engine(&engine_name().context("the engine is not here yet")?).join("assets").to_string_lossy().into_owned());
    args.extend(words(&["--password-stdin", "--installed", "--aot", "all", "--aot-backend", "cranelift", "--jobs"]));
    args.extend([jobs.to_string(), "--size".into(), if account.disk == 0 { vdisk::DEFAULT } else { account.disk }.to_string(), "--user".into(), account.user.clone()]);
    if !account.full_name.is_empty() {
        args.extend(["--full-name".into(), account.full_name.clone()]);
    }
    if let Some(zone) = std::fs::canonicalize("/etc/localtime").ok().and_then(|p| Some(p.to_str()?.split_once("zoneinfo/")?.1.to_string())) {
        args.extend(["--timezone".into(), zone]);
    }
    if engine_has("--pci") {
        args.extend(words(&["--pci", DEVICES]));
    }
    args.extend(no_second_copy(engine_has("--image-from")));
    let virtio = engine_has("--virtio");
    if virtio {
        args.push("--virtio".into());
    }
    if let (true, Some(o)) = (account.autologin, ["--autologin", "--test-autologin"].into_iter().find(|o| engine_has(o))) {
        args.push(o.into());
    } else if account.autologin {
        say(&json!({"kind": "line", "id": "make", "text": "This Anathema can't set up logging in by itself; macOS has it in System Settings, Users & Groups"}));
    }
    let helper = account.helper && engine_has("--test-vm");
    if helper {
        let to = engine(&engine_name().context("the engine is not here yet")?).join("assets/nocry-adbd");
        std::fs::write(&to, HELPER).with_context(|| to.display().to_string())?;
        args.push("--test-vm".into());
    } else if account.helper {
        say(&json!({"kind": "line", "id": "make", "text": "This Anathema can't put Anthem's helper into macOS: copying files and shared folders that open by themselves will be missing"}));
    }
    ensure!(drive(&args, Some(&account.password), "make", log, say, &mut |_| ())?.is_none(), "the engine asks for a licence again");
    note("virtio", json!(virtio))?;
    note("helper", json!(helper))?;
    let assets = engine(&engine_name().context("the engine is not here yet")?).join("assets");
    note("virtio_gpu", json!(takes_virtio_gpu(&assets)))?;
    note("drivers", json!(drivers(&assets, helper)))
}

fn write_disk(log: &Path, say: Say) -> Result<()> {
    let new = sys().join("disk.new.img");
    let _ = std::fs::remove_file(&new);
    // the volume is made: what it was made from (some 55 GB with the download) makes room for the disk
    for d in ["cache", "tmp", "out/inputs", "out/tree", "out/aot"] {
        let _ = std::fs::remove_dir_all(sys().join(d));
    }
    let to = "image:disk.new.img";
    drive(&words(&["write-stick", "--disk", to, "--confirm", to, "--out", "out"]), None, "disk", log, say, &mut |_| ())?;
    // machines are made on top of it and it must never change under them
    std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o444))?;
    std::fs::rename(&new, sys().join("disk.img"))?;
    let _ = std::fs::remove_dir_all(sys().join("out"));
    // (should the disk ever be taken away: what it was made from is gone too, so everything begins anew)
    note("done", json!({}))?;
    parts::tidy();
    Ok(())
}

#[cfg(test)]
#[path = "release/tests.rs"]
mod tests;
