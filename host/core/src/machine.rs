//! A machine: a folder `machines/<id>/` of the work folder with
//! - `machine.json`: its name, its settings (only those that are not the default), the ports of
//!   this computer it keeps, when it was made and last started;
//! - `disk.qcow2`: its system disk (its own file, an overlay on an image elsewhere, or a link);
//! - `stick.img`: what it starts from - Anathema's loader, the kernel and the kext collection;
//! - `vars.fd`: its UEFI variables;
//! - `launch.log`: what its last start said;
//! - `macos.json`: which build of macOS its guest said it is when it last ran (versions.rs);
//! - `run.lock`, `run.owner`: held by its run while it is switched on (runner.rs);
//! - `console.hold`, `console.holder`: which program has the kernel's console in a terminal (term.rs);
//! - `laptop.json`: the battery's charge, the lid and the rest a laptop was left with (laptop.rs);
//! - `tmp/`: its QEMU's temporary files (TMPDIR): the overlays of `snapshot=on` drives, deleted while open (runner.rs);
//! - `suspend/`: a suspended machine's saved state, and what its drives' temporary files held (suspend.rs);
//! - `run/`: the sockets and logs of a run (qmp.sock, vnc.sock, serial.sock and serial.log,
//!   adb.sock, qemu.err; adb-link.json and adb-link.log, how its adb line is: adblink.rs), made
//!   anew at each start. Elsewhere when its path would be too long for a socket (`run_dir`).

use crate::paths;
use crate::qmp::{ask, Endpoints, Qmp};
use crate::{settings, vdisk};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub struct Machine {
    pub id: String,
    pub dir: PathBuf,
    pub meta: Value,
}

/// A machine's end of the pipe that ties its run to the program that started it (`start_tied`).
pub struct Tie(std::process::ChildStdin);

impl Tie {
    /// The machine keeps running whatever becomes of this program.
    pub fn keep(mut self) {
        use std::io::Write;
        let _ = self.0.write_all(b"k");
    }
}

#[cfg(target_os = "linux")]
use crate::passthrough::Held;
/// (elsewhere no device of the host is ever taken)
#[cfg(not(target_os = "linux"))]
pub(crate) enum Held {}

pub(crate) fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

pub(crate) fn slug(name: &str) -> String {
    let mut s = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
    }
    let s = s.trim_matches('-').chars().take(40).collect::<String>();
    let s = if s.is_empty() { "machine".to_string() } else { s };
    let mut out = s.clone();
    let mut n = 1;
    while paths::machines().join(&out).exists() {
        n += 1;
        out = format!("{s}-{n}");
    }
    out
}

pub(crate) fn tail(path: &Path, bytes: u64) -> Vec<u8> {
    let Ok(mut f) = std::fs::File::open(path) else { return Vec::new() };
    let len = f.seek(SeekFrom::End(0)).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(len.saturating_sub(bytes)));
    let mut out = Vec::new();
    let _ = f.read_to_end(&mut out);
    out
}

/// The first port of this computer given to a machine's adb. Not in 5555..5585: the adb servers
/// of this computer search that range for Android emulators, and a machine listening there is in
/// everyone's `adb devices` as "emulator-5554 offline".
const ADB_FROM: u64 = 6555;

fn free_now(port: u64) -> bool {
    port <= u16::MAX as u64 && std::net::TcpListener::bind(("127.0.0.1", port as u16)).is_ok()
}

/// How a new machine gets its disk from an image that is there already.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum DiskFrom {
    /// A new file that keeps only what differs from the image, which is never written to and has
    /// to stay where it is.
    Overlay,
    /// A copy of its own (a reflink where the file system has them).
    Copy,
    /// The image itself, in its place: the machine writes to it.
    Link,
    /// A new, empty one, and Anathema's installer (release.rs) in a USB port: the user installs macOS in the machine.
    Installer,
}

pub struct Create {
    pub name: String,
    pub disk: PathBuf,
    /// Empty: the machine starts from its disk's own boot partition, as a PC does.
    pub stick: PathBuf,
    pub disk_from: DiskFrom,
    /// "desktop", "headless" or "" (not known): what the image starts into.
    pub kind: String,
    pub settings: Value,
    /// The virtual disk's size in bytes; None: that of the image it is made from (an empty disk: the default).
    pub disk_size: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum CopyKind {
    Reflink,
    Copy,
}

/// `from` copied to `to` (through a file beside it, so `to` is whole or untouched): a reflink where the file system
/// has them (Linux's FICLONE: btrfs, XFS, bcachefs ...), else a plain copy. Which one it was.
pub fn clone_file(from: &Path, to: &Path) -> Result<CopyKind> {
    let part = to.with_extension("part");
    let _ = std::fs::remove_file(&part);
    let how = (|| -> Result<CopyKind> {
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsRawFd;
            const FICLONE: libc::c_ulong = 0x4004_9409;
            let src = std::fs::File::open(from)?;
            let dst = std::fs::File::create(&part)?;
            if unsafe { libc::ioctl(dst.as_raw_fd(), FICLONE as _, src.as_raw_fd()) } == 0 {
                return Ok(CopyKind::Reflink);
            }
        }
        std::fs::copy(from, &part)?;
        Ok(CopyKind::Copy)
    })()
    .with_context(|| format!("copying {} to {}", from.display(), to.display()));
    match how {
        Ok(h) => {
            std::fs::rename(&part, to)?;
            Ok(h)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

fn copy_file(from: &Path, to: &Path) -> Result<()> {
    // (cp: a reflink where the file system has them, holes kept)
    let st = std::process::Command::new("cp").args(["--reflink=auto", "--sparse=always"]).arg(from).arg(to).status();
    match st {
        Ok(s) if s.success() => Ok(()),
        _ => std::fs::copy(from, to).map(|_| ()).with_context(|| format!("copying {} to {}", from.display(), to.display())),
    }
}

/// The disk image's format as qemu-img names it ("qcow2", "raw").
fn image_format(qemu_img: &Path, image: &Path) -> Result<String> {
    let out = std::process::Command::new(qemu_img).args(["info", "--output=json", "-U"]).arg(image).output()?;
    if !out.status.success() {
        bail!("{} is no disk image qemu-img can read: {}", image.display(), String::from_utf8_lossy(&out.stderr).trim());
    }
    let v: Value = serde_json::from_slice(&out.stdout)?;
    Ok(v["format"].as_str().unwrap_or("raw").to_string())
}

pub(crate) fn qemu_img() -> Result<PathBuf> {
    let beside = paths::qemu().ok().and_then(|(q, _)| q.parent().map(|d| d.join("qemu-img"))).filter(|p| p.is_file());
    beside
        .or_else(|| paths::on_path("qemu-img"))
        .ok_or_else(|| anyhow!("qemu-img was not found (it comes with QEMU; needed to make a machine's disk)"))
}

/// Refuses a setting that does nothing in the system the machine has.
fn can_have(system: &Value, key: &str, value: &Value) -> Result<()> {
    let v = match value {
        Value::Bool(b) => if *b { "on" } else { "off" }.to_string(),
        _ => value.as_str().map_or_else(|| value.to_string(), |t| t.trim().to_string()),
    };
    if !settings::offered(system, key, &v) {
        bail!("{key}={v} does nothing in this machine: its macOS has no driver for it");
    }
    Ok(())
}

/// `settings::check` for a machine on this system. The catalogue's own value can be one the system has no driver for
/// (disk_bus=virtio): asked for by name it is refused as any other is, not taken for "back to the default".
fn checked_for(system: &Value, key: &str, value: &Value) -> Result<Option<Value>> {
    let v = settings::check(key, value)?;
    let back = value.is_null() || value.as_str().is_some_and(|t| t.trim().is_empty() || t.trim() == "default");
    if let Some(asked) = v.as_ref().or((!back).then_some(value)) {
        can_have(system, key, asked)?;
    }
    Ok(v)
}

/// What tells one system disk from another, wherever the file lies: the number its partition table was given when it was
/// made. None: no raw image with such a table.
fn disk_id(image: &Path) -> Option<String> {
    use std::os::unix::fs::FileExt;
    let mut b = [0; 72];
    std::fs::File::open(image).ok()?.read_exact_at(&mut b, 512).ok()?;
    (b.starts_with(b"EFI PART")).then(|| b[56..].iter().map(|x| format!("{x:02x}")).collect())
}

impl Machine {
    pub fn list() -> Vec<Machine> {
        let mut out: Vec<Machine> = std::fs::read_dir(paths::machines())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| Machine::by_id(&e.file_name().to_string_lossy()).ok().flatten())
            .collect();
        out.sort_by_key(|m| m.name().to_lowercase());
        out
    }

    /// The machine in the folder of this name; None: there is none (a folder being made has no file yet).
    fn by_id(id: &str) -> Result<Option<Machine>> {
        if !valid_id(id) {
            return Ok(None);
        }
        let dir = paths::machines().join(id);
        let Ok(bytes) = std::fs::read(dir.join("machine.json")) else { return Ok(None) };
        let meta = serde_json::from_slice(&bytes).with_context(|| format!("{} is damaged", dir.join("machine.json").display()))?;
        Ok(Some(Machine { id: id.to_string(), dir, meta }))
    }

    /// By its id, or by its name where exactly one machine has it.
    pub fn open(id: &str) -> Result<Machine> {
        if let Some(m) = Machine::by_id(id)? {
            return Ok(m);
        }
        let named: Vec<Machine> = Machine::list().into_iter().filter(|m| m.name() == id).collect();
        match named.len() {
            1 => Ok(named.into_iter().next().unwrap()),
            0 => bail!("there is no machine \"{id}\" (anthem list)"),
            _ => bail!(
                "several machines are named \"{id}\": use the id ({})",
                named.iter().map(|m| m.id.as_str()).collect::<Vec<_>>().join(", ")
            ),
        }
    }

    pub fn save(&self) -> Result<()> {
        let new = self.dir.join("machine.json.new");
        std::fs::write(&new, crate::jsonfmt::to_string(&self.meta))?;
        std::fs::rename(new, self.dir.join("machine.json"))?;
        Ok(())
    }

    pub fn name(&self) -> String {
        self.meta["name"].as_str().unwrap_or(&self.id).to_string()
    }

    pub fn settings(&self) -> &Value {
        &self.meta["settings"]
    }

    pub fn disk(&self) -> PathBuf {
        self.dir.join("disk.qcow2")
    }

    pub fn stick(&self) -> PathBuf {
        self.dir.join("stick.img")
    }

    /// It has no stick: it starts from its disk's own boot partition, as a PC does (made by the released installer).
    pub fn own_boot(&self) -> bool {
        self.meta["boot"] == "disk"
    }

    /// What is changed on a stick can't be changed on a machine without one.
    pub fn needs_stick(&self) -> Result<()> {
        if self.own_boot() {
            bail!("this machine starts from its own disk, as a PC does, and has no stick: what is kept on a stick can't be changed from outside");
        }
        Ok(())
    }

    /// The stick's writable copy (stick_writable=on): what such a machine starts from, and keeps its changes in.
    pub fn writable_stick(&self) -> PathBuf {
        self.dir.join("stick-writable.img")
    }

    /// What the machine starts from: its writable copy with stick_writable=on, else stick.img (QEMU then
    /// throws away what the guest writes to it).
    pub fn boot_stick(&self) -> PathBuf {
        if settings::on(self.settings(), "stick_writable") {
            self.writable_stick()
        } else {
            self.stick()
        }
    }

    /// With stick_writable=on, the writable copy is made where there is none yet (`fresh`: made again in any case),
    /// and said how; a stick built anew since the copy was made is said too (the copy is kept: it has the
    /// guest's changes). Nothing with stick_writable=off.
    pub fn prepare_stick(&mut self, fresh: bool, say: &mut dyn FnMut(&str)) -> Result<()> {
        if self.own_boot() || !settings::on(self.settings(), "stick_writable") {
            return Ok(());
        }
        let (from, to) = (self.stick(), self.writable_stick());
        let stamp = |p: &Path| {
            std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs())
        };
        if to.is_file() && !fresh {
            if self.meta["stick_writable"]["from_modified"].as_u64() != stamp(&from) {
                say(&format!(
                    "The stick was made anew after its writable copy: the machine starts from the copy still (with the guest's changes); anthem tweak {} stick=fresh copies the new one",
                    self.id
                ));
            }
            return Ok(());
        }
        if !from.is_file() {
            bail!("there is no stick {} to copy", from.display());
        }
        let how = clone_file(&from, &to)?;
        say(&match how {
            CopyKind::Reflink => {
                format!("The stick's writable copy: {} (a reflink: it shares its blocks with stick.img until written)", to.display())
            }
            CopyKind::Copy => format!("The stick's writable copy: {} (a plain copy: this file system has no reflinks)", to.display()),
        });
        self.meta["stick_writable"] =
            json!({"made": now(), "from_modified": stamp(&from), "how": if how == CopyKind::Reflink { "reflink" } else { "copy" }});
        self.save()
    }

    /// Where a run's sockets and logs go. Socket paths must stay short (about 100 characters),
    /// so a machine deep in the file system runs in the temporary folder.
    pub fn run_dir(&self) -> PathBuf {
        let user = std::env::var("USER").unwrap_or_default();
        run_dir_among(self.dir.join("run"), &std::env::temp_dir(), &user, &self.id)
    }

    pub fn endpoints(&self) -> Endpoints {
        Endpoints::load(&self.run_dir())
    }

    /// Switched on: its `anthem run` lives (it holds the run's lock) - whether or not its QEMU
    /// answers just now. In the run itself: QEMU answers.
    pub fn running(&self) -> bool {
        crate::runner::run_lives(&self.dir) || self.qemu_answers()
    }

    fn qemu_answers(&self) -> bool {
        self.endpoints().find("qmp").map(|e| Qmp::connect(&e, Duration::from_secs(1)).is_ok()).unwrap_or(false)
    }

    /// One command to the machine's QEMU (QMP), its answer.
    pub fn qmp(&self, command: &str, args: Value) -> Result<Value> {
        let e = self.endpoints().find("qmp").ok_or_else(|| anyhow!("the machine is switched off"))?;
        ask(&e, command, args)
    }

    /// Its state was saved and its QEMU ended (`anthem suspend`): a start resumes it.
    pub fn suspended(&self) -> bool {
        crate::suspend::is_suspended(self)
    }

    /// "off", "suspended" (its state saved, no QEMU: suspend.rs), "running", "paused", "panicked" (the guest's kernel
    /// reported a panic), "suspending" and "resuming" (its state being saved, read back), or QEMU's own word for
    /// anything else ("shutdown", "internal-error").
    pub fn state(&self) -> String {
        let saved = self.suspended();
        if !self.running() {
            return if saved { "suspended" } else { "off" }.into();
        }
        if self.run_dir().join(crate::suspend::SUSPENDING).exists() {
            return "suspending".into();
        }
        match self.qmp("query-status", Value::Null) {
            Ok(v) => match v["status"].as_str().unwrap_or("running") {
                "guest-panicked" => "panicked".into(),
                "paused" if saved => "resuming".into(),
                "paused" => "paused".into(),
                "inmigrate" => "resuming".into(),
                "finish-migrate" | "postmigrate" => "suspending".into(),
                "running" | "prelaunch" => "running".into(),
                other => other.to_string(),
            },
            // (its run lives and QEMU is not answering yet, or is busy: reading a saved state back, for one)
            Err(_) if saved => "resuming".into(),
            Err(_) => "running".into(),
        }
    }

    // ---- making and changing

    pub fn create(c: &Create, say: &dyn Fn(&str)) -> Result<Machine> {
        let name = c.name.trim();
        if name.is_empty() {
            bail!("a machine needs a name");
        }
        let installer = (c.disk_from == DiskFrom::Installer).then(|| {
            crate::release::installer_image().ok_or_else(|| anyhow!("Anathema's installer is not here yet: anthem setup run get fetches it"))
        });
        let installer = installer.transpose()?;
        let own_boot = installer.is_some() || c.stick.as_os_str().is_empty();
        if installer.is_none() && !c.disk.is_file() {
            bail!("there is no disk image {}", c.disk.display());
        }
        if !own_boot && !c.stick.is_file() {
            bail!("there is no stick image {}", c.stick.display());
        }
        // (written down, so that the machine keeps them whatever a later Anthem or another host would give a new one)
        let host = crate::resources::Host::here();
        let mut checked: serde_json::Map<String, Value> = host.defaults().into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        let mut system = Value::Null;
        // (what a system of the released installer has drivers for; the caller's own settings go over it)
        let of = if installer.is_some() { Some(crate::release::channel::now()) } else { crate::release::channel::of_disk(&c.disk) };
        if let Some(of) = of {
            system = of.with(|| crate::release::machine_system(installer.is_some()));
            checked.extend(system["defaults"].as_object().cloned().unwrap_or_default());
        }
        for (k, v) in c.settings.as_object().into_iter().flatten() {
            let taken = checked_for(&system, k, v)?;
            if let Some(v) = settings::kept(&system, k, v, taken) {
                checked.insert(k.clone(), v);
            } else if system["defaults"][k.as_str()].is_null() {
                checked.remove(k); // (the catalogue's own value was asked for, not this host's)
            }
        }
        for w in host.warnings(&Value::Object(checked.clone())) {
            say(&format!("Warning: {w}."));
        }
        let img = qemu_img()?;
        let format = if installer.is_some() { String::new() } else { image_format(&img, &c.disk)? };
        std::fs::create_dir_all(paths::machines())?;
        let id = slug(name);
        let dir = paths::machines().join(&id);
        std::fs::create_dir(&dir)?;
        let made = (|| -> Result<Machine> {
            let disk = dir.join("disk.qcow2");
            let base = if installer.is_some() { PathBuf::new() } else { std::fs::canonicalize(&c.disk)? };
            let mut how = match c.disk_from {
                DiskFrom::Overlay => {
                    say(&format!(
                        "The disk: a new file that keeps what differs from {} (which is not written to and has to stay there)",
                        base.display()
                    ));
                    let out = std::process::Command::new(&img)
                        .args(["create", "-q", "-f", "qcow2", "-F", &format, "-b"])
                        .arg(&base)
                        .arg(&disk)
                        .output()?;
                    if !out.status.success() {
                        bail!("qemu-img could not make the disk: {}", String::from_utf8_lossy(&out.stderr).trim());
                    }
                    json!({"from": "overlay", "base": base, "base_id": disk_id(&base)})
                }
                DiskFrom::Copy => {
                    if format != "qcow2" {
                        bail!("a copied disk has to be a qcow2 image; {} is {format} (disk_from=overlay works with it)", base.display());
                    }
                    say(&format!("The disk: a copy of {}", base.display()));
                    copy_file(&base, &disk)?;
                    json!({"from": "copy"})
                }
                DiskFrom::Link => {
                    if format != "qcow2" {
                        bail!("a linked disk has to be a qcow2 image; {} is {format} (disk_from=overlay works with it)", base.display());
                    }
                    say(&format!("The disk: {} itself, in its place (this machine writes to it)", base.display()));
                    std::os::unix::fs::symlink(&base, &disk)?;
                    json!({"from": "link", "base": base})
                }
                DiskFrom::Installer => {
                    let bytes = c.disk_size.unwrap_or(vdisk::MIN_INSTALLER).max(vdisk::MIN_INSTALLER);
                    say(&format!("The disk: a new, empty virtual disk of {}, dynamically allocated", vdisk::show(bytes)));
                    let out = std::process::Command::new(&img).args(["create", "-q", "-f", "qcow2"]).arg(&disk).arg(bytes.to_string()).output()?;
                    if !out.status.success() {
                        bail!("qemu-img could not make the disk: {}", String::from_utf8_lossy(&out.stderr).trim());
                    }
                    json!({"from": "installer"})
                }
            };
            if let Some(bytes) = c.disk_size.filter(|_| installer.is_none()) {
                let of_image = vdisk::virtual_size(&disk).unwrap_or(0);
                // (Anathema's installer makes an image for "128 GB" a little larger: macOS' container has the 128 GB, the
                // boot partition comes on top. Whoever asks for the size the image was made for gets the image's.)
                if bytes < of_image && of_image - bytes >= vdisk::GIB {
                    bail!("virtual disk size: the image this machine starts from has {}, and a disk made from it can't be smaller", vdisk::show(of_image));
                }
                if bytes > of_image {
                    if c.disk_from == DiskFrom::Link {
                        bail!("a linked disk image keeps its size (disk_from=overlay or copy can be larger)");
                    }
                    vdisk::enlarge(&disk, bytes)?;
                    vdisk::expect_guest(&dir, bytes)?;
                    say(&format!("The virtual disk: {}. The guest's APFS container is extended when it has started", vdisk::show(bytes)));
                    if let Some(w) = vdisk::overcommits(&dir, bytes) {
                        say(&format!("Warning: {w}."));
                    }
                }
            }
            if let Some(build) = crate::versions::of_disk_image(&base) {
                how["macos"] = json!(build);
            }
            if !own_boot {
                say("The stick: a copy");
                copy_file(&c.stick, &dir.join("stick.img"))?;
            }
            // a machine made from another one's disk or stick does not carry its identity on (identity.rs). A linked
            // disk is that machine's disk itself and stays as it is.
            let copies = [(!own_boot).then(|| (dir.join("stick.img"), false)), (own_boot && installer.is_none() && c.disk_from != DiskFrom::Link).then(|| (disk.clone(), true))];
            for (medium, is_disk) in copies.into_iter().flatten() {
                match crate::identity::strip(&medium, is_disk, &dir) {
                    Ok(true) => say("The source had a machine identity (serial number): it is not copied; this machine has none"),
                    Ok(false) => {}
                    Err(e) => say(&format!("Warning: could not look for a machine identity in the copy ({e:#}); look at Settings, Machine identity")),
                }
            }
            let mut meta = json!({"name": name, "kind": c.kind, "created": now(), "disk": how, "settings": Value::Object(checked)});
            if own_boot {
                meta["boot"] = json!("disk");
            }
            if !system.is_null() {
                meta["system"] = system.clone();
            }
            if let Some(i) = &installer {
                say("Anathema's installer: in a USB port, until the setting installer is off");
                meta["installer"] = json!(i);
            }
            let mut m = Machine { id: id.clone(), dir: dir.clone(), meta };
            // a stick that set-up made is one for default settings: written down, so that a start says when the
            // machine's settings ask for another (gpu=virtio, wifi=ax200)
            if own_boot {
                // (nothing to say of a stick)
            } else if let Some(v) = crate::versions::list().iter().find(|v| c.stick.starts_with(v.system_dir())) {
                let switches: serde_json::Map<String, Value> =
                    crate::engine::stick_switches(&json!({})).into_iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
                m.meta["stick"] = json!({"from": "setup", "macos": v.build, "switches": switches});
            } else if let Some(build) = crate::versions::of_stick(&c.stick) {
                m.meta["stick"] = json!({"from": "image", "macos": build});
            }
            m.allocate_ports()?;
            m.save()?;
            Ok(m)
        })();
        if made.is_err() {
            let _ = std::fs::remove_dir_all(&dir);
        }
        made
    }

    /// Changes settings (`changes`: {"key": value}; an empty value or "default" takes one back to
    /// its default). Nothing is changed when one of them is refused.
    pub fn set_settings(&mut self, changes: &Value) -> Result<Option<String>> {
        let Some(changes) = changes.as_object() else { bail!("settings are given as KEY=VALUE") };
        let mut checked = Vec::new();
        for (k, v) in changes {
            if k == "name" {
                let n = v.as_str().unwrap_or("").trim().to_string();
                if n.is_empty() {
                    bail!("a machine needs a name");
                }
                checked.push((k.clone(), Some(json!(n))));
            } else {
                let taken = checked_for(&self.meta["system"], k, v)?;
                // (back to the default: this machine's, where its system has others)
                checked.push((k.clone(), settings::kept(&self.meta["system"], k, v, taken)));
            }
        }
        if !self.meta["settings"].is_object() {
            self.meta["settings"] = json!({});
        }
        for (k, v) in checked {
            if k == "name" {
                self.meta["name"] = v.unwrap_or_default();
                continue;
            }
            let set = self.meta["settings"].as_object_mut().unwrap();
            match v {
                Some(v) => {
                    set.insert(k, v);
                }
                None => {
                    set.remove(&k);
                }
            }
        }
        self.save()?;
        Ok(self.running().then(|| "The machine is running: the change is there from its next start.".to_string()))
    }

    /// The ports of this computer the machine keeps: adb over the console, adb over the guest's
    /// network, and its vsock CID (unique among this folder's machines, as the kernel wants it
    /// unique on this computer).
    fn allocate_ports(&mut self) -> Result<Vec<String>> {
        let others: Vec<Value> = Machine::list().into_iter().filter(|m| m.id != self.id).map(|m| m.meta).collect();
        let kept = |key: &str| -> Vec<u64> { others.iter().filter_map(|o| o[key].as_u64()).collect() };
        let mut used: Vec<u64> = kept("adb_port").into_iter().chain(kept("adb_net_port")).collect();
        let mut notes = Vec::new();
        for (key, what) in [("adb_port", "adb"), ("adb_net_port", "adb over the guest's network")] {
            let had = self.meta[key].as_u64();
            if let Some(p) = had.filter(|p| !used.contains(p) && free_now(*p)) {
                used.push(p);
                continue;
            }
            let p = (ADB_FROM..ADB_FROM + 2000)
                .find(|p| !used.contains(p) && free_now(*p))
                .ok_or_else(|| anyhow!("no free port from {ADB_FROM} up for {what}"))?;
            if let Some(old) = had {
                notes.push(format!("Port {old} was in use; {what} is on {p} now."));
            }
            used.push(p);
            self.meta[key] = json!(p);
        }
        if self.meta["vsock_cid"].as_u64().is_none() {
            let cids = kept("vsock_cid");
            self.meta["vsock_cid"] = json!((ADB_FROM..).find(|c| !cids.contains(c)).unwrap_or(ADB_FROM));
        }
        Ok(notes)
    }

    // ---- switching on and off

    /// Switches the machine on: its `anthem run` is started, detached from this program, and
    /// this returns when its QEMU answers. Some(text): what the user should know of this start.
    pub fn start(&mut self) -> Result<Option<String>> {
        self.start_with(false).map(|(n, _)| n)
    }

    /// As `start`, tied to this program: the machine is switched off when this program ends
    /// without saying `Tie::keep` (a crash, a kill).
    pub fn start_tied(&mut self) -> Result<(Option<String>, Option<Tie>)> {
        self.start_with(true)
    }

    fn start_with(&mut self, tied: bool) -> Result<(Option<String>, Option<Tie>)> {
        if self.running() {
            return Ok((None, None));
        }
        // (a run just stopped by other means than `stop` may still be removing its sockets)
        crate::runner::wait_gone(&self.dir, Duration::from_secs(10));
        // a suspended machine is resumed: its saved command line, with the ports it had (suspend.rs)
        let saved = crate::suspend::saved(self);
        if let Some(s) = &saved {
            return self.resume_with(s, tied);
        }
        crate::suspend::tidy(self);
        // what cannot work is said here, by the program the user started, before anything runs
        let mut ends = Endpoints::new(&self.run_dir());
        let plan = crate::qemu::plan(self, &mut ends)?;
        let mut notes = self.allocate_ports()?;
        // a stick Anthem built for other settings than the machine has now (engine.rs): said, not refused -
        // the machine starts, with the drivers of the stick it has
        let built = &self.meta["stick"]["switches"];
        let wanted: serde_json::Map<String, Value> =
            crate::engine::stick_switches(self.settings()).into_iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
        notes.extend(self.macos().note_before_start(&self.id));
        if built.is_object() && *built != Value::Object(wanted) {
            notes.push(format!(
                "The stick was built for other settings than the machine has now: anthem stick {} build makes it anew.",
                self.id
            ));
        }
        // the host's devices last: polkit asks for a password here (passthrough.rs)
        let ram = crate::suspend::memory(&plan.args).unwrap_or(0);
        let held = self.take_devices(ram, &mut notes)?;
        self.meta["started"] = json!(now());
        self.save()?;
        // (with a PCI device QEMU locks all of the guest's RAM before it answers)
        let patience = Duration::from_secs(60 + if self.meta["pci"].as_array().is_some_and(|p| !p.is_empty()) { ram >> 29 } else { 0 });
        let tie = self.spawn_run(&notes, tied, patience, held, &|m| m.qemu_answers())?;
        Ok(((!notes.is_empty()).then(|| notes.join("\n")), tie))
    }

    /// The host's PCI and USB devices the machine has, taken from the host for the run about to start.
    pub(crate) fn take_devices(&mut self, ram: u64, notes: &mut Vec<String>) -> Result<Option<Held>> {
        #[cfg(target_os = "linux")]
        return crate::passthrough::prepare(&crate::hostdev::Host::default(), self, ram, notes);
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (ram, notes);
            Ok(None)
        }
    }

    /// A suspended machine's start: the run reads its state back (suspend::incoming); this returns once the guest
    /// goes on, or with why it did not (its saved state is kept then).
    fn resume_with(&mut self, saved: &Value, tied: bool) -> Result<(Option<String>, Option<Tie>)> {
        self.check_base()?;
        let mut notes = crate::suspend::check(self, saved)?;
        crate::suspend::resume_plan(saved)?;
        notes.push(format!("Resumed: it was suspended {}", crate::suspend::ago(saved["saved"].as_f64().unwrap_or(0.0))));
        self.meta["resumed"] = json!(now());
        self.save()?;
        let patience = Duration::from_secs(120 + 60 * (saved["memory"].as_u64().unwrap_or(0) >> 31));
        let tie = self.spawn_run(&notes, tied, patience, None, &|m| !m.suspended() && m.qemu_answers())?;
        Ok((Some(notes.join("\n")), tie))
    }

    /// Starts the machine's run, detached, and waits until `ready` says so or the run has ended (its last words are
    /// the error then).
    fn spawn_run(
        &self,
        notes: &[String],
        tied: bool,
        patience: Duration,
        held: Option<Held>,
        ready: &dyn Fn(&Machine) -> bool,
    ) -> Result<Option<Tie>> {
        let run = self.run_dir();
        let _ = std::fs::remove_dir_all(&run);
        std::fs::create_dir_all(&run)?;
        let log_path = self.dir.join("launch.log");
        let mut log = std::fs::File::create(&log_path)?;
        for n in notes {
            use std::io::Write;
            writeln!(log, "{n}")?;
        }
        let mut cmd = crate::detach::command(&paths::cli(), &["run", &self.id], &format!("anthem machine {}", self.id));
        cmd.stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log).current_dir(&self.dir);
        if tied {
            cmd.stdin(Stdio::piped()).env("ANTHEM_TIED", "1");
        } else {
            cmd.env_remove("ANTHEM_TIED");
        }
        #[cfg(target_os = "linux")]
        if let Some(h) = &held {
            h.hand_to(&mut cmd);
        }
        let mut child = crate::detach::spawn(&mut cmd).with_context(|| format!("starting {}", paths::cli().display()))?;
        // (the run has them now: its end must be theirs)
        drop(held);
        let tie = child.stdin.take().map(Tie);
        let until = Instant::now() + patience;
        while !ready(self) {
            if child.try_wait()?.is_some() || Instant::now() > until {
                let _ = child.kill();
                let text = String::from_utf8_lossy(&tail(&log_path, 2000)).trim().to_string();
                let why = text.lines().last().unwrap_or("no reason given");
                if self.suspended() {
                    bail!("the machine did not resume: {why} (its saved state is kept)");
                }
                bail!("the machine did not start: {why}");
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        Ok(tie)
    }

    /// The disk under an overlay has to be the one the machine was made from: on another one, in its place under the same
    /// name, its macOS would be damaged at the first start. (Machines made before the id was kept have none.)
    pub fn check_base(&self) -> Result<()> {
        let how = &self.meta["disk"];
        let Some(base) = how["base"].as_str().filter(|_| how["from"] == "overlay").map(Path::new) else { return Ok(()) };
        if !base.is_file() {
            bail!("the disk this machine was made from is gone: {}. Without it the machine can't start; put it back if you still have it. Nothing of the machine was changed", base.display());
        }
        if how["base_id"].as_str().is_some_and(|id| disk_id(base).as_deref() != Some(id)) {
            bail!(
                "{} is not the disk this machine was made from (macOS was set up again in its place?). The machine was not started, since that would damage \
                 its macOS. It starts again when the old disk is back; if that is gone, make a new machine and delete this one",
                base.display()
            );
        }
        Ok(())
    }

    /// Pulls the plug: QEMU is told to quit. What the guest had not written to its disk is lost.
    pub fn stop(&self) -> Result<()> {
        let _ = std::fs::write(self.run_dir().join(crate::runner::STOPPING), b"");
        // first on the monitor that is nobody's: the others have a client each for as long as the machine runs
        // (the run, the adb link), and QEMU answers a second one on such a monitor only when the first has gone
        if let Some(e) = self.endpoints().find("qmp") {
            let _ = ask(&e, "quit", Value::Null);
        }
        for e in self.endpoints().all_qmp() {
            let _ = ask(&e, "quit", Value::Null);
        }
        for _ in 0..50 {
            if !self.running() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        // ... and its run has ended: it removes its sockets last, and a start right after this
        // must not lose its own to that
        if !crate::runner::wait_gone(&self.dir, Duration::from_secs(10)) {
            bail!("the machine's run did not end; its process is in {}", crate::runner::owner_file(&self.dir).display());
        }
        Ok(())
    }

    /// Holds the guest still, or lets it go on.
    pub fn pause(&self, on: bool) -> Result<()> {
        self.qmp(if on { "stop" } else { "cont" }, Value::Null).map(|_| ())
    }

    pub fn delete(self) -> Result<()> {
        if self.running() {
            bail!("switch it off first");
        }
        let run = self.run_dir();
        if !run.starts_with(&self.dir) {
            let _ = std::fs::remove_dir_all(run);
        }
        std::fs::remove_dir_all(&self.dir)?;
        Ok(())
    }

    // ---- looking in

    /// The builds of macOS its disk and its stick are of, and the one its stick is to be made from.
    pub fn macos(&self) -> crate::versions::Macos {
        crate::versions::Macos::of(self, true)
    }

    /// The channel its macOS came from; None: from a checkout or a disk image of the user's.
    pub fn channel(&self) -> Option<&'static str> {
        use crate::release::channel::Channel;
        let by_disk = self.meta["disk"]["macos"].as_str().and_then(Channel::of_build);
        by_disk.or_else(|| Channel::of_file(Path::new(self.meta["installer"].as_str()?))).map(Channel::id)
    }

    pub fn summary(&self) -> Value {
        let set = self.settings();
        json!({"cpus": crate::settings::text(set, "cpus"), "memory": crate::settings::text(set, "memory"),
               "id": self.id, "name": self.name(), "kind": self.meta["kind"], "created": self.meta["created"], "channel": self.channel(),
               "started": self.meta["started"], "state": self.state(),
               "macos": crate::versions::Macos::of(self, false).json()})
    }

    /// What it is and what it is doing.
    pub fn status(&self) -> Value {
        let state = self.state();
        let run = self.run_dir();
        let set = self.settings();
        let size = |p: &Path| std::fs::metadata(p).map(|m| json!(m.len())).unwrap_or(Value::Null);
        let mut v = json!({
            "id": self.id, "name": self.name(), "kind": self.meta["kind"], "state": state,
            "created": self.meta["created"], "started": self.meta["started"], "macos": self.macos().json(), "channel": self.channel(),
            "folder": self.dir, "run_folder": run,
            "disk": {"file": self.disk(), "bytes": size(&self.disk()), "from": self.meta["disk"]["from"], "base": self.meta["disk"]["base"],
                     "virtual_bytes": vdisk::virtual_size(&self.disk()), "guest_pending": vdisk::pending(self)},
            "stick": {"file": self.stick(), "bytes": size(&self.stick()), "starts_from": self.boot_stick(), "writable": settings::on(self.settings(), "stick_writable")},
            "settings": settings::CATALOGUE.iter().map(|s| (s.key.to_string(), json!(settings::text(set, s.key)))).collect::<serde_json::Map<_, _>>(),
            "changed": set.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()).unwrap_or_default(),
        });
        if settings::on(set, "adb") {
            v["adb"] = json!({"port": self.meta["adb_port"], "connect": format!("adb connect 127.0.0.1:{}", self.meta["adb_port"].as_u64().unwrap_or(0)),
                              "net_port": self.meta["adb_net_port"]});
        }
        if settings::on(set, "vsock") {
            v["vsock_cid"] = self.meta["vsock_cid"].clone();
        }
        for what in ["pci", "usb"] {
            v[what] = json!(self.meta[what].as_array().cloned().unwrap_or_default());
        }
        if let Some(l) = crate::laptop::seen(self) {
            v["laptop"] = l;
        }
        if let Some(s) = crate::suspend::status(self) {
            v["suspended"] = s;
        }
        let qemu_pid = std::fs::read(run.join(crate::runner::STATE_FILE))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .filter(|_| state != "off" && state != "suspended")
            .and_then(|st| st["qemu_pid"].as_u64())
            .map(|p| p as u32);
        v["priority"] = crate::priority::status(set, qemu_pid);
        let running = state != "off" && state != "suspended";
        if !running {
            v["graphics"] = crate::graphics::status(self, None);
        }
        if running {
            v["cannot_suspend"] = json!(crate::suspend::blocked(self));
            let ends = self.endpoints();
            let mut sockets = serde_json::Map::new();
            for name in ["qmp", "vnc", "serial", "gdb"] {
                if let Some(crate::qmp::Endpoint::Unix(p)) = ends.find(name) {
                    sockets.insert(name.to_string(), json!(p));
                }
            }
            v["sockets"] = Value::Object(sockets);
            v["graphics"] = crate::graphics::status(self, Some(&Value::Null));
            v["logs"] = json!({"serial": run.join("serial.log"), "qemu": run.join("qemu.err"), "launch": self.dir.join("launch.log")});
            if let Ok(st) = std::fs::read(run.join(crate::runner::STATE_FILE)) {
                if let Ok(st) = serde_json::from_slice::<Value>(&st) {
                    v["graphics"] = crate::graphics::status(self, Some(&st));
                    v["run"] = st;
                }
            }
            // what was done in the guest after it started (guest.rs)
            if let Some(g) = std::fs::read(run.join(crate::guest::STATE_FILE)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
                v["guest"] = g;
            }
            // how the adb line is, as the run that holds it wrote it down (adblink.rs)
            if let Some(link) = crate::adblink::state(&run).filter(|_| v["adb"].is_object()) {
                v["adb"]["link"] = link;
            }
        }
        v
    }

    /// The end of one of its logs: "serial" (the kernel's console), "qemu" (what QEMU said),
    /// "launch" (what its last start said).
    pub fn log(&self, which: &str, bytes: u64) -> Result<String> {
        let file = match which {
            "serial" => self.run_dir().join("serial.log"),
            "qemu" => self.run_dir().join("qemu.err"),
            "launch" => self.dir.join("launch.log"),
            _ => bail!("the logs are serial, qemu and launch, not \"{which}\""),
        };
        Ok(String::from_utf8_lossy(&tail(&file, bytes)).replace('\r', ""))
    }
}

/// (the longest socket name has 26 characters with its separator; a socket's path may have 107
/// on Linux): the machine's own "run"; the temporary folder; /tmp; and there under a short name
/// made from the id, for a machine with a long one.
fn run_dir_among(own: PathBuf, temp: &Path, user: &str, id: &str) -> PathBuf {
    let fits = |p: &Path| p.as_os_str().len() + 26 < 100;
    if fits(&own) {
        return own;
    }
    let named = format!("anthem-{user}");
    // (FNV-1a: the same for every build of this program, which the launcher and a machine's run both ask)
    let short = format!("{:016x}", id.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)));
    let tmp = Path::new("/tmp");
    [temp.join(&named).join(id), tmp.join(&named).join(id), tmp.join(&named).join(&short)]
        .into_iter()
        .find(|p| fits(p))
        .unwrap_or_else(|| tmp.join(&named).join(&short))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogues_default_is_refused_too_where_its_driver_is_missing() {
        let system = json!({"drivers": ["AnathemaEM", "AnathemaHDA"], "defaults": {"disk_bus": "nvme", "nic": "e1000e", "adb": "off"}});
        for (k, v) in [("disk_bus", json!("virtio")), ("nic", json!("virtio")), ("adb", json!(true)), ("nic", json!("aqc113"))] {
            assert!(checked_for(&system, k, &v).unwrap_err().to_string().contains("no driver"), "{k}={v}");
        }
        for (k, v) in [("disk_bus", json!("default")), ("disk_bus", json!("")), ("adb", Value::Null), ("vsock", json!(false)), ("wifi", json!("off"))] {
            assert_eq!(checked_for(&system, k, &v).unwrap(), None, "{k}={v}");
        }
        assert_eq!(checked_for(&system, "disk_bus", &json!("nvme")).unwrap(), Some(json!("nvme")));
        assert_eq!(checked_for(&Value::Null, "disk_bus", &json!("virtio")).unwrap(), None);
    }

    #[test]
    fn a_copy_whatever_the_file_system() {
        // (the temporary folder is tmpfs here, without reflinks: the plain copy; a reflink on btrfs and XFS)
        let d = std::env::temp_dir().join(format!("anthem-clone-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let data: Vec<u8> = (0..300_000u32).map(|i| (i * 7) as u8).collect();
        std::fs::write(d.join("a.img"), &data).unwrap();
        let how = clone_file(&d.join("a.img"), &d.join("b.img")).unwrap();
        assert_eq!(std::fs::read(d.join("b.img")).unwrap(), data, "{how:?}");
        assert!(!d.join("b.part").exists());
        assert!(clone_file(&d.join("none.img"), &d.join("c.img")).is_err() && !d.join("c.img").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn socket_paths_stay_short() {
        let deep = PathBuf::from("/home/someone/a/very/deep/place/for/the/work/folder/of/anthem/machines/my-desktop-with-a-long-name/run");
        assert_eq!(
            run_dir_among(PathBuf::from("/w/machines/dev/run"), Path::new("/tmp"), "someone", "dev"),
            PathBuf::from("/w/machines/dev/run")
        );
        assert_eq!(
            run_dir_among(deep.clone(), Path::new("/tmp"), "someone", "my-desktop-with-a-long-name"),
            PathBuf::from("/tmp/anthem-someone/my-desktop-with-a-long-name")
        );
        let long = "a".repeat(70);
        let d = run_dir_among(deep.clone(), Path::new("/tmp"), "someone", &long);
        assert!(d.starts_with("/tmp/anthem-someone") && d.as_os_str().len() + 26 < 100, "{}", d.display());
        assert_eq!(d, run_dir_among(deep, Path::new("/tmp"), "someone", &long));
    }

    #[test]
    fn a_folder_being_made_is_no_machine_yet() {
        let w = std::env::temp_dir().join(format!("anthem-half-{}", std::process::id()));
        std::fs::create_dir_all(w.join("machines/half-made")).unwrap();
        std::env::set_var("ANTHEM_WORK", &w);
        // (this once went round for ever: open -> list -> open)
        assert!(Machine::list().is_empty());
        assert!(Machine::open("half-made").is_err());
        let _ = std::fs::remove_dir_all(&w);
    }

    #[test]
    fn ids_are_made_from_names() {
        std::env::set_var("ANTHEM_WORK", std::env::temp_dir().join(format!("anthem-slug-{}", std::process::id())));
        assert_eq!(slug("My Desktop (27.3)"), "my-desktop-27-3");
        assert_eq!(slug("  "), "machine");
        assert!(valid_id("my-desktop-27-3") && !valid_id("My Desktop") && !valid_id(""));
    }
}
