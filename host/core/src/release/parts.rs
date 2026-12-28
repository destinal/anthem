//! Anathema's own parts, built on this computer instead of taken from the release: the translator and its runtime, the
//! engine, the loader, the drivers and the graphics, with Anathema's own build scripts, from a copy of its source text
//! that Anthem makes for itself. What comes out is an engine folder like the released one, and the steps after it are the same.
//! Only Anathema.app stays the released one: it can be built on a Mac alone.
//!
//!   <work>/release/parts.json          the choice, and the checkout the user named
//!   <work>/release/source/anathema     our own copy: what the user named is only read
//!   <work>/release/source/work         downloads and builds, gone once the system disk is made

use super::{done, engine, home, jobs, note, state, sys};
use crate::setup::{self, Licence, Say};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

const REPOSITORY: &str = "https://github.com/summythq/anathema";
const DRIVERS: &str = "tools/m27/kext";
/// Space the copy, the downloads and the builds take while they are there: 26 GB measured in Anathema's own build.
pub const NEEDS_GB: u64 = 30;

/// What the build scripts call (tools/release/parts.sh has the same list), so that a missing one is said before anything
/// starts and not after an hour.
const PROGRAMS: &[&str] = &[
    "clang", "clang++", "ld64.lld", "llvm-ar", "llvm-ranlib", "llvm-strip", "llvm-objdump", "llvm-install-name-tool", "llvm-config", "meson", "ninja",
    "cmake", "pkg-config", "glslc", "glslangValidator", "python3", "rustup", "cargo", "curl", "git", "tar", "xz", "bwrap", "sha256sum",
];
const MODULES: &[&str] = &["mako", "yaml", "packaging"];
/// The Metal layer's build wants the computer's LLVM to be of the version it builds itself (virtio3d/build-vulkan.sh).
const LLVM: &str = "23.1.";

fn file() -> PathBuf {
    home().join("parts.json")
}

fn choice() -> Value {
    std::fs::read(file()).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_else(|| json!({}))
}

/// The parts are to be built here.
pub fn building() -> bool {
    choice()["build"] == true
}

/// The checkout the user named.
pub fn checkout() -> Option<PathBuf> {
    choice()["checkout"].as_str().map(PathBuf::from)
}

/// The macOS SDK the user named.
pub fn sdk() -> Option<PathBuf> {
    choice()["sdk"].as_str().map(PathBuf::from)
}

/// Released parts, or built here from `checkout` (None: Anathema's repository), with Apple's headers from `sdk` (None: fetched).
pub fn choose(build: bool, checkout: Option<&Path>, sdk: Option<&Path>) -> Result<()> {
    let whole = |p: &Path| std::fs::canonicalize(p).with_context(|| format!("there is no folder {}", p.display()));
    let checkout = checkout.map(whole).transpose()?;
    if let Some(c) = &checkout {
        ensure!(c.join("tools/release/parts.sh").is_file(), "{} is not a copy of Anathema's source text that its parts can be built from (it has no tools/release/parts.sh)", c.display());
        git(c, &["rev-parse", "HEAD"])?;
    }
    let sdk = sdk.map(whole).transpose()?;
    if let Some(s) = &sdk {
        ensure!(s.join("usr/lib/libSystem.tbd").is_file(), "{} is not the whole macOS SDK (it has no usr/lib/libSystem.tbd)", s.display());
    }
    let new = if build { json!({"build": true, "checkout": checkout, "sdk": sdk}) } else { json!({}) };
    if new != choice() {
        ensure!(!setup::running(&super::version()), "a set-up is running: stop it first, then choose");
        std::fs::create_dir_all(home())?;
        std::fs::write(file(), crate::jsonfmt::to_string(&new))?;
    }
    Ok(())
}

/// The programs the build needs and this computer lacks, by the names they are started with.
pub fn missing() -> Vec<String> {
    let there = |p: &&str| std::env::var_os("PATH").is_some_and(|v| std::env::split_paths(&v).any(|d| d.join(p).is_file()));
    let mut out: Vec<String> = PROGRAMS.iter().filter(|p| !there(p)).map(|p| p.to_string()).collect();
    if there(&"python3") {
        let has = |m: &str| Command::new("python3").args(["-c", &format!("import {m}")]).current_dir("/").output().is_ok_and(|o| o.status.success());
        out.extend(MODULES.iter().filter(|m| !has(m)).map(|m| format!("python3 module {m}")));
    }
    if there(&"llvm-config") {
        let v = Command::new("llvm-config").arg("--version").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        if !v.starts_with(LLVM) {
            out.push(format!("LLVM {} (here is {v})", LLVM.trim_end_matches('.')));
        }
    }
    out
}

pub fn check() -> Result<()> {
    let m = missing();
    ensure!(m.is_empty(), "Building Anathema's parts needs programs that this computer doesn't have yet: {}. Install them with your system's package manager, or use the released parts", m.join(", "));
    Ok(())
}

fn git(at: &Path, args: &[&str]) -> Result<String> {
    // (optional locks: "status" would otherwise write to the index of a checkout that is only to be read)
    let o = Command::new("git").arg("--no-optional-locks").arg("-C").arg(at).args(args).output().context("starting git")?;
    ensure!(o.status.success(), "{}: {}", at.display(), String::from_utf8_lossy(&o.stderr).trim());
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// What the parts were built from, for people: "615a3daa2 of /home/me/anathema".
pub fn from() -> String {
    checkout().map(|c| c.display().to_string()).unwrap_or_else(|| REPOSITORY.trim_start_matches("https://").into())
}

struct Build<'a> {
    log: &'a Path,
    say: Say<'a>,
    named: Option<PathBuf>,
    src: PathBuf,
    work: PathBuf,
}

impl Build<'_> {
    fn line(&self, t: &str) {
        (self.say)(&json!({"kind": "line", "id": "parts", "text": t}));
    }

    /// Every line of the builds goes to the log; the last one is shown in passing.
    fn run(&self, cmd: &mut Command) -> Result<()> {
        crate::engine::run_watched(cmd, self.log, &|text, _| {
            (self.say)(&json!({"kind": "status", "id": "parts", "text": text.chars().take(160).collect::<String>()}));
        })
    }

    /// A program of the build: at the lowest priority, with nothing written outside our folders.
    fn cmd(&self, program: &str) -> Command {
        let mut c = Command::new("nice");
        c.args(["-n", "19", program]).current_dir(&self.src);
        c.env("WORK", &self.work).env("TMPDIR", self.work.join("tmp")).env("CARGO_TARGET_DIR", self.work.join("target"));
        c.env("JOBS", jobs().to_string()).env("CARGO_BUILD_JOBS", jobs().to_string());
        c.env("KEXTLD", self.work.join("target/release/anathema-kextld")).env("SDK", self.sdk());
        // a computer somebody works at may miss the speed limits of a driver's test: that only warns here
        c.env("NVC_SPEED", "warn");
        c
    }

    fn sdk(&self) -> PathBuf {
        choice()["sdk"].as_str().map(PathBuf::from).unwrap_or_else(|| self.work.join("sdk/MacOSX.sdk"))
    }

    /// Our own copy of the source text, at the commit the user's checkout is at (or the newest of the repository).
    fn copy(&self) -> Result<String> {
        let named = &self.named;
        let (from, commit) = match named {
            Some(c) => (c.display().to_string(), git(c, &["rev-parse", "HEAD"])?),
            None => {
                let o = Command::new("git").args(["ls-remote", REPOSITORY, "HEAD"]).output().context("starting git")?;
                let t = String::from_utf8_lossy(&o.stdout).split_whitespace().next().unwrap_or("").to_string();
                ensure!(o.status.success() && t.len() == 40, "Anathema's repository can't be reached: is this computer connected to the internet?");
                (REPOSITORY.to_string(), t)
            }
        };
        if let Some(c) = named {
            let n = git(c, &["status", "--porcelain", "--untracked-files=no", "--ignore-submodules=none"])?.lines().count();
            if n > 0 {
                self.line(&format!("{n} changed files in {from} are not committed: they are left out, only what is committed is built"));
            }
        }
        if git(&self.src, &["rev-parse", "HEAD"]).is_ok_and(|h| h == commit) && self.src.join(DRIVERS).join("build-all.sh").is_file() {
            return Ok(commit);
        }
        if self.src.exists() {
            std::fs::remove_dir_all(&self.src)?;
        }
        self.line(&format!("Copying Anathema's source text {} from {from}", &commit[..9]));
        // (no hard links: the copy shares no file with the checkout)
        self.run(Command::new("git").args(["clone", "--no-hardlinks", "--no-checkout", &from]).arg(&self.src))?;
        self.run(Command::new("git").arg("-C").arg(&self.src).args(["-c", "advice.detachedHead=false", "checkout", "--detach", &commit]))?;
        let drivers = git(&self.src, &["rev-parse", &format!("HEAD:{DRIVERS}")])?;
        if let Some(c) = named {
            // the drivers out of the checkout too, where it has them; else from the address it names for them
            let own = c.join(DRIVERS);
            let has = own.join(".git").exists() && git(&own, &["cat-file", "-e", &format!("{drivers}^{{commit}}")]).is_ok();
            let url = if has { Some(own.display().to_string()) } else { git(c, &["config", &format!("submodule.{DRIVERS}.url")]).ok() };
            if let Some(u) = url {
                git(&self.src, &["config", &format!("submodule.{DRIVERS}.url"), &u])?;
            }
        }
        self.run(Command::new("git").arg("-C").arg(&self.src).args(["-c", "protocol.file.allow=always", "submodule", "update", "--init"]))?;
        Ok(commit)
    }
}

/// Everything there is to agree to, asked before the long part begins.
fn headers(b: &Build, ask: &dyn Fn(&Licence) -> bool) -> Result<()> {
    if b.sdk().join("usr/lib/libSystem.tbd").is_file() {
        return Ok(());
    }
    ensure!(choice()["sdk"].is_null(), "{} is gone", b.sdk().display());
    let dest = b.work.join("sdk");
    let tool = b.src.join(DRIVERS).join("fetch_kernel_headers.py");
    let fetch = |more: &[&str]| {
        let mut c = Command::new("python3");
        c.arg("-I").arg(&tool).arg("--dest").arg(&dest).args(more);
        c
    };
    let o = fetch(&["--license-only"]).output()?;
    ensure!(o.status.success(), "Apple's SDK licence could not be fetched: {}", String::from_utf8_lossy(&o.stderr).trim().lines().last().unwrap_or(""));
    let file = PathBuf::from(String::from_utf8_lossy(&o.stdout).trim().lines().last().unwrap_or(""));
    let l = Licence { what: "Apple's licence for the macOS SDK".into(), text: std::fs::read_to_string(&file)?, sha256: super::sha256(&file)?, file };
    setup::agree(&super::version(), "parts", &l, b.say, ask)?;
    b.line("Downloading Apple's headers (1 GB)");
    b.run(&mut fetch(&["--full", "--accept-license"]))
}

pub(super) fn build(log: &Path, say: Say, ask: &dyn Fn(&Licence) -> bool) -> Result<()> {
    check()?;
    let root = home().join("source");
    let b = Build { log, say, named: checkout(), src: root.join("anathema"), work: root.join("work") };
    std::fs::create_dir_all(b.work.join("tmp"))?;
    let commit = b.copy()?;
    if !done("fetch") {
        super::apple_licence(&sys().join("fetch.log"), say, ask)?;
    }
    headers(&b, ask)?;
    let released = state()["version"].as_str().context("the installer is not here yet")?.to_string();
    let name = format!("{released}+{}", &commit[..12]);

    b.line("Building the engine, the loader and the translator");
    b.run(b.cmd("cargo").args(["build", "--locked", "--release", "-p", "anathema-kc", "-p", "anathema-core"]))?;
    b.run(b.cmd("sh").args(["tools/build-loader.sh", "--locked"]))?;
    let mut aot = b.cmd("cargo");
    aot.args(["build", "--locked", "--release", "--features", "cranelift", "--manifest-path", "tools/m27/aot/Cargo.toml"]);
    b.run(aot.env("CARGO_TARGET_DIR", b.work.join("target-aot")))?;

    b.line("Building the translator's runtime");
    let libcxx = b.work.join("libcxx");
    if !libcxx.join("v1/__config_site").is_file() {
        if libcxx.exists() {
            std::fs::remove_dir_all(&libcxx)?;
        }
        b.run(b.cmd("bash").arg("tools/m27/aot/rt/sdkfree/fetch-libcxx.sh").arg(&libcxx))?;
    }
    // (its script checks the objects and pins them; the engine refuses a runtime that is not pinned)
    let rt = b.work.join("rt");
    if rt.exists() {
        std::fs::remove_dir_all(&rt)?;
    }
    b.run(b.cmd("bash").arg("tools/m27/rt-manifest.sh").arg(&rt).env("M27AOT_LIBCXX_INC", libcxx.join("v1")).env("CARGO_TARGET_DIR", b.work.join("target-rt")))?;

    // built whole or not at all; a finished set of this very commit is used again
    let parts = b.work.join("parts");
    if std::fs::read_to_string(parts.join("commit")).unwrap_or_default().trim() != commit {
        if parts.exists() {
            std::fs::remove_dir_all(&parts)?;
        }
        b.line("Building the drivers and the graphics (this is the longest part)");
        b.run(b.cmd("bash").arg("tools/release/parts.sh").arg(&parts))?;
    }

    let new = home().join("engine").join(format!("{name}.new"));
    if new.exists() {
        std::fs::remove_dir_all(&new)?;
    }
    std::fs::create_dir_all(new.join("assets"))?;
    let put = |from: &Path, to: &str| -> Result<()> {
        let o = Command::new("cp").args(["-a", "--"]).arg(from).arg(new.join(to)).output()?;
        ensure!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr).trim());
        Ok(())
    };
    for e in std::fs::read_dir(parts.join("assets"))? {
        put(&e?.path(), "assets/")?;
    }
    put(&engine(&released).join("assets/Anathema.app"), "assets/")?;
    put(&engine(&released).join("LICENSES"), "LICENSES")?;
    put(&b.src.join("THIRD_PARTY_CRATES.txt"), "LICENSES/")?;
    put(&b.work.join("target/x86_64-unknown-uefi/release/anathema-xboot.efi"), "assets/BOOTX64.EFI")?;
    put(&b.work.join("target-aot/release/m27aot"), "assets/m27aot")?;
    put(&rt, "assets/rt")?;
    put(&b.work.join("target/release/anathema-core"), "anathema-core")?;
    let options = super::options(&new)?;
    b.run(Command::new(new.join("anathema-core")).args(["assets", "--assets"]).arg(new.join("assets"))).context("the parts are not complete")?;
    let place = engine(&name);
    if place.exists() {
        std::fs::remove_dir_all(&place)?;
    }
    std::fs::rename(&new, &place)?;
    b.line(&format!("Built here from Anathema {}; only Anathema.app is the released one (building it takes a Mac)", &commit[..9]));
    note("built", json!({"engine": name, "options": options, "choice": choice()}))
}

/// The engine built here, once it is whole and of today's choice.
pub(super) fn built() -> Option<String> {
    let b = state()["built"].clone();
    let name = b["engine"].as_str()?;
    (b["choice"] == choice() && engine(name).join("anathema-core").is_file()).then(|| name.to_string())
}

/// The copy, the downloads and the builds: not needed once the disk is made.
pub(super) fn tidy() {
    let _ = std::fs::remove_dir_all(home().join("source"));
}

/// The words of a command line or of the window: parts=released|build, checkout=DIR, sdk=DIR.
pub fn choose_words(parts: Option<&str>, checkout: Option<&str>, sdk: Option<&str>) -> Result<()> {
    let path = |p: Option<&str>| p.filter(|p| !p.is_empty()).map(PathBuf::from);
    match parts {
        None if checkout.is_none() && sdk.is_none() => Ok(()),
        Some("released") if checkout.is_none() && sdk.is_none() => choose(false, None, None),
        None | Some("build") => choose(true, path(checkout).as_deref(), path(sdk).as_deref()),
        Some("released") => bail!("checkout= and sdk= belong to parts=build"),
        Some(o) => bail!("parts=released or parts=build, not \"{o}\""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(dir: &Path, args: &[&str]) {
        let me = ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "protocol.file.allow=always"];
        let o = Command::new("git").arg("-C").arg(dir).args(me).args(args).output().unwrap();
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
    }

    /// The user's checkout, drivers included, is copied as it is committed: what was changed since is said and left
    /// out, and not a byte of the checkout changes, its index neither.
    #[test]
    fn a_named_checkout_is_only_read() {
        let d = std::env::temp_dir().join(format!("anthem-parts-{}", std::process::id()));
        let (drivers, mine) = (d.join("drivers"), d.join("mine"));
        for r in [&drivers, &mine] {
            std::fs::create_dir_all(r).unwrap();
            at(r, &["init", "-q"]);
        }
        std::fs::write(drivers.join("build-all.sh"), "one\n").unwrap();
        at(&drivers, &["add", "."]);
        at(&drivers, &["commit", "-qm", "one"]);
        std::fs::write(mine.join("text"), "committed\n").unwrap();
        std::fs::write(mine.join("same"), "same\n").unwrap();
        at(&mine, &["submodule", "--quiet", "add", drivers.to_str().unwrap(), DRIVERS]);
        at(&mine, &["add", "."]);
        at(&mine, &["commit", "-qm", "one"]);
        std::fs::write(mine.join("text"), "not committed\n").unwrap();
        // (the same bytes with another time: a plain "git status" writes the index anew for this)
        let earlier = std::time::SystemTime::now() - std::time::Duration::from_secs(1000);
        for f in [mine.join("same"), mine.join(DRIVERS).join("build-all.sh")] {
            std::fs::File::options().write(true).open(f).unwrap().set_modified(earlier).unwrap();
        }
        let index = |f: &str| std::fs::read(mine.join(".git").join(f)).unwrap();
        let before = (index("index"), index(&format!("modules/{DRIVERS}/index")), index("config"));

        let said = std::cell::RefCell::new(Vec::new());
        let say = |v: &Value| said.borrow_mut().push(v["text"].as_str().unwrap_or("").to_string());
        let b = Build { log: &d.join("log"), say: &say, named: Some(mine.clone()), src: d.join("copy"), work: d.join("work") };
        let commit = b.copy().unwrap();
        assert_eq!(commit, git(&mine, &["rev-parse", "HEAD"]).unwrap());
        assert_eq!(std::fs::read_to_string(b.src.join("text")).unwrap(), "committed\n");
        assert_eq!(std::fs::read_to_string(b.src.join(DRIVERS).join("build-all.sh")).unwrap(), "one\n");
        assert!(said.borrow().iter().any(|t| t.starts_with("1 changed files")), "{:?}", said.borrow());
        assert_eq!(std::fs::read_to_string(mine.join("text")).unwrap(), "not committed\n");
        assert!(before == (index("index"), index(&format!("modules/{DRIVERS}/index")), index("config")), "the checkout was written to");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn words_that_are_no_choice() {
        for (parts, checkout) in [(Some("released"), Some("/")), (Some("mine"), None), (Some("build"), Some("/no/such/folder")), (None, Some("/"))] {
            assert!(choose_words(parts, checkout, None).is_err(), "{parts:?} {checkout:?}");
        }
    }
}
