//! The builds of macOS Anthem can set up and make sticks for, and where each one's things are.
//!
//! Anathema's loader patches one kernel at fixed addresses, so an Anathema checkout is for one build
//! of macOS: another build is another checkout, another Kernel Debug Kit, another system. `KNOWN` is
//! what Anthem knows of each; a checkout's own word (its pipeline's `builds.conf`) is believed over it.
//!
//! **A new release of macOS is one more entry in `KNOWN`**, after the ones that are there (the newest
//! is the last): everything else - set-up's texts, sizes and checks, the choices in the window, the
//! engine - is made from it.
//!
//! A build has two numbers. The *system's* (26C62) is the installer's, and what `sw_vers` says. The
//! *Kernel Debug Kit's* (26C60) is the kit the kernel and Apple's kernel extensions of the stick come
//! from: Apple does not publish a kit for every build, and then one with the same kernel is used.
//! Anthem names a version by the system's.
//!
//! Where things are: 26C5056a has the places there were before there was a choice (`<work>/engine`,
//! `<work>/system`, "engine" in work.json), so nothing of it moved. Every other build has a folder of
//! its own, `<work>/macos/<build>`, with the same two inside, and an entry in work.json's "engines".

use crate::{engine, paths, setup};
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The build there was before versions: its things are where they always were, and what does not say
/// its build (a checkout without builds.conf, an acceptance of a licence written down without one) is of it.
pub const FIRST: &str = "26C5056a";

/// What Anthem knows of a build.
#[derive(Debug)]
pub struct Known {
    /// "27.3"
    pub version: &'static str,
    /// the system's build
    pub build: &'static str,
    /// the Kernel Debug Kit's (a checkout's builds.conf is believed over it)
    pub kdk: &'static str,
    /// Apple's final release of that version, or one before it (a beta, a release candidate)
    pub released: bool,
    /// one plain sentence, for someone who has to choose
    pub about: &'static str,
    /// A machine of it was started to its desktop with Anthem. Only ever set from having seen that.
    pub tested: bool,
    /// the Anathema it is made with: a repository, and a branch, tag or commit of it
    pub repository: &'static str,
    pub revision: &'static str,
    /// What that Anathema cannot do of set-up yet, and what to do about it; "": it can do all of it
    pub unfinished: &'static str,
    /// SharedSupport.dmg's size in bytes; 0: not known
    pub installer_bytes: u64,
    /// the Kernel Debug Kit's image: its size and SHA-256
    pub kdk_bytes: u64,
    pub kdk_sha256: &'static str,
    /// LC_UUID of its x86-64 kernel: how a stick's build is told from the stick itself
    pub kernel_uuid: &'static str,
}

/// Oldest first.
pub const KNOWN: &[Known] = &[
    Known {
        version: "27.3",
        build: FIRST,
        kdk: FIRST,
        released: false,
        about: "The beta of 27.3 Anthem was made with.",
        tested: true,
        repository: "https://github.com/destinal/anathema",
        revision: "dev",
        unfinished: "",
        installer_bytes: 18_741_607_681,
        kdk_bytes: 1_258_924_518,
        kdk_sha256: "4eabf294cc8f69b881a9d8292b5fbf2ac28765bae48db9a2a9591b077f7d07c7",
        kernel_uuid: "25A80498-96C2-3F44-993F-060B5B3734D6",
    },
    Known {
        version: "27.3",
        build: "26C62",
        kdk: "26C60",
        released: true,
        about: "The final 27.3, as Apple released it on 14 December 2026.",
        // 2026-12-15, in QEMU: headless and desktop, both with upstream's branch below, its pull requests 124, 129
        // and 130 merged into it, and the adb daemon of destinal/anathema's dev
        tested: true,
        repository: "https://github.com/summythq/anathema",
        revision: "claude/final-273-4458f7",
        unfinished: "The Anathema branch made for it cannot do the last two steps of set-up yet: name a checkout that can.",
        installer_bytes: 18_021_366_445,
        kdk_bytes: 1_258_773_035,
        kdk_sha256: "9950f78107eaab7447598456045c3c0e0478398cd1c915c07d9d61444ea78126",
        kernel_uuid: "A1AA6C15-5137-356B-8795-9A135D3E8A0A",
    },
];

/// A build of macOS: one Anthem knows, or one only a checkout speaks of.
#[derive(Clone, Debug)]
pub struct Version {
    pub build: String,
    pub known: Option<&'static Known>,
}

impl PartialEq for Version {
    fn eq(&self, o: &Version) -> bool {
        self.build == o.build
    }
}

/// A build's number as Apple writes them (26C62, 26C5056a). Nothing else becomes a folder's name.
fn is_build(s: &str) -> bool {
    let digits = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let major = digits(s);
    let Some(rest) = s.get(major..).filter(|r| (1..=2).contains(&major) && r.starts_with(|c: char| c.is_ascii_uppercase())) else {
        return false;
    };
    let number = digits(&rest[1..]);
    let tail = &rest[1 + number..];
    (1..=5).contains(&number) && tail.len() <= 1 && tail.chars().all(|c| c.is_ascii_lowercase())
}

/// The builds a checkout's pipeline is for: (the system's, the Kernel Debug Kit's), from its builds.conf.
/// One without is from before there was a choice.
pub fn builds_of(checkout: &Path) -> (String, String) {
    let conf = std::fs::read_to_string(checkout.join(engine::PIPELINE).join("builds.conf")).unwrap_or_default();
    let word = |key: &str| {
        conf.lines()
            .filter_map(|l| l.trim().strip_prefix(key)?.strip_prefix('='))
            .map(|v| v.split_whitespace().next().unwrap_or("").trim_matches(['"', '\'']).to_string())
            .rfind(|v| is_build(v))
    };
    let system = word("M27_BUILD").unwrap_or_else(|| FIRST.to_string());
    let kdk = word("M27_KDK_BUILD").unwrap_or_else(|| system.clone());
    (system, kdk)
}

impl Version {
    pub fn of(build: &str) -> Version {
        Version { build: build.to_string(), known: KNOWN.iter().find(|k| k.build == build) }
    }

    /// The one a user names: by its build.
    pub fn named(word: &str) -> Result<Version> {
        let v = Version::of(word.trim());
        // (one that only a checkout speaks of is there once its checkout was named)
        if v.known.is_none() && !list().contains(&v) {
            bail!(
                "there is no macOS \"{word}\" here; there are: {} (anthem versions)",
                list().iter().map(|v| v.build.clone()).collect::<Vec<_>>().join(", ")
            );
        }
        Ok(v)
    }

    /// `word`, or the default where there is none.
    pub fn named_or_default(word: Option<&str>) -> Result<Version> {
        match word.map(str::trim).filter(|w| !w.is_empty()) {
            Some(w) => Version::named(w),
            None => Ok(default()),
        }
    }

    /// "macOS 27.3", "macOS 27.3 beta"
    pub fn name(&self) -> String {
        match self.known {
            Some(k) => format!("macOS {}{}", k.version, if k.released { "" } else { " beta" }),
            None => "macOS".into(),
        }
    }

    /// "macOS 27.3 beta (26C5056a)"
    pub fn label(&self) -> String {
        if self.build == crate::release::BUILD {
            return crate::release::label();
        }
        format!("{} ({})", self.name(), self.build)
    }

    pub fn tested(&self) -> bool {
        // (Anathema tests what it releases)
        self.build == crate::release::BUILD || self.known.is_some_and(|k| k.tested)
    }

    /// "tested", or what it is when it is not.
    pub fn state(&self) -> &'static str {
        if self.tested() {
            "tested"
        } else {
            "not booted yet"
        }
    }

    /// The folder with its `engine` and `system`.
    pub fn home(&self) -> PathBuf {
        if self.build == crate::release::BUILD {
            paths::work().join("release")
        } else if self.build == FIRST {
            paths::work()
        } else {
            paths::work().join("macos").join(&self.build)
        }
    }

    pub fn engine_home(&self) -> PathBuf {
        self.home().join("engine")
    }

    pub fn system_dir(&self) -> PathBuf {
        self.home().join("system")
    }

    /// The Kernel Debug Kit's build: as its checkout says, else as Anthem knows.
    pub fn kdk(&self) -> String {
        let engine = engine::load(self).filter(|e| e.checkout.join(engine::PIPELINE).is_dir());
        if let Some((system, kdk)) = engine.map(|e| builds_of(&e.checkout)) {
            if system == self.build {
                return kdk;
            }
        }
        self.known.map(|k| k.kdk.to_string()).unwrap_or_else(|| self.build.clone())
    }

    /// Something of it is here: an engine is named for it, or set-up has begun.
    pub fn begun(&self) -> bool {
        engine::load(self).is_some() || self.system_dir().join("done").is_dir()
    }

    /// `text` with what is this version's in it: {version}, {build}, {name}, {kdk}, {gb} (the installer's size).
    pub fn fill(&self, text: &str) -> String {
        let gb = self.known.map(|k| k.installer_bytes).filter(|b| *b > 0).unwrap_or(18_000_000_000) as f64 / 1e9;
        text.replace("{version}", self.known.map(|k| k.version).unwrap_or("27"))
            .replace("{name}", &self.name())
            .replace("{build}", &self.build)
            .replace("{kdk}", &self.kdk())
            .replace("{gb}", &format!("{gb:.1}"))
    }

    pub fn json(&self) -> Value {
        let systems = setup::systems(self);
        json!({
            "build": self.build, "name": self.name(), "label": self.label(), "kdk": self.kdk(),
            "about": if self.build == crate::release::BUILD { crate::release::ABOUT } else { self.known.map(|k| k.about).unwrap_or("A build Anthem knows nothing of but what its Anathema says.") },
            "version": self.known.map(|k| k.version), "installer_gb": self.fill("{gb}"),
            "released": self.build == crate::release::BUILD || self.known.is_some_and(|k| k.released), "tested": self.tested(), "state": self.state(),
            "repository": self.known.map(|k| k.repository), "revision": self.known.map(|k| k.revision),
            // (not where a checkout is named that can do it all)
            "unfinished": self.known.map(|k| k.unfinished).filter(|u| !u.is_empty() && !engine::load(self).is_some_and(|e| setup::can_all(&e.checkout))),
            "begun": self.begun(), "ready": systems.as_array().is_some_and(|s| !s.is_empty()), "systems": systems,
            "running": setup::running(self), "folder": self.home(),
        })
    }
}

/// Every version there is: those Anthem knows, oldest first, then those only a checkout named here speaks of.
pub fn list() -> Vec<Version> {
    let mut out: Vec<Version> = KNOWN.iter().map(|k| Version::of(k.build)).collect();
    for build in engine::builds_named() {
        if is_build(&build) && !out.iter().any(|v| v.build == build) {
            out.push(Version::of(&build));
        }
    }
    out.push(crate::release::version());
    out
}

/// Pairs of a disk and a stick of different builds that were started: (the disk's, the stick's).
const PAIRS_SEEN: &[(&str, &str)] = &[("26C5056a", "26C62"), ("26C62", "26C5056a")];

/// Makes a version the one that is meant where none is named, from now on (work.json's "macos").
pub fn set_default(word: &str) -> Result<Version> {
    let v = Version::named(word)?;
    let mut w = engine::work_json();
    w["macos"] = json!(v.build);
    std::fs::create_dir_all(paths::work())?;
    std::fs::write(paths::work_file(), crate::jsonfmt::to_string(&w))?;
    Ok(v)
}

/// The one that is meant where none is named: the one the user said (`set_default`), else the oldest with a
/// system here - a version set up later changes nothing for who used the one before -, else the oldest that is
/// begun, else the one Anathema's installer makes (release.rs).
pub fn default() -> Version {
    let all = list();
    let said = engine::work_json()["macos"].as_str().map(Version::of).filter(|v| all.contains(v));
    let system = || all.iter().find(|v| setup::systems(v).as_array().is_some_and(|s| !s.is_empty())).cloned();
    let begun = || all.iter().find(|v| v.begun()).cloned();
    said.or_else(system).or_else(begun).unwrap_or_else(crate::release::version)
}

/// The versions for a program: [{"build", "name", "label", "kdk", "about", "state", ..., "default"}].
pub fn describe() -> Value {
    let d = default();
    json!(list()
        .iter()
        .map(|v| {
            let mut j = v.json();
            j["default"] = json!(*v == d);
            j
        })
        .collect::<Vec<_>>())
}

/// What may go wrong with a stick of one build on a disk of another, for whoever is about to build or start it.
pub fn mismatch(disk: &str, stick: &str) -> String {
    format!(
        "The stick is of {}, the system on the disk of {}: the kernel and its extensions come from one build, everything \
         else from the other, a pair Apple does not ship. {} It is good for trying a stick; what goes wrong may come of the \
         pair, and says little about either build. macos=disk takes the stick back to the disk's build.",
        Version::of(stick).label(),
        Version::of(disk).label(),
        if PAIRS_SEEN.contains(&(disk, stick)) {
            "This one was seen starting to the desktop, in one try of a few minutes; nothing more is known of it."
        } else {
            "This one was never tried: it may stop while it starts, or start with parts that fail."
        }
    )
}

/// ProductBuildVersion in a SystemVersion.plist.
fn build_in(plist: &Path) -> Option<String> {
    let text = std::fs::read_to_string(plist).ok()?;
    let after = &text[text.find("<key>ProductBuildVersion</key>")?..];
    let build = after.split_once("<string>")?.1.split_once("</string>")?.0.trim().to_string();
    is_build(&build).then_some(build)
}

/// The build of the system on a disk image, from what made it: set-up's folders, or the folders an
/// Anathema build leaves beside its images (<its work>/deb/<image>, with the system as a folder in tree273
/// or root27). None: nothing says it. The image itself is not read.
pub fn of_disk_image(image: &Path) -> Option<String> {
    let image = std::fs::canonicalize(image).unwrap_or_else(|_| image.to_path_buf());
    for v in list().iter().rev() {
        let sys = v.system_dir();
        if image.starts_with(std::fs::canonicalize(&sys).unwrap_or(sys)) {
            return Some(v.build.clone());
        }
    }
    let work = image.parent()?.parent()?;
    let seen: Vec<String> = ["tree273", "root27"]
        .iter()
        .filter_map(|t| build_in(&work.join(t).join("System/Library/CoreServices/SystemVersion.plist")))
        .collect();
    seen.first().filter(|f| seen.iter().all(|s| s == *f)).cloned()
}

/// What a machine is made of, by build.
pub struct Macos {
    /// the system on its disk; None: not known
    pub disk: Option<String>,
    /// ... and how that is known
    pub disk_by: &'static str,
    /// its stick; None: not known
    pub stick: Option<String>,
    /// the build its stick is to be made from (its setting `macos`)
    pub wanted: String,
}

/// What the guest said of itself the last time it ran: {"build", "at"}. A file of its own, so that the run
/// that writes it never gets in the way of a change to machine.json.
const SAID: &str = "macos.json";

/// The machine's guest runs this build (guest.rs asks it at each start).
pub(crate) fn guest_said(machine: &Path, build: &str) {
    if is_build(build) {
        let _ = std::fs::write(machine.join(SAID), json!({"build": build, "at": crate::machine::now()}).to_string());
    }
}

impl Macos {
    /// `thorough`: the stick's kernel is looked at (a few hundredths of a second), not only what is written down.
    pub(crate) fn of(m: &crate::machine::Machine, thorough: bool) -> Macos {
        let word = |v: &Value| v.as_str().filter(|b| is_build(b)).map(str::to_string);
        let said = std::fs::read(m.dir.join(SAID)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        let (disk, disk_by) = if let Some(b) = said.and_then(|v| word(&v["build"])) {
            (Some(b), "the guest said so when it last ran")
        } else if let Some(b) = word(&m.meta["disk"]["macos"]) {
            (Some(b), "the image it was made from")
        } else if let Some(b) = m.meta["disk"]["base"].as_str().and_then(|b| of_disk_image(Path::new(b))) {
            (Some(b), "the image it was made from")
        } else {
            (None, "not known until it has run once with adb=on")
        };
        let about = &m.meta["stick"];
        let stick = thorough
            .then(|| of_stick(&m.stick()))
            .flatten()
            .or_else(|| word(&about["macos"]))
            // (one Anthem built or set-up made before there were versions)
            .or_else(|| about.is_object().then(|| FIRST.to_string()));
        let wanted = match crate::settings::text(m.settings(), "macos").as_str() {
            "disk" => disk.clone().or_else(|| stick.clone()).unwrap_or_else(|| default().build),
            b => b.to_string(),
        };
        Macos { disk, disk_by, stick, wanted }
    }

    /// What to say before a stick is built: it will not be of the disk's build.
    pub fn note_before_build(&self) -> Option<String> {
        self.disk.as_ref().filter(|d| **d != self.wanted).map(|d| mismatch(d, &self.wanted))
    }

    /// What to say of the stick there is, before the machine starts.
    pub fn note_before_start(&self, id: &str) -> Option<String> {
        let stick = self.stick.as_ref()?;
        if *stick != self.wanted {
            return Some(format!(
                "The stick is of {}, and the machine's is to be of {}: anthem stick {id} build makes it.",
                Version::of(stick).label(),
                Version::of(&self.wanted).label()
            ));
        }
        self.disk.as_ref().filter(|d| *d != stick).map(|d| mismatch(d, stick))
    }

    pub fn json(&self) -> Value {
        json!({
            "disk": self.disk, "disk_by": self.disk_by, "stick": self.stick, "stick_wanted": self.wanted,
            "name": self.disk.as_ref().map(|b| Version::of(b).name()), "label": self.disk.as_ref().map(|b| Version::of(b).label()),
            "stick_label": self.stick.as_ref().map(|b| Version::of(b).label()),
            "match": match (&self.disk, &self.stick) { (Some(d), Some(s)) => json!(d == s), _ => Value::Null },
            "note": self.note_before_build(),
        })
    }
}

/// LC_UUID of a 64-bit Mach-O, from its first bytes.
fn macho_uuid(head: &[u8]) -> Option<String> {
    let word = |at: usize| head.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    (word(0)? == 0xfeed_facf).then_some(())?;
    let mut at = 32;
    for _ in 0..word(16)? {
        let (cmd, size) = (word(at)?, word(at + 4)? as usize);
        if cmd == 0x1b {
            let h: String = head.get(at + 8..at + 24)?.iter().map(|b| format!("{b:02X}")).collect();
            return Some(format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]));
        }
        at += size.max(8);
    }
    None
}

/// The build a stick was made for, read from the kernel on it. None: a kernel Anthem does not know (or
/// mtools is not installed).
pub fn of_stick(stick: &Path) -> Option<String> {
    use std::io::Read;
    let mut child = std::process::Command::new(engine::tool("mtype")?)
        .env("MTOOLS_SKIP_CHECK", "1")
        .arg("-i")
        .arg(stick)
        .arg("::/anathema/xkernel")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    // (the load commands are at the kernel's start: the rest of its 21 MB is not read)
    let mut head = Vec::new();
    let _ = child.stdout.take()?.take(64 * 1024).read_to_end(&mut head);
    let _ = child.kill();
    let _ = child.wait();
    let uuid = macho_uuid(&head)?;
    KNOWN.iter().find(|k| k.kernel_uuid == uuid).map(|k| k.build.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_is_whole() {
        for (i, k) in KNOWN.iter().enumerate() {
            assert!(is_build(k.build) && is_build(k.kdk), "{k:?}");
            assert!(!KNOWN[..i].iter().any(|o| o.build == k.build || o.kernel_uuid == k.kernel_uuid), "{} twice", k.build);
            assert!(k.repository.starts_with("https://") && !k.revision.is_empty() && k.about.ends_with('.'), "{k:?}");
            assert_eq!(k.kernel_uuid.len(), 36, "{k:?}");
        }
        assert!(KNOWN.iter().any(|k| k.build == FIRST));
    }

    #[test]
    fn what_is_a_build() {
        for b in ["26C62", "26C5056a", "25G342", "26B8132"] {
            assert!(is_build(b), "{b}");
        }
        for b in ["", "26", "C62", "26C", "../26C62", "26C62/..", "26c62", "26C62ab", "26C5056A"] {
            assert!(!is_build(b), "{b}");
        }
    }

    #[test]
    fn a_checkouts_own_word() {
        let d = std::env::temp_dir().join(format!("anthem-builds-{}", std::process::id()));
        let p = d.join(engine::PIPELINE);
        std::fs::create_dir_all(&p).unwrap();
        assert_eq!(builds_of(&d), ("26C5056a".into(), "26C5056a".into()));
        std::fs::write(p.join("builds.conf"), "# M27_BUILD=26A1\nM27_BUILD=26C62\nM27_KDK_BUILD=26C60\n").unwrap();
        assert_eq!(builds_of(&d), ("26C62".into(), "26C60".into()));
        std::fs::write(p.join("builds.conf"), "M27_BUILD=\"26D77\"  # next\n").unwrap();
        assert_eq!(builds_of(&d), ("26D77".into(), "26D77".into()));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_kernels_uuid() {
        let mut h = vec![0u8; 32];
        h[..4].copy_from_slice(&0xfeed_facfu32.to_le_bytes());
        h[16..20].copy_from_slice(&2u32.to_le_bytes());
        for (cmd, body) in [(0x19u32, vec![0u8; 16]), (0x1b, (1..=16).collect())] {
            h.extend(cmd.to_le_bytes());
            h.extend((8 + body.len() as u32).to_le_bytes());
            h.extend(body);
        }
        assert_eq!(macho_uuid(&h).as_deref(), Some("01020304-0506-0708-090A-0B0C0D0E0F10"));
        assert_eq!(macho_uuid(b"not a kernel"), None);
        assert_eq!(macho_uuid(&h[..40]), None);
    }

    #[test]
    fn a_disk_beside_the_system_it_was_made_from() {
        let w = std::env::temp_dir().join(format!("anthem-beside-{}", std::process::id()));
        let plist = w.join("tree273/System/Library/CoreServices");
        std::fs::create_dir_all(&plist).unwrap();
        std::fs::create_dir_all(w.join("deb")).unwrap();
        std::fs::write(w.join("deb/x.target.qcow2"), b"").unwrap();
        assert_eq!(of_disk_image(&w.join("deb/x.target.qcow2")), None);
        std::fs::write(
            plist.join("SystemVersion.plist"),
            "<key>BuildID</key><string>E</string><key>ProductBuildVersion</key>\n\t<string>26C62</string>",
        )
        .unwrap();
        assert_eq!(of_disk_image(&w.join("deb/x.target.qcow2")).as_deref(), Some("26C62"));
        let _ = std::fs::remove_dir_all(&w);
    }
}
