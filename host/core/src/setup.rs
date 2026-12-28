//! Setting up from nothing: the steps from an empty work folder to a system disk machines are made
//! from (`anthem setup`, and the window's set-up). Each step is one of Anathema's own tools or
//! pipeline steps, run with Anthem's folders; Anthem adds the order, what is done already, the
//! licences, the progress, and tidying up. Nothing is downloaded from Apple before the user has
//! read its licence and typed the agreement themselves.
//!
//! Each build of macOS is set up for itself (versions.rs), beside the others: everything is in the
//! version's `system` folder (`<work>/system` for 26C5056a, else `<work>/macos/<build>/system`), which
//! is the pipeline's work folder:
//!   dl27/SharedSupport.dmg   Apple's macOS installer image (kept: a system can be built again without downloading)
//!   kdk/, sdk/               Apple's Kernel Debug Kit and the SDK's kernel headers (where the engine names none)
//!   prebuilt/                the recompiler's runtime, built here
//!   root27/                  the system as the installer has it (39 GB; removed on the way where the disk is short)
//!   aot/                     its programs recompiled to x86-64 (the one-time translation)
//!   tree273 (+ .meta.json)   the installed system as a folder: what disks are made from
//!   deb/anthem-<kind>.target.qcow2, .stick.img    a system disk and its stick, for `create ... system=<kind>`
//!   done/<step>              a step ran to its end (what it made may have been tidied away since)
//!   logs/<step>.log
//!
//! A build from macOS 27 alone: the pipeline's step for stand-ins from an older macOS is run with
//! TAHOE=none, which leaves them out. Seen in the root's own log of a build on this path: 1,008
//! programs recompiled, none stood in for.

use crate::release;
use crate::engine::{self, Engine};
use crate::paths;
use crate::versions::{self, Version};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

const NAME: &str = "anthem";

/// A step; {version}, {name}, {build}, {kdk} and {gb} in its texts are the version's (Version::fill).
pub struct Step {
    pub id: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    /// About how long, in minutes, on a computer with 20 processor threads and a fast disk (a
    /// download: at 100 Mbit/s).
    pub minutes: u32,
    /// Whose licence the user has to accept first.
    pub licence: Option<&'static str>,
}

pub const STEPS: &[Step] = &[
    Step { id: "engine", title: "Anathema", about: "The engine: Anathema's tools and pipeline, cloned from its repository (or the checkout you named).", minutes: 1, licence: None },
    Step { id: "programs", title: "Anathema's programs", about: "Built from the engine: the recompiler (m27aot), the image tools (anathema-media) and the kext linker.", minutes: 4, licence: None },
    Step {
        id: "installer",
        title: "macOS {version} from Apple",
        about: "Apple's installer image for {name} ({build}), {gb} GB, from Apple's software update servers. It is kept, so a system can be built again without downloading.",
        minutes: 30,
        licence: Some("Apple's software licence agreement for {name} ({build})"),
    },
    Step {
        id: "kdk",
        title: "Kernel Debug Kit",
        about: "Apple's Kernel Debug Kit {kdk}: the kernel and Apple's x86-64 kernel extensions the stick is made of (1.3 GB, and 1 GB unpacked).",
        minutes: 4,
        licence: Some("Apple's terms for the Kernel Debug Kit {kdk}"),
    },
    Step {
        id: "sdk",
        title: "Kernel headers",
        about: "The kernel's headers from Apple's macOS SDK, which Anathema's own kernel extensions are built against (70 MB kept).",
        minutes: 2,
        licence: Some("Apple's macOS SDK and Xcode agreement"),
    },
    Step { id: "runtime", title: "The recompiler's runtime", about: "Built here with clang and LLVM's libc++ headers (fetched from the LLVM project), without Apple's SDK.", minutes: 2, licence: None },
    Step { id: "extract", title: "Unpack the system", about: "The {name} system out of the installer image, laid out as on a Mac (39 GB).", minutes: 4, licence: None },
    Step { id: "exports", title: "List what the system exports", about: "Every symbol the x86-64 system libraries have, so that what a program asks for can be checked.", minutes: 1, licence: None },
    Step { id: "root", title: "Assemble the x86-64 system", about: "Apple's own x86-64 code where {version} has it; nothing from an older macOS is put in.", minutes: 2, licence: None },
    Step {
        id: "translate",
        title: "Recompile {version}'s programs",
        about: "The one-time translation: about 1,000 programs that Apple ships for arm64 only are recompiled to x86-64. The long step.",
        minutes: 55,
        licence: None,
    },
    Step { id: "payload", title: "Collect the recompiled programs", about: "With the system's x86-64 library cache, as the installed system needs them.", minutes: 1, licence: None },
    Step { id: "install", title: "Install into a folder", about: "The finished system as a folder (28 GB), from which disks are made. What was only needed until here is removed.", minutes: 3, licence: None },
    Step { id: "adbd", title: "The guest's adb daemon", about: "nocry-adbd for macOS, built with zig: the root shell and file transfer Anthem uses.", minutes: 1, licence: None },
    Step { id: "images", title: "A system disk", about: "A disk with the macOS desktop and the stick it starts from. Machines are made from it and keep only what they change.", minutes: 4, licence: None },
];

/// What a licence step puts before the user.
pub struct Licence {
    pub what: String,
    pub text: String,
    /// of the text: an acceptance is of this text and no other
    pub sha256: String,
    /// where the text is, for reading it at leisure
    pub file: PathBuf,
}

/// What `run` tells of itself: JSON, a kind each.
///   {"kind":"begin","pid","job","kinds","only","until","system","macos"}   the first of a run (job: started by the window)
///   {"kind":"step","id","title","state":"start"|"done"|"failed"|"skipped","n","of"[,"error"][,"seconds"]}
///   {"kind":"line","id","text"}                       a line the step said (also in its log)
///   {"kind":"status","id","text"}                     a passing line: a download's progress
///   {"kind":"progress","id","done","total","what"}    counted work: programs recompiled
///   {"kind":"licence","id","what","file","sha256"}    before the question (the window shows the file)
/// Each has "t": when, in seconds since 1970.
pub type Say<'a> = &'a dyn Fn(&Value);

struct Ctx {
    version: Version,
    /// the Kernel Debug Kit's build
    kit: String,
    /// the version's system folder
    sys: PathBuf,
    /// cargo's target folder for the engine's programs
    target: PathBuf,
    engine: Option<Engine>,
}

impl Ctx {
    fn new(v: &Version) -> Ctx {
        Ctx {
            version: v.clone(),
            kit: v.kdk(),
            sys: v.system_dir(),
            target: v.engine_home().join("target"),
            // (a checkout that has moved on to another build since it was named is not this version's any more)
            engine: engine::load(v).filter(|e| e.checkout.join(engine::PIPELINE).is_dir() && versions::builds_of(&e.checkout).0 == v.build),
        }
    }
    /// work.json says something else now
    fn engine_changed(&mut self) {
        *self = Ctx::new(&self.version);
    }
    fn checkout(&self) -> Result<&Path> {
        self.engine.as_ref().map(|e| e.checkout.as_path()).ok_or_else(|| anyhow!("there is no engine yet (anthem setup run engine)"))
    }
    fn pipeline(&self) -> Result<PathBuf> {
        Ok(self.checkout()?.join(engine::PIPELINE))
    }
    /// The engine's own where it names a good one (a user who has Anathema), else the system folder's.
    fn kdk(&self) -> PathBuf {
        self.engine
            .as_ref()
            .map(|e| e.kdk.clone())
            .filter(|k| engine::kernel_of(k, &self.kit).is_file())
            .unwrap_or_else(|| self.sys.join("kdk"))
    }
    fn sdk(&self) -> PathBuf {
        self.engine
            .as_ref()
            .map(|e| e.sdk.clone())
            .filter(|s| engine::headers_of(s).is_dir())
            .or_else(engine::shared_sdk)
            .unwrap_or_else(|| self.sys.join("sdk/MacOSX.sdk"))
    }
    fn dmg(&self) -> PathBuf {
        self.sys.join("dl27/SharedSupport.dmg")
    }
    /// A Kernel Debug Kit the user brought along (`use_own`), in place of the download.
    fn own_kdk(&self) -> PathBuf {
        self.sys.join("kdk").join("brought.dmg")
    }
    fn deb(&self) -> PathBuf {
        self.sys.join("deb")
    }
    fn media(&self) -> PathBuf {
        self.target.join("release/anathema-media")
    }
    fn m27aot(&self) -> PathBuf {
        self.target.join("aot/release/m27aot")
    }
    /// The recompiler's backend: Cranelift for program code, clang for the glue, m27aot's default vector mode, where
    /// the checkout's m27aot has the Cranelift backend (its cargo feature); else its C backend, as before. ANTHEM_AOT_BACKEND=c goes back to the C backend.
    fn cranelift(&self) -> bool {
        std::env::var("ANTHEM_AOT_BACKEND").as_deref() != Ok("c") && self.checkout().is_ok_and(has_cranelift)
    }
    fn kextld(&self) -> PathBuf {
        self.target.join("release/anathema-kextld")
    }
    fn marker(&self, id: &str) -> PathBuf {
        self.sys.join("done").join(id)
    }
    fn log(&self, id: &str) -> PathBuf {
        self.sys.join("logs").join(format!("{id}.log"))
    }

    /// The environment of a pipeline step: Anthem's folders, a build from 27 alone, the programs built here.
    fn pipeline_env(&self, cmd: &mut Command) {
        // (switches of a shell this was started from must not reach the build)
        for (k, _) in std::env::vars() {
            if k.starts_with("M27_")
                || [
                    "TAHOE",
                    "WORK",
                    "DEB",
                    "DEBDIR",
                    "NAME",
                    "TREE",
                    "META",
                    "FORCE",
                    "KEEP_TREE",
                    "ADBD",
                    "ADBD_ON",
                    "AOT_OVERLAY",
                    "INSTALL",
                ]
                .contains(&k.as_str())
            {
                cmd.env_remove(k);
            }
        }
        cmd.env("WORK", &self.sys)
            .env("DEB", "local")
            .env("DEBDIR", self.deb())
            .env("NAME", NAME)
            .env("INSTALL", "host")
            .env("TAHOE", "none")
            .env("M27_DMG", self.dmg())
            .env("SRC_ROOT", self.sys.join("root27"))
            .env("KDK_DIR", self.kdk())
            .env("SDK", self.sdk())
            .env("AOT_RT_OBJS", self.sys.join("prebuilt/rt"))
            .env("M27AOT_LIBCXX_INC", self.sys.join("prebuilt/libcxx/v1"))
            .env("M27AOT", self.m27aot())
            .env("ANATHEMA_MEDIA", self.media())
            .env("KEXTLD", self.kextld())
            .env("CARGO_TARGET_DIR", &self.target)
            .env("M27_KEXT_LINUX", "1")
            // a desktop machine goes to its desktop by itself, as it always did here. Newer pipelines stop at the login
            // window unless this is set, with a password only the work folder has (older ones do not look at it)
            .env("M27_AUTOLOGIN", "1");
        // the backend for pipelines that choose it (AOT_*, config.sh) and for those that do not (M27AOT_*, read by
        // m27aot itself). The glue through clang: Cranelift's own glue crashed launchd at boot (Anathema, 2026-12-16).
        // M27AOT_CL_VMEM never reaches a step: with it the Dock ran but was never drawn, and m27aot refuses it
        let cl = self.cranelift();
        for k in [
            "AOT_BACKEND",
            "AOT_GLUE",
            "AOT_VREGS",
            "AOT_FEATURES",
            "M27AOT_BACKEND",
            "M27AOT_CL_CGLUE",
            "M27AOT_CL_VMEM",
            "M27AOT_CL_GLUE",
        ] {
            cmd.env_remove(k);
        }
        if cl {
            cmd.env("AOT_BACKEND", "cranelift").env("AOT_GLUE", "clang").env("M27AOT_BACKEND", "cranelift").env("M27AOT_CL_CGLUE", "1");
        } else {
            cmd.env("AOT_BACKEND", "c").env("M27AOT_BACKEND", "c");
        }
    }

    /// What a step made is there (also when Anthem did not make it: a folder brought along).
    fn made(&self, id: &str) -> bool {
        let s = &self.sys;
        match id {
            "engine" => self.engine.is_some(),
            "programs" => {
                [self.media(), self.m27aot(), self.kextld()].iter().all(|p| p.is_file())
                    && self.engine.as_ref().is_none_or(|e| engine::built_from(&self.target, &e.checkout))
                    // (one built before Anthem asked for the Cranelift backend)
                    && (!self.cranelift() || backends(&self.m27aot()).iter().any(|b| b == "cranelift"))
            }
            "installer" => self.dmg().is_file() && s.join("dl27/SharedSupport.dmg.ok").is_file(),
            "kdk" => engine::kernel_of(&self.kdk(), &self.kit).is_file(),
            "sdk" => engine::headers_of(&self.sdk()).is_dir(),
            "runtime" => {
                ["rt.stamp", "aot_rt.c.o", "aot_cxx.cpp.o"].iter().all(|f| s.join("prebuilt/rt").join(f).is_file())
                    // (and from the recompiler's own sources, where it can say which: an older runtime lacks helpers
                    // newer code calls, Cranelift's among them)
                    && rt_stamp(&self.m27aot()).is_none_or(|want| {
                        std::fs::read_to_string(s.join("prebuilt/rt/rt.stamp")).is_ok_and(|have| have.trim() == want)
                    })
            }
            "extract" => s.join("root27/.done").is_file(),
            "exports" => std::fs::metadata(s.join("exports_all.txt")).is_ok_and(|m| m.len() > 0),
            "root" => ["inst.img", "overlay.tar", "signed.tar"].iter().all(|e| self.deb().join(format!("{NAME}.{e}")).is_file()),
            "translate" => s.join("aot/list.tsv").is_file(),
            "payload" => s.join("payload").is_dir() && s.join("payload.tar").is_file(),
            "install" => s.join("tree273/System").is_dir() && s.join("tree273.meta.json").is_file(),
            "adbd" => s.join("adbd/nocry-adbd").is_file(),
            "images" => image(&self.sys, "desktop").is_some(),
            _ => false,
        }
    }

    /// The user brought along what this step would download: it asks for no licence.
    fn brought(&self, id: &str) -> bool {
        id == "kdk" && self.own_kdk().is_file()
    }

    /// Done: it ran to its end here (its marker), or what it makes is there.
    fn done(&self, id: &str) -> bool {
        self.made(id)
            || (self.marker(id).is_file()
                && !["engine", "programs", "installer", "kdk", "sdk", "runtime", "install", "adbd", "images"].contains(&id))
    }
}

/// The checkout's recompiler has the Cranelift backend: its cargo feature, and a pipeline that knows the switches
/// (config.sh's AOT_BACKEND).
fn has_cranelift(checkout: &Path) -> bool {
    let toml = std::fs::read_to_string(checkout.join("tools/m27/aot/Cargo.toml")).unwrap_or_default();
    let conf = std::fs::read_to_string(checkout.join(engine::PIPELINE).join("config.sh")).unwrap_or_default();
    toml.lines().any(|l| l.trim_start().starts_with("cranelift = [")) && conf.contains("AOT_BACKEND")
}

/// The backends an m27aot was built with (`m27aot --backends`; one from before that switch says nothing).
fn backends(m27aot: &Path) -> Vec<String> {
    Command::new(m27aot)
        .arg("--backends")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default()
}

/// The stamp of the runtime sources an m27aot was built from (`m27aot --rt-stamp`; none from one before that switch).
fn rt_stamp(m27aot: &Path) -> Option<String> {
    let o = Command::new(m27aot).arg("--rt-stamp").output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s| !s.is_empty())
}

/// A system disk of a kind ("desktop", "headless") that set-up made: (the disk, its stick).
pub fn image(sys: &Path, kind: &str) -> Option<(PathBuf, PathBuf)> {
    let d = sys.join("deb");
    let (disk, stick) = (d.join(format!("{NAME}-{kind}.target.qcow2")), d.join(format!("{NAME}-{kind}.stick.img")));
    (disk.is_file() && stick.is_file()).then_some((disk, stick))
}

/// The system disks there are of a version: [{"kind", "disk", "stick", "macos", "label"}].
pub fn systems(v: &Version) -> Value {
    if v.build == release::BUILD {
        // (no stick: it starts from its own disk)
        let disk = release::disk().into_iter();
        return json!(disk.map(|d| json!({"kind": "desktop", "disk": d, "stick": "", "macos": v.build, "label": v.label()})).collect::<Vec<_>>());
    }
    let sys = v.system_dir();
    json!(["desktop", "headless"]
        .iter()
        .filter_map(|k| image(&sys, k).map(|(d, s)| json!({"kind": k, "disk": d, "stick": s, "macos": v.build, "label": v.label()})))
        .collect::<Vec<_>>())
}

/// The nearest folder that is there, from `dir` up.
fn existing(dir: &Path) -> PathBuf {
    dir.ancestors().find(|p| p.exists()).unwrap_or(Path::new("/")).to_path_buf()
}

pub(crate) fn free_gb(dir: &Path) -> Option<u64> {
    let c = std::ffi::CString::new(existing(dir).as_os_str().as_encoded_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statvfs(c.as_ptr(), &mut st) } == 0).then(|| st.f_bavail * st.f_frsize / (1 << 30))
}

/// What a step takes of the disk while it runs and what of that is left when it has ended, in GB of
/// files (a file system that compresses takes less). Measured with 26C5056a on 2026-12-14.
fn room_of(step: &str, v: &Version, kinds: i64, reflinks: bool) -> (i64, i64) {
    match step {
        "engine" | "programs" | "sdk" | "runtime" | "exports" => (1, 1),
        "installer" => {
            let b = v.known.map(|k| k.installer_bytes).filter(|b| *b > 0).unwrap_or(19 << 30);
            (b.div_ceil(1 << 30) as i64, b.div_ceil(1 << 30) as i64)
        }
        "kdk" => (3, 3),
        "extract" => (ROOT27_GB, ROOT27_GB),
        "root" => (29, 29),
        "translate" => (3, 3),
        "payload" => (19, 19),
        // the folder and an image of it; then the root's and the payload's tars go, and the image
        "install" => (60, 30 - 29 - 9),
        // the disk as a container, then as qcow2, and the copy of the folder it is made from; a kind at a time
        "images" => (30 * (kinds - 1) + if reflinks { 60 } else { 90 }, 30 * kinds),
        _ => (0, 0),
    }
}

/// The system as the installer has it (root27): needed until the payload is collected.
const ROOT27_GB: i64 = 39;

/// Whether copies in this folder share their blocks (btrfs, XFS, bcachefs): a copy of the system then takes nothing.
fn reflinks(dir: &Path) -> bool {
    let Ok(c) = std::ffi::CString::new(existing(dir).as_os_str().as_encoded_bytes()) else { return false };
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statfs(c.as_ptr(), &mut st) } == 0) && [0x9123_683E, 0x5846_5342, 0xCA45_1A4E].contains(&(st.f_type & 0xffff_ffff))
}

/// The disk space these steps need at their fullest, in GB: (with everything kept, with root27 removed when
/// it has served).
fn room(steps: &[&str], v: &Version, kinds: i64, reflinks: bool, has_root27: bool) -> (i64, i64) {
    let peak = |slim: bool| {
        let (mut now, mut most) = (0, 0);
        let mut root27 = has_root27;
        for s in steps {
            root27 |= *s == "extract";
            if slim && root27 && ["install", "adbd", "images"].contains(s) {
                now -= ROOT27_GB;
                root27 = false;
            }
            let (takes, leaves) = room_of(s, v, kinds, reflinks);
            most = most.max(now + takes);
            now += leaves;
        }
        most
    };
    (peak(false), peak(true))
}

impl Ctx {
    /// What the steps that are still to do need of the disk (`room`).
    fn room_for(&self, steps: &[&str], kinds: i64) -> (i64, i64) {
        room(steps, &self.version, kinds, reflinks(&self.sys), self.made("extract"))
    }
}

/// Whether a version has a system disk, and what the rest of its set-up needs of the disk, in GB.
pub fn need(v: &Version) -> (bool, u64) {
    if v.build == release::BUILD {
        let p = release::plan();
        return (p["ready"] == true, p["needs_gb"].as_u64().unwrap_or(0));
    }
    let c = Ctx::new(v);
    let todo: Vec<&str> = STEPS.iter().map(|s| s.id).filter(|id| !c.done(id)).collect();
    (c.done("images"), c.room_for(&todo, 1).1.max(0) as u64)
}

/// The steps of a version and how far they are: {"macos": the version, "versions": all there are (versions::describe),
/// "system", "free_gb", "needs_gb", "steps": [{"id", "title", "about", "state": "done"|"todo", "minutes", "licence"}],
/// "next", "minutes_left", "ready", "systems", "running", "running_macos": the build whose set-up runs now}.
pub fn plan(v: &Version) -> Value {
    if v.build == release::BUILD {
        return release::plan();
    }
    let c = Ctx::new(v);
    let steps: Vec<Value> = STEPS
        .iter()
        .map(|s| {
            json!({"id": s.id, "title": v.fill(s.title), "about": v.fill(s.about), "minutes": s.minutes,
                   "licence": s.licence.filter(|_| !c.brought(s.id)).map(|l| v.fill(l)), "state": if c.done(s.id) { "done" } else { "todo" }})
        })
        .collect();
    let todo: Vec<&Step> = STEPS.iter().filter(|s| !c.done(s.id)).collect();
    let ids: Vec<&str> = todo.iter().map(|s| s.id).collect();
    json!({
        "macos": v.json(), "versions": versions::describe(),
        "system": c.sys, "free_gb": free_gb(&c.sys), "steps": steps,
        "next": todo.first().map(|s| s.id), "minutes_left": todo.iter().map(|s| s.minutes).sum::<u32>(),
        "ready": c.done("images"), "systems": systems(v), "running": running(v), "running_macos": running_any().map(|v| v.build),
        "needs_gb": c.room_for(&ids, 1).1,
    })
}

pub fn plan_text(p: &Value) -> String {
    let mut s = format!("Set-up of {}, in {}", p["macos"]["label"].as_str().unwrap_or(""), p["system"].as_str().unwrap_or(""));
    if let Some(g) = p["free_gb"].as_u64().filter(|_| !p["next"].is_null()) {
        s.push_str(&format!(" ({g} GB free; about {} GB needed from here)", p["needs_gb"]));
    }
    s.push('\n');
    for st in p["steps"].as_array().into_iter().flatten() {
        let mark = if st["state"] == "done" { "done" } else { "    " };
        let licence = if st["licence"].is_null() || st["state"] == "done" { "" } else { "  [asks you to accept a licence]" };
        s.push_str(&format!("  {mark}  {:<10} {}{licence}\n", st["id"].as_str().unwrap_or(""), st["title"].as_str().unwrap_or("")));
    }
    if let Some(m) = p["parts"]["missing"].as_array().filter(|m| !m.is_empty()) {
        let m: Vec<&str> = m.iter().filter_map(|m| m.as_str()).collect();
        s.push_str(&format!("Building Anathema's parts needs programs that this computer doesn't have yet: {}\n", m.join(", ")));
    }
    // where everything comes from (release.rs)
    for from in ["from_apple", "from_anathema"] {
        if let Some(t) = p[from].as_str() {
            s.push_str(&format!("{t}\n"));
        }
    }
    // (the version is said in a command only where it is not the usual one)
    let all = p["versions"].as_array().cloned().unwrap_or_default();
    let build = p["macos"]["build"].as_str().unwrap_or("");
    let usual = all.iter().any(|v| v["default"] == true && v["build"] == build);
    let macos = if usual { String::new() } else { format!(" macos={build}") };
    s.push_str(&match p["next"].as_str() {
        None => format!("Ready: anthem create NAME system=desktop{macos}\n"),
        Some(next) => format!("Next: {next} (anthem setup run{macos}); about {} minutes for what is left\n", p["minutes_left"]),
    });
    if p["macos"]["tested"] == false && !build.is_empty() {
        s.push_str(&format!("{} was not seen starting with Anthem yet: it may not.\n", p["macos"]["label"].as_str().unwrap_or("")));
    }
    if let Some(u) = p["macos"]["unfinished"].as_str().filter(|_| !p["next"].is_null()) {
        s.push_str(&format!("{u} (anthem engine set checkout=...)\n"));
    }
    for o in all.iter().filter(|o| o["build"] != build) {
        let how = if o["ready"] == true {
            "is set up"
        } else if o["begun"] == true {
            "is begun"
        } else {
            "can be set up beside it"
        };
        s.push_str(&format!("{} {how}: anthem setup macos={}\n", o["label"].as_str().unwrap_or(""), o["build"].as_str().unwrap_or("")));
    }
    s
}

// ---- licences

fn sha256_hex(path: &Path) -> Result<String> {
    let out = Command::new("sha256sum").arg(path).output().context("sha256sum")?;
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .map(str::to_string)
        .ok_or_else(|| anyhow!("sha256sum said nothing of {}", path.display()))
}

fn licences_file() -> PathBuf {
    paths::work().join("library").join("licences.json")
}

/// When this text was accepted here before for this version, if it was. (An acceptance is for the version it was
/// given for: what was agreed to for a beta says nothing of the final release, whose text may even be the same.
/// One written down without a version is from before there was a choice.)
pub fn accepted(sha256: &str, v: &Version) -> Option<String> {
    let all: Value = serde_json::from_slice(&std::fs::read(licences_file()).ok()?).ok()?;
    accepted_in(&all[sha256], &v.build)
}

fn accepted_in(entry: &Value, build: &str) -> Option<String> {
    let when = if entry["macos"].is_object() {
        &entry["macos"][build]
    } else if build == versions::FIRST {
        &entry["accepted"]
    } else {
        return None;
    };
    when.as_str().map(str::to_string)
}

fn record(l: &Licence, v: &Version) -> Result<()> {
    let f = licences_file();
    std::fs::create_dir_all(f.parent().unwrap())?;
    let mut all: Value =
        std::fs::read(&f).ok().and_then(|b| serde_json::from_slice(&b).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}));
    let now = Command::new("date")
        .args(["-u", "+%Y-%m-%dT%H:%M:%SZ"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let mut per = json!({});
    for b in versions::list() {
        if let Some(when) = accepted_in(&all[&l.sha256], &b.build) {
            per[&b.build] = json!(when);
        }
    }
    per[&v.build] = json!(now);
    all[&l.sha256] = json!({"what": l.what, "accepted": now, "text": l.file, "macos": per});
    std::fs::write(f, crate::jsonfmt::to_string(&all))?;
    Ok(())
}

/// The user's yes to a licence, asked unless this very text was accepted here for this version before. Err: not accepted.
pub(crate) fn agree(v: &Version, id: &str, l: &Licence, say: Say, ask: &dyn Fn(&Licence) -> bool) -> Result<()> {
    if let Some(when) = accepted(&l.sha256, v) {
        say(
            &json!({"kind": "line", "id": id, "text": format!("{}: accepted here on {when} (this text, sha256 {})", l.what, &l.sha256[..16])}),
        );
        return Ok(());
    }
    say(&json!({"kind": "licence", "id": id, "what": l.what, "file": l.file, "sha256": l.sha256}));
    if !ask(l) {
        bail!("{} was not accepted: nothing was downloaded", l.what);
    }
    record(l, v)
}

/// What a licence step calls the licence, for this version.
fn licence_of(c: &Ctx, id: &str) -> String {
    c.version.fill(STEPS.iter().find(|s| s.id == id).and_then(|s| s.licence).unwrap_or_default())
}

/// The notice before the Kernel Debug Kit is fetched. For 26C5056a word for word what it always was: an
/// acceptance given before still counts.
fn kdk_notice(v: &Version, kit: &str) -> String {
    let mut s = KDK_NOTICE.replace("{kdk}", kit).replace("{version}", v.known.map(|k| k.version).unwrap_or("27"));
    if v.build != versions::FIRST {
        s = s.replace("(github.com/dortania/KdkSupportPkg, 1.1 GB)", "(github.com/dortania/KdkSupportPkg, 1.3 GB)");
    }
    if kit != v.build {
        s = s.replacen(
            "\n\n",
            &format!("\nIt is used for macOS {}, for which Apple published no kit of its own: the kernel is the same.\n\n", v.build),
            1,
        );
    }
    s
}

const KDK_NOTICE: &str = "Apple's Kernel Debug Kit for macOS {version} (build {kdk})

The Kernel Debug Kit is Apple's software: the macOS kernel and Apple's kernel extensions with their
debugging information. Apple publishes it for developers on developer.apple.com, under the terms that
come with it and Apple's developer agreements; those terms say what it may be used for.

Anthem downloads it from a mirror on GitHub (github.com/dortania/KdkSupportPkg, 1.1 GB), not from Apple,
and checks the file against a SHA-256 that Anathema pins. It unpacks the kernel and the kernel
extensions for x86-64 from it; a machine's stick is made of those.

By going on you say that you have the right to use Apple's Kernel Debug Kit under Apple's terms.
Do not share the download, what is unpacked from it, or the sticks made with it.
";

// ---- the steps

fn run(c: &Ctx, id: &str, cmd: &mut Command, say: Say) -> Result<()> {
    std::fs::create_dir_all(c.sys.join("logs"))?;
    engine::run_watched(cmd, &c.log(id), &|text, passing| {
        say(&json!({"kind": if passing { "status" } else { "line" }, "id": id, "text": text}));
    })
}

fn pipeline_step(c: &Ctx, id: &str, script: &str, args: &[&str], more: &[(&str, &str)], say: Say) -> Result<()> {
    let mut cmd = Command::new("bash");
    cmd.arg(c.pipeline()?.join(script)).args(args);
    c.pipeline_env(&mut cmd);
    cmd.envs(more.iter().copied());
    run(c, id, &mut cmd, say)
}

fn targets(c: &Ctx) -> usize {
    let list = c.pipeline().ok().and_then(|p| std::fs::read_to_string(p.join("aot_targets.txt")).ok()).unwrap_or_default();
    list.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).count()
}

fn do_step(c: &mut Ctx, id: &str, kinds: &str, say: Say, ask: &dyn Fn(&Licence) -> bool) -> Result<()> {
    let sys = c.sys.clone();
    match id {
        "engine" => {
            let Some(k) = c.version.known else {
                bail!("Anthem knows no Anathema for macOS {}: name a checkout (anthem engine set checkout=...)", c.version.build);
            };
            let at = c.version.engine_home().join("anathema");
            if !at.join(".git").is_dir() {
                run(c, id, Command::new("git").args(["clone", "--no-checkout", k.repository]).arg(&at), say)?;
            }
            if !at.join(engine::PIPELINE).is_dir() {
                run(c, id, Command::new("git").arg("-C").arg(&at).args(["-c", "advice.detachedHead=false", "checkout", k.revision]), say)?;
            }
            let (build, _) = versions::builds_of(&at);
            if build != c.version.build {
                bail!(
                    "{} of {} is for macOS {build} now, not for {}: name a checkout for it (anthem engine set checkout=...)",
                    k.revision,
                    k.repository,
                    c.version.build
                );
            }
            engine::set(&json!({ "macos": c.version.build, "checkout": at }))?;
            c.engine_changed();
            Ok(())
        }
        "programs" => {
            let checkout = c.checkout()?.to_path_buf();
            engine::build_into(&c.target, &checkout)?;
            let mut cmd = Command::new("cargo");
            cmd.args(["build", "--release", "-p", "anathema-media", "-p", "anathema-kc"])
                .current_dir(&checkout)
                .env("CARGO_TARGET_DIR", &c.target);
            run(c, id, &mut cmd, say)?;
            // (the recompiler is a workspace of its own in the checkout; with its Cranelift backend where it has one)
            let mut cmd = Command::new("cargo");
            cmd.args(["build", "--release"]).current_dir(checkout.join("tools/m27/aot")).env("CARGO_TARGET_DIR", c.target.join("aot"));
            if c.cranelift() {
                cmd.args(["--features", "cranelift"]);
            }
            run(c, id, &mut cmd, say)?;
            let have = backends(&c.m27aot());
            say(
                &json!({"kind": "line", "id": id, "text": format!("The recompiler's backends: {}; translating with {}", if have.is_empty() { "c (it does not list them)".to_string() } else { have.join(", ") }, if c.cranelift() { "Cranelift (glue through clang)" } else { "C" })}),
            );
            Ok(())
        }
        "installer" => {
            let dest = sys.join("dl27");
            let tool = c.pipeline()?.join("fetch_apple.py");
            let out = Command::new("python3")
                .arg("-I")
                .arg(&tool)
                .args([c.version.build.as_str(), "--dest"])
                .arg(&dest)
                .arg("--license-only")
                .output()?;
            if !out.status.success() {
                bail!("Apple's licence could not be fetched: {}", String::from_utf8_lossy(&out.stderr).trim().lines().last().unwrap_or(""));
            }
            let file = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
            let l = Licence { what: licence_of(c, id), text: std::fs::read_to_string(&file)?, sha256: sha256_hex(&file)?, file };
            agree(&c.version, id, &l, say, ask)?;
            let mut cmd = Command::new("python3");
            cmd.arg("-I").arg(&tool).args([c.version.build.as_str(), "--dest"]).arg(&dest).arg("--accept-license");
            run(c, id, &mut cmd, say)?;
            std::fs::write(sys.join("dl27/SharedSupport.dmg.ok"), b"")?;
            Ok(())
        }
        "kdk" => {
            let kdk = sys.join("kdk");
            let dmg = if c.own_kdk().is_file() {
                c.own_kdk().to_string_lossy().to_string()
            } else {
                let file = sys.join("kdk-notice.txt");
                std::fs::create_dir_all(&sys)?;
                let text = kdk_notice(&c.version, &c.kit);
                std::fs::write(&file, &text)?;
                let l = Licence { what: licence_of(c, id), text, sha256: sha256_hex(&file)?, file };
                agree(&c.version, id, &l, say, ask)?;
                say(&json!({"kind": "line", "id": id, "text": format!("Downloading the Kernel Debug Kit {} (1.3 GB)", c.kit)}));
                let out = Command::new(c.media()).args(["kdk", "fetch", &c.kit, "--out"]).arg(&kdk).output()?;
                if !out.status.success() {
                    bail!(
                        "the Kernel Debug Kit could not be fetched: {}",
                        String::from_utf8_lossy(&out.stderr).trim().lines().last().unwrap_or("")
                    );
                }
                String::from_utf8_lossy(&out.stdout).trim().lines().last().unwrap_or("").to_string()
            };
            let mut cmd = Command::new(c.media());
            cmd.args(["kdk", "extract", &dmg]).arg(kdk.join(format!("k_{}/kdk_files", c.kit)));
            run(c, id, &mut cmd, say)?;
            engine::set(&json!({ "macos": c.version.build, "kdk": kdk }))?;
            c.engine_changed();
            Ok(())
        }
        "sdk" => {
            let dest = sys.join("sdk");
            let tool = c.checkout()?.join("tools/m27/kext/fetch_kernel_headers.py");
            let out = Command::new("python3").arg("-I").arg(&tool).arg("--dest").arg(&dest).arg("--license-only").output()?;
            if !out.status.success() {
                bail!(
                    "Apple's SDK licence could not be fetched: {}",
                    String::from_utf8_lossy(&out.stderr).trim().lines().last().unwrap_or("")
                );
            }
            let file = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim().lines().last().unwrap_or(""));
            let l = Licence { what: licence_of(c, id), text: std::fs::read_to_string(&file)?, sha256: sha256_hex(&file)?, file };
            agree(&c.version, id, &l, say, ask)?;
            let mut cmd = Command::new("python3");
            cmd.arg("-I").arg(&tool).arg("--dest").arg(&dest).arg("--accept-license");
            run(c, id, &mut cmd, say)?;
            engine::set(&json!({ "macos": c.version.build, "sdk": dest.join("MacOSX.sdk") }))?;
            c.engine_changed();
            Ok(())
        }
        "runtime" => {
            let libcxx = sys.join("prebuilt/libcxx");
            if !libcxx.join("v1").is_dir() {
                let _ = std::fs::remove_dir_all(&libcxx);
                std::fs::create_dir_all(sys.join("prebuilt"))?;
                let mut cmd = Command::new("bash");
                cmd.arg(c.checkout()?.join("tools/m27/aot/rt/sdkfree/fetch-libcxx.sh")).arg(&libcxx);
                run(c, id, &mut cmd, say)?;
            }
            let mut cmd = Command::new(c.m27aot());
            cmd.arg("--build-rt")
                .arg(sys.join("prebuilt/rt"))
                .arg("--sdkfree")
                .env("M27AOT_LIBCXX_INC", libcxx.join("v1"))
                .current_dir(c.checkout()?.join("tools/m27/aot"));
            run(c, id, &mut cmd, say)
        }
        "extract" => pipeline_step(c, id, "05-src-portable.sh", &[], &[], say),
        "exports" => {
            pipeline_step(c, id, "10-tahoe-portable.sh", &[], &[], say)?;
            pipeline_step(c, id, "20-exports-portable.sh", &[], &[], say)
        }
        "root" => pipeline_step(c, id, "30-root-portable.sh", &[], &[], say),
        "translate" => {
            let total = targets(c);
            let n = std::cell::Cell::new(0usize);
            let counted = |v: &Value| {
                // ("[21:06:26] aot System_Library_CoreServices_Dock...": one line a program, done before or now)
                if let Some(what) = v["text"].as_str().filter(|_| v["kind"] == "line").and_then(|t| t.split_once("] aot ")).map(|(_, w)| w)
                {
                    if !what.starts_with(':') {
                        n.set(n.get() + 1);
                        say(
                            &json!({"kind": "progress", "id": id, "done": n.get().min(total), "total": total, "what": what.trim_end_matches(": up to date")}),
                        );
                    }
                }
                say(v);
            };
            pipeline_step(c, id, "40-aot-portable.sh", &[], &[], &counted)
        }
        "payload" => pipeline_step(c, id, "50-payload-portable.sh", &[], &[], say),
        "install" => {
            pipeline_step(c, id, "81-install-host.sh", &[], &[("KEEP_TREE", "1"), ("FORCE", "1")], say)?;
            // what was only needed until here (about 65 GB): the root's tars, the payload's tar, and the disk
            // of no kind that the step makes beside the folder (disks are made per kind by the last step)
            let gone = ["inst.img", "overlay.tar", "signed.tar", "container.img"].map(|e| c.deb().join(format!("{NAME}.{e}")));
            for f in gone.iter().chain([sys.join("payload.tar")].iter()) {
                let _ = std::fs::remove_file(f);
            }
            say(
                &json!({"kind": "line", "id": id, "text": "Removed what was only needed until here (the root's tars, the payload's tar, the first disk image)"}),
            );
            Ok(())
        }
        "adbd" => {
            let mut cmd = Command::new("bash");
            cmd.arg(c.checkout()?.join("tools/m27/adbd/build.sh")).arg(sys.join("adbd")).env("M27AOT", c.m27aot());
            run(c, id, &mut cmd, say)
        }
        "images" => {
            // the stick with the switches of a machine with every setting at its default (engine::stick_switches):
            // left to itself the step builds one for a single processor (seen: hw.ncpu 1, a desktop that stays black)
            let switches = engine::stick_switches(&json!({}));
            let adbd = sys.join("adbd/nocry-adbd").to_string_lossy().to_string();
            let mut more: Vec<(&str, &str)> = switches.iter().map(|(k, v)| (*k, v.as_str())).collect();
            more.extend([("ADBD", adbd.as_str()), ("FORCE", "1"), ("REBUILD_STICK", "1")]);
            // Vulkan in every system disk where this computer can build it: Venus (gpu=virtio-3d) and lavapipe (any
            // machine, on the processor). Without the tools the disks are made as before, with a line that says so.
            let (drivers, why) = vulkan_drivers(c);
            if let Some(d) = drivers {
                more.push(("M27_VULKAN", d));
            }
            say(&json!({"kind": "line", "id": id, "text": why}));
            pipeline_step(c, id, "92-vm-images.sh", &[kinds], &more, say)
        }
        other => bail!("there is no step \"{other}\" (anthem setup lists them)"),
    }
}

/// Which Vulkan drivers the images step can put in the system disks (its M27_VULKAN), and a line saying so.
/// Anathema's tools/m27/virtio3d/build-vulkan.sh builds them: Venus with meson, ninja, cmake and glslc; lavapipe also
/// with an LLVM the same version as the one it builds for macOS (its tblgen and llvm-config run here).
fn vulkan_drivers(c: &Ctx) -> (Option<&'static str>, String) {
    let Ok(checkout) = c.checkout() else { return (None, "No Vulkan in the system disks: no checkout".into()) };
    let script = std::fs::read_to_string(checkout.join("tools/m27/virtio3d/build-vulkan.sh")).unwrap_or_default();
    let images = std::fs::read_to_string(checkout.join("tools/m27/r273/pipeline/92-vm-images.sh")).unwrap_or_default();
    if script.is_empty() || !images.contains("M27_VULKAN") {
        return (None, "No Vulkan in the system disks: this Anathema checkout cannot put it there (no M27_VULKAN)".into());
    }
    let lacking: Vec<&str> =
        ["meson", "ninja", "cmake", "glslc", "clang", "ld64.lld", "llvm-ar"].into_iter().filter(|t| engine::tool(t).is_none()).collect();
    if !lacking.is_empty() {
        return (None, format!("No Vulkan in the system disks: building it needs {}", lacking.join(", ")));
    }
    // the LLVM build-vulkan.sh pins (LLVM=x.y.z) against the host's
    let want = script.split_whitespace().find_map(|w| w.strip_prefix("LLVM=")).unwrap_or("").to_string();
    let have = engine::tool("llvm-config")
        .and_then(|p| Command::new(p).arg("--version").output().ok())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    if !want.is_empty() && have == want && engine::tool("llvm-tblgen").is_some() {
        (Some("all"), "Vulkan in the system disks: Venus (gpu=virtio-3d) and lavapipe (on the processor)".into())
    } else {
        let why = if have.is_empty() { "no llvm-config".to_string() } else { format!("LLVM {have} here, {want} needed") };
        (Some("venus"), format!("Vulkan in the system disks: Venus only (gpu=virtio-3d); lavapipe needs LLVM {want} ({why})"))
    }
}

/// What a step needs of the checkout: a file, and a word that has to be in it ("": the file alone).
const PARTS: &[(&str, &str, &str)] = &[
    ("programs", "crates/anathema-media/Cargo.toml", ""),
    ("programs", "tools/m27/aot/Cargo.toml", ""),
    ("installer", "tools/m27/r273/pipeline/fetch_apple.py", "--license-only"),
    ("sdk", "tools/m27/kext/fetch_kernel_headers.py", "--license-only"),
    ("runtime", "tools/m27/aot/rt/sdkfree/fetch-libcxx.sh", ""),
    ("extract", "tools/m27/r273/pipeline/05-src-portable.sh", ""),
    ("exports", "tools/m27/r273/pipeline/10-tahoe-portable.sh", "none"),
    ("root", "tools/m27/r273/pipeline/30-root-portable.sh", ""),
    ("translate", "tools/m27/r273/pipeline/40-aot-portable.sh", ""),
    ("payload", "tools/m27/r273/pipeline/50-payload-portable.sh", ""),
    ("install", "tools/m27/r273/pipeline/81-install-host.sh", "KEEP_TREE"),
    ("adbd", "tools/m27/adbd/build.sh", ""),
    ("images", "tools/m27/r273/pipeline/92-vm-images.sh", ""),
    ("images", "tools/m27/r273/pipeline/70-stick-portable.sh", "M27_HEADLESS"),
];

/// What these steps need and the checkout does not have: ["images: tools/m27/r273/pipeline/92-vm-images.sh"].
fn lacks(checkout: &Path, steps: &[&str]) -> Vec<String> {
    PARTS
        .iter()
        .filter(|(step, file, word)| {
            steps.contains(step) && !std::fs::read_to_string(checkout.join(file)).is_ok_and(|text| text.contains(word))
        })
        .map(|(step, file, word)| format!("{step}: {file}{}", if word.is_empty() { String::new() } else { format!(" with {word}") }))
        .collect()
}

/// Whether a checkout has what every step needs.
pub(crate) fn can_all(checkout: &Path) -> bool {
    lacks(checkout, &STEPS.iter().map(|s| s.id).collect::<Vec<_>>()).is_empty()
}

/// Runs the steps that are not done, in order, up to and with `until` (None: all of them);
/// `only`: that one step, done before or not. `ask` puts a licence before the user and says
/// whether they accepted it. `kinds`: "desktop", "headless" or "both", for the last step. `anyway`: also
/// where the disk is too small for it.
#[allow(clippy::too_many_arguments)]
pub fn run_steps(
    v: &Version,
    anyway: bool,
    only: Option<&str>,
    until: Option<&str>,
    kinds: &str,
    say: Say,
    ask: &dyn Fn(&Licence) -> bool,
    job: bool,
) -> Result<()> {
    if !["desktop", "headless", "both"].contains(&kinds) {
        bail!("kinds: desktop, headless or both, not \"{kinds}\"");
    }
    for id in only.iter().chain(until.iter()) {
        if !STEPS.iter().any(|s| s.id == *id) {
            bail!("there is no step \"{id}\" (anthem setup lists them)");
        }
    }
    // every event with its time (seconds since 1970), and a first one that says a run begins
    let outer = say;
    let timed = |v: &Value| {
        let mut v = v.clone();
        v["t"] = json!(crate::machine::now());
        outer(&v);
    };
    let say: Say = &timed;
    let mut c = Ctx::new(v);
    if let Some(other) = running_any().filter(|o| o != v) {
        bail!("a set-up of {} is running: one at a time", other.label());
    }
    let last = until.and_then(|u| STEPS.iter().position(|s| s.id == u)).unwrap_or(STEPS.len() - 1);
    let todo: Vec<&str> = STEPS[..=last].iter().map(|s| s.id).filter(|id| only.map_or(!c.done(id), |o| o == *id)).collect();
    if !anyway {
        enough_room(&c, &todo, kinds)?;
    }
    std::fs::create_dir_all(c.sys.join("done"))?;
    // one set-up at a time in the system folder
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(c.sys.join("setup.lock"))?;
    if lock.try_lock().is_err() {
        bail!("a set-up is running already in {}", c.sys.display());
    }
    let of = STEPS.len();
    say(
        &json!({"kind": "begin", "pid": std::process::id(), "job": job, "kinds": kinds, "only": only, "until": until, "system": c.sys, "macos": v.build}),
    );
    for (n, step) in STEPS.iter().enumerate() {
        if only.is_some_and(|o| o != step.id) {
            continue;
        }
        let title = v.fill(step.title);
        let about = json!({"kind": "step", "id": step.id, "title": title, "n": n + 1, "of": of});
        let with = |state: &str, more: Value| {
            let mut v = about.clone();
            v["state"] = json!(state);
            for (k, x) in more.as_object().into_iter().flatten() {
                v[k] = x.clone();
            }
            v
        };
        if only.is_none() && c.done(step.id) {
            say(&with("skipped", json!({})));
        } else {
            say(&with("start", json!({"about": v.fill(step.about), "minutes": step.minutes})));
            let t0 = std::time::Instant::now();
            let _ = std::fs::remove_file(c.log(step.id));
            let _ = std::fs::remove_file(c.marker(step.id));
            let done = complete(&c, &todo[todo.iter().position(|t| *t == step.id).unwrap_or(0)..])
                .and_then(|_| make_room(&c, step.id, &todo, kinds, say))
                .and_then(|_| do_step(&mut c, step.id, kinds, say, ask));
            match done {
                Ok(()) => {
                    std::fs::write(c.marker(step.id), b"")?;
                    say(&with("done", json!({"seconds": t0.elapsed().as_secs()})));
                }
                Err(e) => {
                    say(&with("failed", json!({"error": format!("{e:#}"), "log": c.log(step.id), "seconds": t0.elapsed().as_secs()})));
                    return Err(e.context(format!("the step \"{}\" ({title})", step.id)));
                }
            }
        }
        if until == Some(step.id) {
            break;
        }
    }
    Ok(())
}

/// Err where the checkout cannot do what is left to do, before anything is asked of the user or downloaded for it.
fn complete(c: &Ctx, left: &[&str]) -> Result<()> {
    let Some(e) = &c.engine else { return Ok(()) };
    let lacks = lacks(&e.checkout, left);
    if !lacks.is_empty() {
        let can = left.iter().take_while(|s| !lacks.iter().any(|l| l.split(':').next() == Some(**s))).last();
        bail!(
            "this Anathema ({}) cannot do all of what is left for {}; it has no\n  {}\nName another checkout for it (anthem engine set \
             checkout=...){}",
            e.checkout.display(),
            c.version.label(),
            lacks.join("\n  "),
            can.map(|s| format!(", or run the steps it can do (--until {s})")).unwrap_or_default()
        );
    }
    Ok(())
}

/// Err where the disk has no room for these steps.
fn enough_room(c: &Ctx, todo: &[&str], kinds: &str) -> Result<()> {
    let needs = c.room_for(todo, if kinds == "both" { 2 } else { 1 }).1;
    match free_gb(&c.sys) {
        Some(free) if (free as i64) < needs => bail!(
            "{} needs about {needs} GB of disk space from here, and {} has {free} GB free. Make room, or put the work folder on \
             another disk (ANTHEM_WORK). --anyway starts it all the same: a file system that compresses takes less",
            c.version.label(),
            existing(&c.sys).display()
        ),
        _ => Ok(()),
    }
}

/// Before the system is installed into a folder: where the rest would not fit beside it, the system as the
/// installer had it is removed. It has served by then, and can be unpacked again from the installer image.
fn make_room(c: &Ctx, step: &str, todo: &[&str], kinds: &str, say: Say) -> Result<()> {
    if !["install", "images"].contains(&step) || !c.made("extract") {
        return Ok(());
    }
    let left = &todo[todo.iter().position(|t| *t == step).unwrap_or(0)..];
    let needs = c.room_for(left, if kinds == "both" { 2 } else { 1 }).0;
    if free_gb(&c.sys).is_none_or(|free| free as i64 >= needs + 10) {
        return Ok(());
    }
    say(
        &json!({"kind": "line", "id": step, "text": "The disk is short: removing the system as the installer had it (39 GB; it can be unpacked again)"}),
    );
    let _ = std::fs::write(c.marker("extract"), b"");
    let root = c.sys.join("root27");
    // (its mark of being whole first: what is left of an interrupted removal is not taken for a system)
    let _ = std::fs::remove_file(root.join(".done"));
    run(c, step, Command::new("chmod").args(["-R", "u+rwX"]).arg(&root), say)?;
    run(c, step, Command::new("rm").arg("-rf").arg(&root), say)
}

/// Brings along what the user already has, in place of a download: {"installer": FILE} - Apple's
/// SharedSupport.dmg for this version -, {"kdk": FILE} - the image of its Kernel Debug Kit. A link to the
/// file is made; it stays where it is and is only read.
pub fn use_own(v: &Version, what: &Value) -> Result<()> {
    let c = Ctx::new(v);
    let what = what.as_object().ok_or_else(|| anyhow!("setup use installer=FILE or kdk=FILE"))?;
    for (k, f) in what.iter().filter(|(k, _)| *k != "macos") {
        let file = std::fs::canonicalize(f.as_str().unwrap_or("")).with_context(|| format!("there is no file {f}"))?;
        let bytes = std::fs::metadata(&file)?.len();
        match k.as_str() {
            "installer" => {
                if bytes < (10u64 << 30) {
                    bail!(
                        "{}",
                        v.fill(&format!(
                            "{} is not the installer image: Apple's SharedSupport.dmg for {{name}} has {{gb}} GB",
                            file.display()
                        ))
                    );
                }
                if let Some(o) = versions::KNOWN.iter().find(|o| o.installer_bytes == bytes && o.build != v.build) {
                    bail!("{} is the installer image of {}, not of {}", file.display(), Version::of(o.build).label(), v.label());
                }
                std::fs::create_dir_all(c.sys.join("dl27"))?;
                let _ = std::fs::remove_file(c.dmg());
                std::os::unix::fs::symlink(&file, c.dmg())?;
                std::fs::write(c.sys.join("dl27/SharedSupport.dmg.ok"), b"")?;
            }
            "kdk" => {
                if let Some(k) = v.known.filter(|k| k.kdk == c.kit) {
                    if bytes != k.kdk_bytes || sha256_hex(&file)? != k.kdk_sha256 {
                        bail!(
                            "{} is not the Kernel Debug Kit {} as Apple published it (its size or checksum differs)",
                            file.display(),
                            c.kit
                        );
                    }
                }
                std::fs::create_dir_all(c.sys.join("kdk"))?;
                let _ = std::fs::remove_file(c.own_kdk());
                std::os::unix::fs::symlink(&file, c.own_kdk())?;
            }
            other => bail!("setup use takes installer=FILE and kdk=FILE, not \"{other}\""),
        }
    }
    Ok(())
}

// ---- set-up as a job of its own: started by the window, going on when the window is closed

/// Everything the job says, a line of JSON each (`Say`'s kinds), from its start.
pub fn events_file(v: &Version) -> PathBuf {
    v.system_dir().join("events.jsonl")
}

fn answer_file(v: &Version) -> PathBuf {
    v.system_dir().join("answer")
}

fn pid_file(v: &Version) -> PathBuf {
    v.system_dir().join("job.pid")
}

/// The version whose set-up is running now, if one is.
pub fn running_any() -> Option<Version> {
    versions::list().into_iter().find(running)
}

/// A set-up is running in the version's system folder (this program's, or another's): it holds the lock.
pub fn running(v: &Version) -> bool {
    let Ok(f) = std::fs::File::open(v.system_dir().join("setup.lock")) else { return false };
    matches!(f.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock))
}

/// The lock a set-up holds while it runs (`running`); None: another holds it.
pub fn hold(v: &Version) -> Result<Option<std::fs::File>> {
    std::fs::create_dir_all(v.system_dir())?;
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(v.system_dir().join("setup.lock"))?;
    Ok(lock.try_lock().is_ok().then_some(lock))
}

/// Starts `anthem setup run --job` detached from this program: it goes on when this program ends.
/// What it does is read from `events_file`; a licence is answered with `answer`.
pub fn start_job(v: &Version, kinds: &str, only: Option<&str>) -> Result<()> {
    if let Some(r) = running_any() {
        bail!("a set-up of {} is running already", r.label());
    }
    // (what would end the job at once is said to whoever starts it)
    let c = Ctx::new(v);
    enough_room(&c, &STEPS.iter().map(|s| s.id).filter(|id| only.map_or(!c.done(id), |o| o == *id)).collect::<Vec<_>>(), kinds)?;
    spawn_job(v, only, &[format!("kinds={kinds}")], None)
}

/// The job itself. `first`: a line for its standard input, which it reads before anything else.
pub(crate) fn spawn_job(v: &Version, only: Option<&str>, words: &[String], first: Option<&str>) -> Result<()> {
    std::fs::create_dir_all(v.system_dir())?;
    std::fs::write(events_file(v), b"")?;
    let _ = std::fs::remove_file(answer_file(v));
    let log = std::fs::File::create(v.system_dir().join("job.log"))?;
    let mut args = vec!["setup", "run"];
    args.extend(only);
    let macos = format!("macos={}", v.build);
    args.extend(["--job", &macos]);
    args.extend(words.iter().map(String::as_str));
    let mut cmd = crate::detach::command(&paths::cli(), &args, "anthem set-up");
    cmd.stdout(log.try_clone()?).stderr(log);
    match first {
        // (a pipe holds a line until it is read: this program may end before)
        Some(line) => {
            let (read, mut write) = std::io::pipe()?;
            cmd.stdin(read);
            std::io::Write::write_all(&mut write, format!("{line}\n").as_bytes())?;
        }
        None => {
            cmd.stdin(std::process::Stdio::null());
        }
    }
    crate::detach::spawn(&mut cmd).with_context(|| format!("starting {}", paths::cli().display()))?;
    Ok(())
}

/// What the job does at its start: a process group of its own, so that `stop_job` ends the step it
/// is running with it, and its number written down.
pub fn job_begins(v: &Version) -> Result<()> {
    unsafe { libc::setpgid(0, 0) };
    std::fs::create_dir_all(v.system_dir())?;
    std::fs::write(pid_file(v), std::process::id().to_string())?;
    Ok(())
}

/// The job's end: its number taken away.
pub fn job_ends(v: &Version) {
    let _ = std::fs::remove_file(pid_file(v));
}

/// Ends a running job and the step it is at. The step starts again from its beginning next time
/// (a download, and the recompiling, go on where they stopped).
pub fn stop_job(v: &Version) -> Result<()> {
    if !running(v) {
        return Ok(());
    }
    let pid: i32 = std::fs::read_to_string(pid_file(v))
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .ok_or_else(|| anyhow!("the running set-up was not started as a job: end it where it was started"))?;
    unsafe { libc::kill(-pid, libc::SIGTERM) };
    for _ in 0..50 {
        if !running(v) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    unsafe { libc::kill(-pid, libc::SIGKILL) };
    Ok(())
}

/// The user's answer to the licence the job is asking about (its "licence" event): yes, to the
/// text of this sha256, or no.
pub fn answer(v: &Version, sha256: &str, agree: bool) -> Result<()> {
    let new = v.system_dir().join("answer.new");
    std::fs::write(&new, if agree { format!("AGREE {sha256}\n") } else { "NO\n".to_string() })?;
    std::fs::rename(new, answer_file(v))?;
    Ok(())
}

/// The job's side of `answer`: waits for the user's word on this licence.
pub fn await_answer(v: &Version, l: &Licence) -> bool {
    loop {
        if let Ok(text) = std::fs::read_to_string(answer_file(v)) {
            let _ = std::fs::remove_file(answer_file(v));
            return text.trim() == format!("AGREE {}", l.sha256);
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}

/// The job's events from line `from` on: {"events": [...], "next": the line to ask from next
/// time, "running"}. The window asks this a few times a second.
pub fn events(v: &Version, from: usize) -> Value {
    let text = std::fs::read_to_string(events_file(v)).unwrap_or_default();
    // (a line still being written is left for next time)
    let whole = text.rfind('\n').map(|i| &text[..i + 1]).unwrap_or("");
    let lines: Vec<&str> = whole.lines().collect();
    let new: Vec<Value> = lines.iter().skip(from).filter_map(|l| serde_json::from_str(l).ok()).collect();
    json!({"events": new, "next": lines.len().max(from.min(lines.len())), "running": running(v)})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cranelift_where_the_checkout_has_it() {
        let d = std::env::temp_dir().join(format!("anthem-cl-{}", std::process::id()));
        let (aot, pipe) = (d.join("tools/m27/aot"), d.join(engine::PIPELINE));
        std::fs::create_dir_all(&aot).unwrap();
        std::fs::create_dir_all(&pipe).unwrap();
        std::fs::write(aot.join("Cargo.toml"), "[features]\n").unwrap();
        std::fs::write(pipe.join("config.sh"), ": \"${AOT_BACKEND:=cranelift}\"\n").unwrap();
        assert!(!has_cranelift(&d), "no feature");
        std::fs::write(aot.join("Cargo.toml"), "[features]\ncranelift = [\"dep:cranelift-codegen\"]\n").unwrap();
        assert!(has_cranelift(&d));
        std::fs::write(pipe.join("config.sh"), "WORK=x\n").unwrap();
        assert!(!has_cranelift(&d), "a pipeline that does not pass the backend");
        assert!(backends(&d.join("no-such-m27aot")).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn steps_are_there_once_and_licences_are_where_downloads_are() {
        for (i, s) in STEPS.iter().enumerate() {
            assert!(!STEPS[..i].iter().any(|o| o.id == s.id), "{} twice", s.id);
        }
        let with: Vec<&str> = STEPS.iter().filter(|s| s.licence.is_some()).map(|s| s.id).collect();
        assert_eq!(with, ["installer", "kdk", "sdk"]);
    }

    #[test]
    fn a_plan_of_an_empty_folder() {
        std::env::set_var("ANTHEM_WORK", std::env::temp_dir().join(format!("anthem-setup-{}", std::process::id())));
        let p = plan(&Version::of(versions::FIRST));
        assert_eq!(p["next"], "engine");
        assert_eq!(p["ready"], false);
        assert!(plan_text(&p).contains("Next: engine"));
    }
}
