//! Anathema's own parts, built on this computer instead of taken from the release: the translator and its runtime, the
//! engine, the loader, the drivers and the graphics, with Anathema's own build scripts, from a copy of its source text
//! that Anthem makes for itself. What comes out is an engine folder like the released one, and the steps after it are the same.
//! Only Anathema.app stays the released one: it can be built on a Mac alone.
//!
//!   <work>/release/parts.json          the choice, and the checkout the user named
//!   <work>/release/source.json         another address or commit to take the source text from ("source=" and so on)
//!   <work>/release/source/anathema     our own copy: what the user named is only read
//!   <work>/release/source/work         downloads and builds, gone once the system disk is made

use super::{channel, done, engine, home, jobs, note, revoked, state, sys};
use crate::setup::{self, Licence, Say};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Builds everything that runs in macOS' kernel, and the graphics.
const SCRIPT: &str = "tools/release/parts.sh";
/// The source text that is built where nobody names another: one commit of the branch Anathema 0.2.0 is developed in, the one
/// this Anthem was tried with. (Anathema's own repository doesn't have it; this copy of it does.)
const REPOSITORY: &str = "https://github.com/destinal/anathema";
const COMMIT: &str = "e58b6b412aaacc73efeef03e509a400cd8c67573";
const DRIVERS_REPOSITORY: &str = "https://github.com/destinal/anathema-drivers";
/// The drivers' commit that goes with it: the one COMMIT names, from the fork (the address COMMIT names is Anathema's own,
/// which may not have it).
const DRIVERS_COMMIT: &str = "8885f7c02f5d36c4b0eaba63a455b442b4333ab6";
const DRIVERS: &str = "tools/m27/kext";
/// What a build needs beside the rest of the set-up, whose most comes later (in GiB): 77 of it all measured, docs/DESIGN.md.
pub const NEEDS_GB: u64 = 12;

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

/// The parts are to be built here: the user's choice, or the only way there is (no preview to fetch: channel.rs).
pub fn building() -> bool {
    choice()["build"] == true || channel::now().self_built()
}

/// The checkout the user named.
pub fn checkout() -> Option<PathBuf> {
    choice()["checkout"].as_str().map(PathBuf::from)
}

/// Apple's headers are here: the folder the user named, or fetched before.
pub fn has_sdk() -> bool {
    sdk().unwrap_or_else(|| home().join("source/work/sdk/MacOSX.sdk")).join("usr/lib/libSystem.tbd").is_file()
}

/// The macOS SDK the user named.
pub fn sdk() -> Option<PathBuf> {
    choice()["sdk"].as_str().map(PathBuf::from)
}

fn setting(key: &str) -> Option<String> {
    let v: Value = serde_json::from_slice(&std::fs::read(home().join("source.json")).ok()?).ok()?;
    v[key].as_str().map(str::to_string)
}

/// Where the source text comes from when no checkout is named.
fn repository() -> String {
    setting("source").unwrap_or_else(|| REPOSITORY.into())
}

/// The commit of it, where one is fixed; else its newest is taken.
fn pin() -> Option<String> {
    setting("commit").or_else(|| (repository() == REPOSITORY).then(|| COMMIT.into()))
}

/// The drivers' address, where it isn't the one the source text names.
fn drivers_repository() -> Option<String> {
    setting("drivers").or_else(|| (repository() == REPOSITORY).then(|| DRIVERS_REPOSITORY.into()))
}

/// The drivers' commit, where it isn't the one the source text names: only with the very text Anthem was tried with.
fn drivers_pin() -> Option<String> {
    let own = checkout().is_none() && repository() == REPOSITORY && setting("commit").is_none() && setting("drivers").is_none();
    own.then(|| DRIVERS_COMMIT.into())
}

/// What a build is of, in one word: the commit, and the drivers' where that isn't the one the commit names.
fn text_of(commit: &str, drivers: Option<&str>) -> String {
    drivers.map_or_else(|| commit.to_string(), |d| format!("{commit}.{d}"))
}

/// Sets the address, the commit and the drivers' address, for a source text other than the one Anthem was tried with.
/// What is not given stays; an empty one goes back to what it is by itself (another address: its newest commit, and the
/// drivers' address the text names).
pub fn set_source(source: Option<&str>, commit: Option<&str>, drivers: Option<&str>) -> Result<()> {
    if source.is_none() && commit.is_none() && drivers.is_none() {
        return Ok(());
    }
    if let Some(c) = commit.filter(|c| !c.is_empty()) {
        ensure!(c.len() == 40 && c.chars().all(|x| x.is_ascii_hexdigit()), "commit= takes the whole hash of a commit, 40 characters, not \"{c}\"");
    }
    let file = home().join("source.json");
    let mut new = serde_json::Map::new();
    for (key, given) in [("source", source), ("commit", commit), ("drivers", drivers)] {
        if let Some(v) = given.map(str::to_string).or_else(|| setting(key)).filter(|v| !v.is_empty()) {
            // (git would read it as one of its own options)
            ensure!(!v.starts_with('-'), "{key}= takes an address, not \"{v}\"");
            new.insert(key.into(), v.into());
        }
    }
    let new = Value::Object(new);
    if std::fs::read(&file).ok().and_then(|t| serde_json::from_slice::<Value>(&t).ok()).unwrap_or_else(|| json!({})) == new {
        return Ok(());
    }
    ensure!(!setup::running(&super::version()), "a set-up is running: stop it first, then choose");
    std::fs::create_dir_all(home())?;
    std::fs::write(file, crate::jsonfmt::to_string(&new))?;
    Ok(())
}

/// Released parts, or built here from `checkout` (None: Anathema's repository), with Apple's headers from `sdk` (None: fetched).
pub fn choose(build: bool, checkout: Option<&Path>, sdk: Option<&Path>) -> Result<()> {
    let whole = |p: &Path| std::fs::canonicalize(p).with_context(|| format!("there is no folder {}", p.display()));
    let checkout = checkout.map(whole).transpose()?;
    if let Some(c) = &checkout {
        ensure!(c.join(SCRIPT).is_file(), "{} is not a copy of Anathema's source text that its parts can be built from (it has no tools/release/parts.sh)", c.display());
        git(c, &["rev-parse", "HEAD"])?;
    }
    let sdk = sdk.map(whole).transpose()?;
    if let Some(s) = &sdk {
        ensure!(s.join("usr/lib/libSystem.tbd").is_file(), "{} is not the whole macOS SDK (it has no usr/lib/libSystem.tbd)", s.display());
    }
    let new = if build { json!({"build": true, "checkout": checkout, "sdk": sdk}) } else { json!({}) };
    if new != choice() {
        ensure!(!setup::running(&super::version()), "a set-up is running: stop it first, then choose");
    } else if chosen() {
        return Ok(());
    }
    std::fs::create_dir_all(home())?;
    std::fs::write(file(), crate::jsonfmt::to_string(&new))?;
    Ok(())
}

/// Somebody chose, or a set-up was started with what the window proposed: from then on nothing is proposed any more.
pub fn chosen() -> bool {
    file().is_file() || channel::now().self_built()
}

/// What a started set-up goes by, written down where nobody chose: the released parts.
pub(super) fn settle() -> Result<()> {
    if !chosen() {
        std::fs::write(file(), "{}\n")?;
    }
    Ok(())
}

/// The choice is open again, for a proposal that can't be carried out (any more).
pub fn unchoose() -> Result<()> {
    ensure!(!setup::running(&super::version()), "a set-up is running: stop it first, then choose");
    match std::fs::remove_file(file()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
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

/// Whether what Anathema has published can be built here, asked before anybody chooses it: "ready", "not-yet" (the program
/// that builds everything is not published), "unreachable" (nothing can be said without the internet). A folder the user
/// named, or a build that was begun, needs nothing from there. As soon as it is published this says "ready", by itself.
pub fn offered() -> &'static str {
    if building() && super::done("parts") || checkout().is_some() || begun().is_some() {
        return "ready";
    }
    offered_by(&repository(), pin().as_deref())
}

fn offered_by(repository: &str, commit: Option<&str>) -> &'static str {
    match has_script(repository, commit) {
        Ok(true) => "ready",
        Ok(false) => "not-yet",
        Err(_) => "unreachable",
    }
}

/// The same for the job, in words: asked before anything is downloaded for it.
pub fn source() -> Result<()> {
    if checkout().is_some() || begun().is_some() {
        return Ok(());
    }
    published(&repository(), pin().as_deref())
}

fn published(repository: &str, commit: Option<&str>) -> Result<()> {
    ensure!(has_script(repository, commit)?, "The source text that Anathema has published so far ({}) can't be built on your computer yet: the program that builds all its parts is not in it. Use Anathema's released parts for now, or name a folder with a newer copy of Anathema", repository.trim_start_matches("https://"));
    Ok(())
}

/// A new folder for a moment, ours alone, with a name nobody can have prepared.
fn new_folder() -> Result<PathBuf> {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let mut name = std::ffi::CString::new(std::env::temp_dir().join("anthem-look-XXXXXX").as_os_str().as_bytes())?.into_bytes_with_nul();
    // SAFETY: a string that ends with a zero and is ours to write to, as mkdtemp asks for
    if unsafe { libc::mkdtemp(name.as_mut_ptr().cast()) }.is_null() {
        return Err(std::io::Error::last_os_error()).context("making a temporary folder");
    }
    name.pop();
    Ok(PathBuf::from(std::ffi::OsString::from_vec(name)))
}

/// Some kilobytes: the names of the files of the repository's newest state (or of `commit`), in a folder that is gone afterwards.
fn has_script(repository: &str, commit: Option<&str>) -> Result<bool> {
    let look = new_folder()?;
    let r = (|| {
        git(&look, &["init", "--quiet", "--bare"])?;
        // (a network that swallows everything must not keep the window waiting, and git must not ask for a name and password)
        let mut c = Command::new("timeout");
        c.args(["20", "git", "-C"]).arg(&look).args(["fetch", "--quiet", "--depth", "1", "--filter=blob:none", repository, commit.unwrap_or("HEAD")]);
        let o = c.env("GIT_TERMINAL_PROMPT", "0").env("LC_ALL", "C").output().context("starting git")?;
        ensure!(o.status.success(), "Anathema's source text can't be reached: is this computer connected to the internet? {}", String::from_utf8_lossy(&o.stderr).trim());
        Ok(git(&look, &["ls-tree", "--name-only", "FETCH_HEAD", SCRIPT])? == SCRIPT)
    })();
    let _ = std::fs::remove_dir_all(&look);
    r
}

/// What our copy is of (`text_of`) and where it came from, written when the copy is whole.
fn begun() -> Option<(String, String)> {
    let t = std::fs::read_to_string(home().join("source/copied")).ok()?;
    let (text, from) = t.trim_end().split_once(' ')?;
    let named = checkout().map(|c| c.display().to_string());
    let other_pin = named.is_none() && pin().is_some_and(|p| text_of(&p, drivers_pin().as_deref()) != text);
    (from == named.unwrap_or_else(repository) && !other_pin).then(|| (text.to_string(), from.to_string()))
}

fn git(at: &Path, args: &[&str]) -> Result<String> {
    // (optional locks: "status" would otherwise write to the index of a checkout that is only to be read)
    let o = Command::new("git").arg("--no-optional-locks").arg("-C").arg(at).args(args).output().context("starting git")?;
    ensure!(o.status.success(), "{}: {}", at.display(), String::from_utf8_lossy(&o.stderr).trim());
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// What the parts were built from, for people: "615a3daa2 of /home/me/anathema".
pub fn from() -> String {
    checkout().map(|c| c.display().to_string()).unwrap_or_else(|| repository().trim_start_matches("https://").into())
}

struct Build<'a> {
    log: &'a Path,
    say: Say<'a>,
    named: Option<PathBuf>,
    /// the drivers' commit, where it is another than the source text names
    drivers: Option<String>,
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

    /// Our own copy of the source text, at the commit the user's checkout is at (or the fixed one, or the newest).
    fn copy(&self) -> Result<String> {
        let named = &self.named;
        let copied = self.src.with_file_name("copied");
        let at = std::fs::read_to_string(&copied).unwrap_or_default();
        let (repository, pin) = (repository(), pin());
        let (from, commit) = match named {
            // (a build that was begun is finished from the text it was begun with, whatever is published meanwhile)
            None if at.trim_end().ends_with(&format!(" {repository}"))
                && pin.as_ref().is_none_or(|p| at.split(' ').next() == Some(&text_of(p, self.drivers.as_deref()))) =>
            {
                return Ok(at.split([' ', '.']).next().unwrap_or("").to_string())
            }
            Some(c) => (c.display().to_string(), git(c, &["rev-parse", "HEAD"])?),
            None if pin.is_some() => (repository, pin.unwrap_or_default()),
            None => {
                let o = Command::new("git").args(["ls-remote", &repository, "HEAD"]).output().context("starting git")?;
                let t = String::from_utf8_lossy(&o.stdout).split_whitespace().next().unwrap_or("").to_string();
                ensure!(o.status.success() && t.len() == 40, "Anathema's repository can't be reached: is this computer connected to the internet?");
                (repository, t)
            }
        };
        if let Some(c) = named {
            let n = git(c, &["status", "--porcelain", "--untracked-files=no", "--ignore-submodules=none"])?.lines().count();
            if n > 0 {
                self.line(&format!("{n} changed files in {from} are not committed: they are left out, only what is committed is built"));
            }
        }
        let whole = format!("{} {from}\n", text_of(&commit, self.drivers.as_deref()));
        if at == whole {
            return Ok(commit);
        }
        // (half a copy, or another text: these builds refuse to go on in a folder that another version of them began)
        for d in [self.src.clone(), self.work.join("nvk"), self.work.join("hasvk"), self.work.join("radv")] {
            if d.exists() {
                std::fs::remove_dir_all(&d)?;
            }
        }
        if copied.exists() {
            std::fs::remove_file(&copied)?;
        }
        self.line(&format!("Copying Anathema's source text {} from {from}", &commit[..9]));
        // (no hard links: the copy shares no file with the checkout)
        self.run(Command::new("git").args(["clone", "--no-hardlinks", "--no-checkout", &from]).arg(&self.src))?;
        if named.is_none() {
            // (a commit no branch leads to any more is not in the clone, but still to be had by its name)
            self.run(Command::new("git").arg("-C").arg(&self.src).args(["fetch", "--quiet", "origin", &commit]))?;
        }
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
        if let (None, Some(u)) = (named, drivers_repository()) {
            git(&self.src, &["config", &format!("submodule.{DRIVERS}.url"), &u])?;
        }
        self.run(Command::new("git").arg("-C").arg(&self.src).args(["-c", "protocol.file.allow=always", "submodule", "update", "--init"]))?;
        if let Some(d) = &self.drivers {
            let at = self.src.join(DRIVERS);
            self.run(Command::new("git").arg("-C").arg(&at).args(["-c", "protocol.file.allow=always", "fetch", "--quiet", "origin", d]))?;
            self.run(Command::new("git").arg("-C").arg(&at).args(["-c", "advice.detachedHead=false", "checkout", "--detach", d]))?;
            // (the build scripts refuse a checkout with changes, and other drivers than the text names are one)
            git(&self.src, &["config", &format!("submodule.{DRIVERS}.ignore"), "all"])?;
        }
        std::fs::write(&copied, whole)?;
        Ok(commit)
    }

    /// The version the built system calls itself.
    fn system_version(&self) -> Result<String> {
        let file = self.src.join("crates/anathema-rootapply/src/lib.rs");
        let text = std::fs::read_to_string(&file).with_context(|| file.display().to_string())?;
        let v = text.lines().find_map(|l| l.strip_prefix("pub const SYSTEM_VERSION: &str = \"")?.strip_suffix("\";"));
        v.map(str::to_string).with_context(|| format!("{} names no version", file.display()))
    }

    /// One part of the build in a folder of its own: made whole or not at all, and kept while the text is the same.
    fn piece(&self, name: &str, of: &str, make: impl FnOnce(&Path) -> Result<()>) -> Result<PathBuf> {
        let (dir, whole) = (self.work.join(name), self.work.join(format!("{name}.whole")));
        if dir.is_dir() && std::fs::read_to_string(&whole).is_ok_and(|w| w == of) {
            return Ok(dir);
        }
        if whole.exists() {
            std::fs::remove_file(&whole)?;
        }
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        make(&dir)?;
        std::fs::write(&whole, of)?;
        Ok(dir)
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
    let b = Build { log, say, named: checkout(), drivers: drivers_pin(), src: root.join("anathema"), work: root.join("work") };
    std::fs::create_dir_all(b.work.join("tmp"))?;
    let commit = b.copy()?;
    // (before the hours of building: what comes out says it is this version, and that one may have been withdrawn)
    let version = b.system_version()?;
    revoked::check(&version)?;
    note("built_version", json!(version))?;
    if !done("fetch") {
        super::apple_licence(&sys().join("fetch.log"), say, ask)?;
    }
    headers(&b, ask)?;
    let released = state()["version"].as_str().context("the installer is not here yet")?.to_string();
    let text = text_of(&commit, b.drivers.as_deref());
    let name = format!("{released}+{}", text_of(&commit[..12], b.drivers.as_ref().map(|d| &d[..12])));

    b.line("Building the engine, the loader and the translator");
    b.run(b.cmd("cargo").args(["build", "--locked", "--release", "-p", "anathema-kc", "-p", "anathema-core"]))?;
    b.run(b.cmd("sh").args(["tools/build-loader.sh", "--locked"]))?;
    let mut aot = b.cmd("cargo");
    aot.args(["build", "--locked", "--release", "--features", "cranelift", "--manifest-path", "tools/m27/aot/Cargo.toml"]);
    b.run(aot.env("CARGO_TARGET_DIR", b.work.join("target-aot")))?;

    b.line("Building the translator's runtime");
    let libcxx = b.piece("libcxx", &commit, |d| b.run(b.cmd("bash").arg("tools/m27/aot/rt/sdkfree/fetch-libcxx.sh").arg(d)))?;
    // (its script checks the objects and pins them; the engine refuses a runtime that is not pinned)
    let rt = b.piece("rt", &commit, |d| {
        b.run(b.cmd("bash").arg("tools/m27/rt-manifest.sh").arg(d).env("M27AOT_LIBCXX_INC", libcxx.join("v1")).env("CARGO_TARGET_DIR", b.work.join("target-rt")))
    })?;

    let parts = b.piece("parts", &text, |d| {
        b.line("Building the drivers and the graphics (this is the longest part)");
        b.run(b.cmd("bash").arg(SCRIPT).arg(d))
    })?;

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

/// The commit in the name of an engine built here ("0.1.5+e58b6b412..."). None: a released engine.
pub(super) fn commit_of(engine: &str) -> Option<&str> {
    engine.split_once('+').map(|(_, commit)| commit.get(..9).unwrap_or(commit))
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

    #[test]
    fn a_folder_for_a_moment_is_ours_alone() {
        use std::os::unix::fs::PermissionsExt;
        let (a, b) = (new_folder().unwrap(), new_folder().unwrap());
        assert!(a != b && a.is_dir() && a.starts_with(std::env::temp_dir()));
        assert_eq!(std::fs::metadata(&a).unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::remove_dir(a).unwrap();
        std::fs::remove_dir(b).unwrap();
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
        let b = Build { log: &d.join("log"), say: &say, named: Some(mine.clone()), drivers: None, src: d.join("copy"), work: d.join("work") };
        let commit = b.copy().unwrap();
        assert_eq!(commit, git(&mine, &["rev-parse", "HEAD"]).unwrap());
        assert_eq!(std::fs::read_to_string(b.src.join("text")).unwrap(), "committed\n");
        assert_eq!(std::fs::read_to_string(b.src.join(DRIVERS).join("build-all.sh")).unwrap(), "one\n");
        assert!(said.borrow().iter().any(|t| t.starts_with("1 changed files")), "{:?}", said.borrow());
        assert_eq!(std::fs::read_to_string(mine.join("text")).unwrap(), "not committed\n");
        assert!(before == (index("index"), index(&format!("modules/{DRIVERS}/index")), index("config")), "the checkout was written to");

        // a whole copy is used again; one that was stopped on its way is not, however complete it looks
        std::fs::write(b.src.join("text"), "half").unwrap();
        assert_eq!(b.copy().unwrap(), commit);
        assert_eq!(std::fs::read_to_string(b.src.join("text")).unwrap(), "half");
        std::fs::remove_file(d.join("copied")).unwrap();
        assert_eq!(b.copy().unwrap(), commit);
        assert_eq!(std::fs::read_to_string(b.src.join("text")).unwrap(), "committed\n");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Drivers newer than the source text names: they are what is built, the text counts as unchanged for its scripts, and
    /// a copy with the older ones is not used again.
    #[test]
    fn the_drivers_are_those_of_the_pin() {
        let d = std::env::temp_dir().join(format!("anthem-drivers-{}", std::process::id()));
        let (drivers, text) = (d.join("drivers"), d.join("text"));
        for r in [&drivers, &text] {
            std::fs::create_dir_all(r).unwrap();
            at(r, &["init", "-q"]);
        }
        std::fs::write(drivers.join("radeon"), "old\n").unwrap();
        at(&drivers, &["add", "."]);
        at(&drivers, &["commit", "-qm", "one"]);
        at(&text, &["submodule", "--quiet", "add", drivers.to_str().unwrap(), DRIVERS]);
        at(&text, &["commit", "-qm", "one"]);
        std::fs::write(drivers.join("radeon"), "new\n").unwrap();
        at(&drivers, &["commit", "-qam", "two"]);
        let new = git(&drivers, &["rev-parse", "HEAD"]).unwrap();
        at(&text.join(DRIVERS), &["fetch", "-q"]);

        let build = |pin: Option<&str>| {
            let b = Build { log: &d.join("log"), say: &|_| (), named: Some(text.clone()), drivers: pin.map(str::to_string), src: d.join("copy"), work: d.join("work") };
            assert_eq!(b.copy().unwrap(), git(&text, &["rev-parse", "HEAD"]).unwrap());
            assert_eq!(git(&b.src, &["status", "--porcelain", "--untracked-files=no"]).unwrap(), "", "parts.sh refuses this");
            std::fs::read_to_string(b.src.join(DRIVERS).join("radeon")).unwrap()
        };
        assert_eq!(build(None), "old\n");
        assert_eq!(build(Some(&new)), "new\n");
        assert_eq!(build(None), "old\n");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn words_that_are_no_choice() {
        for (parts, checkout) in [(Some("released"), Some("/")), (Some("mine"), None), (Some("build"), Some("/no/such/folder")), (None, Some("/"))] {
            assert!(choose_words(parts, checkout, None).is_err(), "{parts:?} {checkout:?}");
        }
    }

    /// The commit that is built by itself is fixed, whole, and in the texts for users; another address has no pin of ours.
    #[test]
    fn the_source_text_is_one_commit() {
        for c in [COMMIT, DRIVERS_COMMIT] {
            assert!(c.len() == 40 && c.chars().all(|c| c.is_ascii_hexdigit()));
        }
        let readme = include_str!("../../../../README.md");
        assert!(readme.contains(&COMMIT[..9]) && readme.contains(&DRIVERS_COMMIT[..9]) && readme.contains(REPOSITORY.trim_start_matches("https://")), "README.md names another source text");
    }

    /// What is published without the script that builds everything is refused before anything else is fetched.
    #[test]
    fn what_cant_be_built_is_said_first() {
        let d = std::env::temp_dir().join(format!("anthem-published-{}", std::process::id()));
        let theirs = d.join("theirs");
        std::fs::create_dir_all(theirs.join("tools/release")).unwrap();
        at(&theirs, &["init", "-q"]);
        std::fs::write(theirs.join("tools/release/other.sh"), "x\n").unwrap();
        at(&theirs, &["add", "."]);
        at(&theirs, &["commit", "-qm", "one"]);
        let url = format!("file://{}", theirs.display());
        let why = published(&url, None).unwrap_err().to_string();
        assert!(why.contains("can't be built on your computer yet"), "{why}");
        assert_eq!(offered_by(&url, None), "not-yet");
        assert_eq!(offered_by(&format!("{url}-nowhere"), None), "unreachable");
        std::fs::write(theirs.join(SCRIPT), "x\n").unwrap();
        at(&theirs, &["add", "."]);
        at(&theirs, &["commit", "-qm", "two"]);
        published(&url, None).unwrap();
        assert_eq!(offered_by(&url, None), "ready", "published: offered without a new Anthem");
        // a pinned commit is looked at instead of the newest: the one from before the script is still refused
        let first = git(&theirs, &["rev-parse", "HEAD~1"]).unwrap();
        assert_eq!(offered_by(&url, Some(&first)), "not-yet");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A finished part is made once; one that was stopped, or of another text, is made anew from nothing.
    #[test]
    fn a_part_is_whole_or_made_anew() {
        let d = std::env::temp_dir().join(format!("anthem-piece-{}", std::process::id()));
        let b = Build { log: &d.join("log"), say: &|_| (), named: None, drivers: None, src: d.join("anathema"), work: d.join("work") };
        std::fs::create_dir_all(&b.work).unwrap();
        let n = std::cell::Cell::new(0);
        let make = |of: &str, stop: bool| {
            b.piece("rt", of, |p| {
                n.set(n.get() + 1);
                assert!(!p.exists(), "begun on top of a half-made one");
                std::fs::create_dir(p)?;
                std::fs::write(p.join("half"), "")?;
                ensure!(!stop, "stopped");
                Ok(())
            })
        };
        make("one", true).unwrap_err();
        make("one", false).unwrap();
        make("one", false).unwrap();
        assert_eq!(n.get(), 2);
        make("two", true).unwrap_err();
        make("one", false).unwrap();
        assert_eq!(n.get(), 4);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
