//! Suspending a machine (`anthem suspend ID`): the guest's whole state - its memory, its processors, every device - is
//! saved to a file in the machine's folder and its QEMU ends, so that it holds no processor and no memory of this
//! computer. Resuming (`anthem resume ID`, or a start): a QEMU with the same command line reads the state back, and
//! the guest goes on where it was - its screen, its programs, what was typed. `pause` is the light one: QEMU holds
//! the guest still and keeps its memory, nothing is written.
//!
//! The machine's folder `suspend/`:
//! - `state.mig`: QEMU's migration stream. With mapped-ram (QEMU 9 on) the guest's memory is at fixed places in it:
//!   a file as large as the memory, with holes where it was never written.
//! - `stick.qcow2`, `disk.qcow2`: what the guest had written to a drive whose writes QEMU kept in a temporary file only
//!   (the stick without stick_writable, the disk with disk_writes=discard, both `snapshot=on`). That file goes with
//!   its QEMU, so before the state is saved its contents are copied here, as an overlay on the drive's image; the
//!   resumed QEMU writes on in it instead, and it goes when that run ends without another suspend.
//! - `saved.json`, written last (a suspend that did not finish leaves nothing that looks suspended): when, QEMU's
//!   program, the command line to resume with (the run's own, word for word, but for the drives above), and how the
//!   files the guest's disks are in were then (size, time, inode, first bytes). The saved guest believes its disks are
//!   as they were: one written to in between would be damaged, so a resume refuses it.
//!
//! A run writes its command line to `run/plan.json` (`write_plan`): suspend reads what QEMU was really started with,
//! not what the settings say now (a setting changed while it runs is for its next start, and that stays so).

use crate::machine::{now, Machine};
use crate::qemu::Plan;
use crate::qmp::Qmp;
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const DIR: &str = "suspend";
pub const SAVED: &str = "saved.json";
pub const STATE: &str = "state.mig";
/// In the run folder while a suspend is under way (`Machine::state`: "suspending").
pub const SUSPENDING: &str = "suspending";
/// In the run folder: the command line its QEMU was started with.
pub const PLAN: &str = "plan.json";

/// The drives whose writes QEMU keeps in a temporary file (`snapshot=on`), by their id, and the overlay each gets.
const TEMPORARY: [(&str, &str); 2] = [("stick", "stick.qcow2"), ("target", "disk.qcow2")];

pub fn dir(m: &Machine) -> PathBuf {
    m.dir.join(DIR)
}

/// What was saved, for a suspended machine.
pub fn saved(m: &Machine) -> Option<Value> {
    std::fs::read(dir(m).join(SAVED)).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

pub fn is_suspended(m: &Machine) -> bool {
    dir(m).join(SAVED).is_file()
}

/// The run's command line, for a suspend later (and for `anthem status`).
pub fn write_plan(run: &Path, plan: &Plan) -> Result<()> {
    let v = json!({"program": plan.program, "own": plan.own, "args": plan.args, "vnc": plan.vnc, "env": plan.env,
                   "virtiofsd": plan.virtiofsd.is_some(), "native": plan.native, "screen": plan.screen});
    std::fs::write(run.join(PLAN), serde_json::to_vec_pretty(&v)?)?;
    Ok(())
}

/// What a resumed run starts: the suspended QEMU's command line, its drives' temporary files replaced by the
/// overlays they were saved to, and waiting for its state (`-incoming defer`: the capabilities are set first).
pub fn resume_plan(saved: &Value) -> Result<Plan> {
    let words = |v: &Value| -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|w| w.as_str().map(str::to_string)).collect() };
    let mut args = words(&saved["args"]);
    if args.is_empty() {
        bail!("the saved state has no command line to resume with ({} is damaged)", SAVED);
    }
    args.extend(["-incoming".to_string(), "defer".to_string()]);
    let env = saved["env"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| Some((p[0].as_str()?.to_string(), p[1].as_str()?.to_string())))
        .collect();
    Ok(Plan {
        program: PathBuf::from(saved["program"].as_str().unwrap_or_default()),
        own: saved["own"].as_bool().unwrap_or(true),
        args,
        virtiofsd: None,
        vnc: words(&saved["vnc"]),
        env,
        // (screen=native: the run serves the VNC sockets from the D-Bus display again)
        native: saved["native"].as_bool().unwrap_or(false),
        screen: saved["screen"].as_str().unwrap_or("as when it was suspended").to_string(),
        gpu_why: None,
    })
}

// ---- the command line

/// A `-drive` value's options, its doubled commas taken as one in a value.
fn options(drive: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut part = String::new();
    let mut chars = drive.chars().peekable();
    let mut push = |part: &mut String| {
        let p = std::mem::take(part);
        let (k, v) = p.split_once('=').unwrap_or((&p, ""));
        out.push((k.to_string(), v.to_string()));
    };
    while let Some(c) = chars.next() {
        if c == ',' {
            if chars.peek() == Some(&',') {
                chars.next();
                part.push(',');
            } else {
                push(&mut part);
            }
        } else {
            part.push(c);
        }
    }
    push(&mut part);
    out
}

/// The drives of a command line whose writes go to a temporary file: (index of the value, id, image, format).
fn temporary_drives(args: &[String]) -> Vec<(usize, String, PathBuf, String)> {
    let mut out = Vec::new();
    for i in 1..args.len() {
        if args[i - 1] != "-drive" {
            continue;
        }
        let o = options(&args[i]);
        let get = |k: &str| o.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone());
        let (Some(id), Some(file)) = (get("id"), get("file")) else { continue };
        if get("snapshot").as_deref() == Some("on") && TEMPORARY.iter().any(|(t, _)| *t == id) {
            out.push((i, id, PathBuf::from(file), get("format").unwrap_or_else(|| "raw".into())));
        }
    }
    out
}

/// The command line a resume starts with: each temporary drive is its overlay now, written to.
fn with_overlays(args: &[String], overlays: &[(usize, String, PathBuf)]) -> Vec<String> {
    let mut a = args.to_vec();
    for (i, id, file) in overlays {
        a[*i] = format!("file={},format=qcow2,if=none,id={id}", file.to_string_lossy().replace(',', ",,"));
    }
    a
}

/// Devices that cannot be saved, or would come back without their state, by a word of the command line; why.
pub fn unsaveable(args: &[String]) -> Vec<String> {
    blockers(args).into_iter().map(|(_, why)| why).collect()
}

/// What keeps a running machine from being suspended, a word for each ("3d", "share", "wifi", "nic", "pci"), so that
/// a window can say it before it is tried. (A USB device of the host does too: `suspend` asks QEMU for those.)
pub fn blocked(m: &Machine) -> Vec<&'static str> {
    let Ok(plan) = run_plan(&m.run_dir()) else { return Vec::new() };
    blockers(&words_of(&plan)).into_iter().map(|(what, _)| what).collect()
}

fn blockers(args: &[String]) -> Vec<(&'static str, String)> {
    let mut why = Vec::new();
    let has = |p: &dyn Fn(&str) -> bool| args.iter().any(|a| p(a));
    if has(&|a| a.starts_with("virtio-vga-gl") || a.starts_with("virtio-gpu-gl")) {
        why.push(("3d", "its 3D graphics (gpu=virtio-3d): QEMU cannot save virgl's state. gpu=virtio".to_string()));
    }
    if has(&|a| a.starts_with("vhost-user-fs-pci")) {
        why.push(("share", "its shared folder (share=...): what the guest has open there is virtiofsd's, which is not saved. share=".to_string()));
    }
    // (Anthem's QEMU saves its AX200 family with the access points since the fork's anthem/suspend-state; its other
    // Wi-Fi models, which only qemu_args adds, keep no state)
    if has(&|a| ["iwl-9", "mt7921", "wcn6855"].iter().any(|m| a.starts_with(m))) {
        why.push(("wifi", "an emulated Wi-Fi card other than the AX200 family: QEMU keeps no state of it".to_string()));
    }
    if has(&|a| a.starts_with("usb-rtl815") || a.starts_with("usb-ax88179")) {
        why.push(("nic", "its USB network adapter (nic=...): QEMU cannot save it. Another nic".to_string()));
    }
    if has(&|a| a.starts_with("vfio-pci")) {
        why.push(("pci", "a device of this computer passed through (PCI passthrough, vfio-pci)".to_string()));
    }
    why
}

fn size_of(text: &str) -> Option<u64> {
    let t = text.trim();
    let (n, unit) = t.find(|c: char| !c.is_ascii_digit()).map(|i| t.split_at(i)).unwrap_or((t, "M"));
    let n: u64 = n.parse().ok()?;
    let shift = match unit.trim_start_matches('=').to_ascii_uppercase().trim_end_matches('B') {
        "" | "M" => 20,
        "K" => 10,
        "G" => 30,
        "T" => 40,
        _ => return None,
    };
    Some(n << shift)
}

/// The guest's memory in bytes, from `-m`.
pub(crate) fn memory(args: &[String]) -> Option<u64> {
    let i = args.iter().position(|a| a == "-m")?;
    let v = args.get(i + 1)?;
    size_of(v.split(',').next().unwrap_or(v).trim_start_matches("size="))
}

// ---- the files the saved guest's disks are in

/// Size, time and first bytes of a file: what it was when the guest was saved.
fn fingerprint(p: &Path) -> Value {
    let Ok(md) = std::fs::metadata(p) else { return json!({"file": p, "missing": true}) };
    #[cfg(unix)]
    let (inode, ns) = {
        use std::os::unix::fs::MetadataExt;
        (md.ino(), md.mtime() as i128 * 1_000_000_000 + md.mtime_nsec() as i128)
    };
    #[cfg(not(unix))]
    let (inode, ns) =
        (0u64, md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos() as i128).unwrap_or(0));
    // (a qcow2's header and first tables: where its sizes and dirty bits are)
    let mut head = vec![0u8; 64 * 1024];
    let n = std::fs::File::open(p).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    let hash = head[..n].iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3));
    json!({"file": p, "bytes": md.len(), "modified_ns": ns.to_string(), "inode": inode, "head": format!("{hash:016x}")})
}

/// The files a saved guest needs unchanged: every writable drive's file and what it is made from, its UEFI variables.
fn watched(args: &[String]) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    for i in 1..args.len() {
        if args[i - 1] != "-drive" {
            continue;
        }
        let o = options(&args[i]);
        if let Some((_, f)) = o.iter().find(|(k, _)| k == "file") {
            let readonly = o.iter().any(|(k, v)| k == "readonly" && v == "on");
            if !readonly {
                files.push(PathBuf::from(f));
            }
        }
    }
    // what an overlay or a linked disk is made from
    let mut more = Vec::new();
    for f in &files {
        if let Ok(real) = std::fs::canonicalize(f) {
            if real != *f {
                more.push(real.clone());
            }
            more.extend(backing_chain(&real));
        }
    }
    for f in more {
        if !files.contains(&f) {
            files.push(f);
        }
    }
    files
}

/// The images under a qcow2 (its backing file, and that one's), as qemu-img names them.
fn backing_chain(image: &Path) -> Vec<PathBuf> {
    let Ok(img) = crate::machine::qemu_img() else { return Vec::new() };
    let Ok(out) = std::process::Command::new(img).args(["info", "--output=json", "--backing-chain", "-U"]).arg(image).output() else {
        return Vec::new();
    };
    let v: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
    v.as_array().into_iter().flatten().skip(1).filter_map(|i| i["filename"].as_str().map(PathBuf::from)).collect()
}

/// The files that are not as they were when the machine was suspended, each said with how.
pub fn changed_files(saved: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for f in saved["files"].as_array().into_iter().flatten() {
        let p = PathBuf::from(f["file"].as_str().unwrap_or_default());
        let now = fingerprint(&p);
        if now["missing"] == true && f["missing"] == true {
            continue;
        } else if now["missing"] == true {
            out.push(format!("{} is gone", p.display()));
        } else if f["missing"] == true {
            out.push(format!("{} is there now", p.display()));
        } else if now["bytes"] != f["bytes"] || now["head"] != f["head"] {
            out.push(format!("{} was written to", p.display()));
        } else if now["modified_ns"] != f["modified_ns"] || now["inode"] != f["inode"] {
            out.push(format!("{} was replaced or touched", p.display()));
        }
    }
    out
}

/// Before a resume: what is not as it was (refused) and what the user should know.
pub fn check(m: &Machine, saved: &Value) -> Result<Vec<String>> {
    let changed = changed_files(saved);
    if !changed.is_empty() {
        bail!(
            "the machine's disks are not as they were when it was suspended, and the saved guest would damage them: {}. \
             The saved state is kept; anthem stop {} --discard throws it away",
            changed.join("; "),
            m.id
        );
    }
    let program = Path::new(saved["program"].as_str().unwrap_or_default());
    if !program.is_file() {
        bail!("the QEMU it was suspended with is gone ({}): it is the one that can read its state back", program.display());
    }
    let state = Path::new(saved["state_file"].as_str().unwrap_or_default());
    if !state.is_file() {
        bail!("its saved state {} is gone", state.display());
    }
    let mut notes = Vec::new();
    let q = fingerprint(program);
    if q["bytes"] != saved["qemu"]["bytes"] || q["modified_ns"] != saved["qemu"]["modified_ns"] {
        notes.push(format!(
            "QEMU ({}) was built anew since the machine was suspended: a QEMU of the same version reads the state back",
            program.display()
        ));
    }
    Ok(notes)
}

// ---- suspending

fn qemu_said(e: anyhow::Error, what: &str) -> anyhow::Error {
    anyhow!("{what}: {e:#}")
}

/// Waits for a block job to conclude; its error, if it had one.
fn job_done(q: &mut Qmp, id: &str, limit: Duration) -> Result<()> {
    let until = Instant::now() + limit;
    loop {
        let jobs = q.cmd("query-jobs", Value::Null)?;
        let job = jobs.as_array().into_iter().flatten().find(|j| j["id"] == id).cloned();
        match job {
            None => bail!("the copy {id} is gone"),
            Some(j) if j["status"] == "concluded" || j["status"] == "null" => {
                let _ = q.cmd("job-dismiss", json!({"id": id}));
                if let Some(e) = j["error"].as_str() {
                    bail!("{e}");
                }
                return Ok(());
            }
            Some(_) if Instant::now() > until => {
                let _ = q.cmd("job-cancel", json!({"id": id}));
                bail!("it took longer than {} s", limit.as_secs());
            }
            Some(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// A temporary drive's contents (what the guest wrote since the start) into its overlay, with the guest held still.
fn keep_temporary(q: &mut Qmp, id: &str, image: &Path, format: &str, overlay: &Path) -> Result<()> {
    let img = crate::machine::qemu_img()?;
    let out =
        std::process::Command::new(&img).args(["create", "-q", "-f", "qcow2", "-F", format, "-b"]).arg(image).arg(overlay).output()?;
    if !out.status.success() {
        bail!("qemu-img could not make {}: {}", overlay.display(), String::from_utf8_lossy(&out.stderr).trim());
    }
    let node = format!("anthem-keep-{id}");
    q.cmd("blockdev-add", json!({"driver": "qcow2", "node-name": node, "file": {"driver": "file", "filename": overlay}, "backing": null}))?;
    // sync=top: only what the temporary file holds; the rest the overlay reads from the image, as the drive did
    let copied = q
        .cmd("blockdev-backup", json!({"job-id": node, "device": id, "target": node, "sync": "top", "auto-dismiss": false}))
        .and_then(|_| job_done(q, &node, Duration::from_secs(1800)));
    let _ = q.cmd("blockdev-del", json!({"node-name": node}));
    copied
}

/// Migration's capabilities for a file: mapped-ram where this QEMU has it (with multifd: several threads write it).
fn capabilities(q: &mut Qmp) -> Result<(Value, Value)> {
    let have = q.cmd("query-migrate-capabilities", Value::Null)?;
    let has = |c: &str| have.as_array().into_iter().flatten().any(|x| x["capability"] == c);
    let mut caps = Vec::new();
    let mut params = json!({"max-bandwidth": 64u64 << 30});
    if has("mapped-ram") {
        caps.push(json!({"capability": "mapped-ram", "state": true}));
        if has("multifd") {
            caps.push(json!({"capability": "multifd", "state": true}));
            params["multifd-channels"] = json!(4);
        }
    }
    Ok((json!(caps), params))
}

fn file_channel(file: &Path) -> Value {
    json!([{"channel-type": "main", "addr": {"transport": "file", "filename": file, "offset": 0}}])
}

/// Waits until a migration (out or in) has completed; its error when it failed.
fn migrated(q: &mut Qmp, limit: Duration, alive: &mut dyn FnMut() -> bool, say: &mut dyn FnMut(&str)) -> Result<()> {
    let until = Instant::now() + limit;
    let mut told = Instant::now();
    loop {
        if !alive() {
            bail!("QEMU ended");
        }
        let v = q.cmd("query-migrate", Value::Null)?;
        match v["status"].as_str().unwrap_or("") {
            "completed" => return Ok(()),
            "failed" | "cancelled" => bail!("{}", v["error-desc"].as_str().unwrap_or("QEMU did not say why")),
            _ if Instant::now() > until => {
                let _ = q.cmd("migrate_cancel", Value::Null);
                bail!("it took longer than {} s", limit.as_secs());
            }
            _ => {
                if told.elapsed() > Duration::from_secs(5) {
                    told = Instant::now();
                    let ram = &v["ram"];
                    if let (Some(done), Some(total)) = (ram["transferred"].as_u64(), ram["total"].as_u64()) {
                        say(&format!("  {} of {} MiB", done >> 20, total >> 20));
                    }
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

/// The time a guest of this much memory may take to be written or read: a minute, and a minute more per 2 GiB.
fn patience(bytes: u64) -> Duration {
    Duration::from_secs(60 + 60 * (bytes >> 31))
}

#[cfg(unix)]
// (statvfs's fields are u64 on Linux x86-64, narrower elsewhere)
#[allow(clippy::unnecessary_cast)]
fn free_bytes(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0).then(|| s.f_bavail as u64 * s.f_frsize as u64)
}

#[cfg(not(unix))]
fn free_bytes(_: &Path) -> Option<u64> {
    None
}

/// In the run folder: a suspend asked of the run (`suspend`), what it says as it goes, and how it ended.
pub const REQUEST: &str = "suspend.request";
pub const LOG: &str = "suspend.log";
pub const RESULT: &str = "suspend.result";

fn run_plan(run: &Path) -> Result<Value> {
    std::fs::read(run.join(PLAN)).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or_else(|| {
        anyhow!("its run did not write down its command line (an Anthem from before suspend started it): stop it and start it again, then suspend")
    })
}

fn words_of(plan: &Value) -> Vec<String> {
    plan["args"].as_array().into_iter().flatten().filter_map(|w| w.as_str().map(str::to_string)).collect()
}

/// Saves the running machine's whole state into its folder and ends its QEMU. Nothing is lost when it fails: the
/// machine goes on as it was (held still, if it was).
///
/// The work is done by the machine's run (`save_in_run`), which lives as long as its QEMU: this program asks for it
/// and follows what it says. A window closed or a terminal gone in the middle does not leave the guest held still.
pub fn suspend(m: &Machine, say: &mut dyn FnMut(&str)) -> Result<()> {
    if !m.running() {
        bail!(if is_suspended(m) { "it is suspended already" } else { "it is switched off: there is nothing to suspend" });
    }
    let run = m.run_dir();
    let args = words_of(&run_plan(&run)?);
    let no = unsaveable(&args);
    let usb = crate::passthrough::connected_usb(m);
    if no.is_empty() && !usb.is_empty() {
        bail!("it cannot be suspended with a USB device of the host attached ({}): detach it first", usb.join(", "));
    }
    if !no.is_empty() {
        bail!(
            "it cannot be suspended with {}. Set that with the machine off (anthem set {} ...): it is there from its next start. \
             anthem pause {} on holds it still meanwhile",
            no.join("; "),
            m.id,
            m.id
        );
    }
    let mem = memory(&args).unwrap_or(0);
    let d = dir(m);
    std::fs::create_dir_all(&d)?;
    if let Some(free) = free_bytes(&d) {
        let need = mem + (1 << 30);
        if free < need {
            bail!("its state takes up to {} GiB, and {} has {} GiB free", need >> 30, d.display(), free >> 30);
        }
    }
    if run.join(SUSPENDING).exists() || run.join(REQUEST).exists() {
        bail!("it is being suspended just now");
    }
    for f in [LOG, RESULT] {
        let _ = std::fs::remove_file(run.join(f));
    }
    std::fs::write(run.join(REQUEST), now().to_string())?;
    let asked = Instant::now();
    // what the run says, as it says it, until it says how it ended (or has ended itself)
    let mut told = 0usize;
    let mut follow = |say: &mut dyn FnMut(&str)| {
        let text = std::fs::read_to_string(run.join(LOG)).unwrap_or_default();
        let whole = text.rfind('\n').map(|i| i + 1).unwrap_or(0);
        if whole > told {
            for l in text[told..whole].lines() {
                say(l);
            }
            told = whole;
        }
    };
    let until = Instant::now() + Duration::from_secs(3600);
    loop {
        std::thread::sleep(Duration::from_millis(150));
        follow(say);
        if let Some(r) = std::fs::read(run.join(RESULT)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
            follow(say);
            if r["ok"] == true {
                // (its run ends with its QEMU)
                crate::runner::wait_gone(&m.dir, Duration::from_secs(15));
                return Ok(());
            }
            bail!("{}", r["error"].as_str().unwrap_or("the machine was not suspended"));
        }
        if !crate::runner::run_lives(&m.dir) {
            follow(say);
            if is_suspended(m) {
                return Ok(());
            }
            bail!("its run ended before the suspend was done (its log: anthem logs {} launch)", m.id);
        }
        if Instant::now() > until {
            bail!("the suspend has not ended after an hour; it goes on in the machine's run");
        }
        // (the run takes a request up within a second)
        if run.join(REQUEST).exists() && asked.elapsed() > Duration::from_secs(10) {
            let _ = std::fs::remove_file(run.join(REQUEST));
            bail!("the machine's run did not take the suspend up");
        }
    }
}

/// In the run, asked for by `suspend` (a file in the run folder): the guest held still, its temporary drives copied,
/// its state saved, `saved.json` written, and its QEMU told to quit. `say` goes to the asking program.
/// When it fails, the guest goes on as it was and nothing of the attempt is left.
pub(crate) fn save_in_run(m: &Machine, monitor: &crate::qmp::Endpoint, say: &mut dyn FnMut(&str)) -> Result<()> {
    let run = m.run_dir();
    let plan = run_plan(&run)?;
    let args = words_of(&plan);
    let mem = memory(&args).unwrap_or(0);
    let d = dir(m);
    std::fs::create_dir_all(&d)?;
    let state_file = d.join(STATE);
    let mut q = Qmp::connect(monitor, Duration::from_secs(60))?;
    let was = q.cmd("query-status", Value::Null)?["status"].as_str().unwrap_or("running").to_string();
    if ["inmigrate", "postmigrate", "finish-migrate"].contains(&was.as_str()) {
        bail!("it is being suspended or resumed just now ({was})");
    }
    // (a guest's adb daemon in a session says nothing by itself after the resume: the new run's link opens it)
    let adb_open = crate::adblink::state(&run).is_some_and(|s| s["line"] == "up");
    let _ = std::fs::write(run.join(SUSPENDING), b"");
    // what this attempt made, taken away again when it fails (an overlay a resumed run writes to is not)
    let mut made: Vec<PathBuf> = vec![state_file.clone()];
    let started = Instant::now();
    let result = (|| -> Result<()> {
        // (keys sent with send-key are let go of 100 ms later, from a queue of QEMU's that is not saved)
        std::thread::sleep(Duration::from_millis(500));
        // held still from here on: what is copied and saved is one moment
        q.cmd("stop", Value::Null)?;
        let mut overlays = Vec::new();
        for (i, id, image, format) in temporary_drives(&args) {
            let name = TEMPORARY.iter().find(|(t, _)| *t == id).map(|(_, n)| *n).unwrap_or("drive.qcow2");
            let overlay = d.join(name);
            say(&format!(
                "What the guest wrote to its {} (kept by QEMU in a temporary file) is copied to {}",
                if id == "stick" { "stick" } else { "disk" },
                overlay.display()
            ));
            let _ = std::fs::remove_file(&overlay);
            made.push(overlay.clone());
            keep_temporary(&mut q, &id, &image, &format, &overlay).map_err(|e| qemu_said(e, &format!("the copy of its {id} failed")))?;
            overlays.push((i, id, overlay));
        }
        let (caps, params) = capabilities(&mut q)?;
        q.cmd("migrate-set-capabilities", json!({"capabilities": caps})).map_err(|e| qemu_said(e, "QEMU refused mapped-ram"))?;
        q.cmd("migrate-set-parameters", params.clone())?;
        let _ = std::fs::remove_file(&state_file);
        say(&format!("Its state ({} GiB of memory at most) is saved to {}", (mem + (1 << 29)) >> 30, state_file.display()));
        q.cmd("migrate", json!({"channels": file_channel(&state_file)})).map_err(|e| qemu_said(e, "QEMU cannot save it"))?;
        migrated(&mut q, patience(mem), &mut || true, say).map_err(|e| qemu_said(e, "saving its state failed"))?;
        let resume_args = with_overlays(&args, &overlays);
        let program = PathBuf::from(plan["program"].as_str().unwrap_or_default());
        let saved = json!({
            "saved": now(), "was": was, "program": program, "qemu": fingerprint(&program), "own": plan["own"],
            "args": resume_args, "env": plan["env"], "vnc": plan["vnc"], "native": plan["native"], "screen": plan["screen"], "memory": mem,
            "state_file": state_file, "bytes": std::fs::metadata(&state_file).map(|m| m.len()).unwrap_or(0),
            "capabilities": caps, "parameters": params, "adb_open": adb_open, "took": started.elapsed().as_secs_f64(),
            "overlays": overlays.iter().map(|(_, id, f)| json!({"drive": id, "file": f})).collect::<Vec<_>>(),
            "files": watched(&resume_args).iter().map(|f| fingerprint(f)).collect::<Vec<_>>(),
        });
        write_saved(&d, &saved)
    })();
    if let Err(e) = result {
        // back as it was: the guest goes on (unless it was held still), and nothing of this attempt is left
        for f in &made {
            let _ = std::fs::remove_file(f);
        }
        let _ = std::fs::remove_file(d.join(SAVED));
        let _ = std::fs::remove_dir(&d);
        if was == "running" {
            let _ = q.cmd("cont", Value::Null);
        }
        let _ = std::fs::remove_file(run.join(SUSPENDING));
        return Err(e.context("the machine was not suspended; it goes on as it was"));
    }
    // its QEMU ends (the run takes the end as asked for, and leaves the saved files where they are)
    let _ = std::fs::write(run.join(crate::runner::STOPPING), b"");
    let _ = q.cmd("quit", Value::Null);
    Ok(())
}

/// In the run, once its QEMU has ended after `save_in_run`: what QEMU did to its files as it ended is part of what
/// a resume finds. What to tell the asking program.
pub(crate) fn after_quit(m: &Machine) -> Result<String> {
    let d = dir(m);
    let mut saved = saved(m).ok_or_else(|| anyhow!("{} is gone", d.join(SAVED).display()))?;
    let files: Vec<PathBuf> =
        saved["files"].as_array().into_iter().flatten().filter_map(|f| f["file"].as_str().map(PathBuf::from)).collect();
    saved["files"] = json!(files.iter().map(|f| fingerprint(f)).collect::<Vec<_>>());
    write_saved(&d, &saved)?;
    let state_file = PathBuf::from(saved["state_file"].as_str().unwrap_or_default());
    Ok(format!(
        "Suspended in {:.1} s: {} MiB in {} (anthem resume {} brings it back)",
        saved["took"].as_f64().unwrap_or(0.0),
        disk_use(&state_file) >> 20,
        state_file.display(),
        m.id
    ))
}

/// The bytes a file takes on the disk (a mapped-ram file has holes).
fn disk_use(p: &Path) -> u64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(p).map(|m| m.blocks() * 512).unwrap_or(0)
    }
    #[cfg(not(unix))]
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

fn write_saved(d: &Path, saved: &Value) -> Result<()> {
    let new = d.join(format!("{SAVED}.new"));
    std::fs::write(&new, serde_json::to_vec_pretty(saved)?)?;
    std::fs::rename(new, d.join(SAVED))?;
    Ok(())
}

// ---- resuming (in the run) and after

/// In the run, its QEMU started with `-incoming defer`: the state is read back, the guest goes on (unless it was
/// held still when it was suspended), and the saved state is taken away. The overlays stay: the run writes to them.
pub fn incoming(m: &Machine, q: &mut Qmp, saved: &Value, alive: &mut dyn FnMut() -> bool) -> Result<()> {
    let state_file = PathBuf::from(saved["state_file"].as_str().unwrap_or_default());
    let caps = saved["capabilities"].clone();
    if caps.as_array().is_some_and(|c| !c.is_empty()) {
        q.cmd("migrate-set-capabilities", json!({"capabilities": caps}))?;
    }
    if saved["parameters"].is_object() {
        q.cmd("migrate-set-parameters", saved["parameters"].clone())?;
    }
    q.cmd("migrate-incoming", json!({"channels": file_channel(&state_file)}))?;
    migrated(q, patience(saved["memory"].as_u64().unwrap_or(0)), alive, &mut |s| println!("{s}"))?;
    if saved["was"] == "running" {
        q.cmd("cont", Value::Null)?;
    }
    let d = dir(m);
    let _ = std::fs::remove_file(d.join(SAVED));
    let _ = std::fs::remove_file(&state_file);
    Ok(())
}

/// This computer's time now, as macOS's `date -u` sets it: MMDDhhmmCCYY.SS.
fn utc_for_date(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    // (days since 1970 to a date: Howard Hinnant's civil_from_days)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    format!("{month:02}{day:02}{:02}{:02}{year:04}.{:02}", rest / 3600, rest % 3600 / 60, rest % 60)
}

/// The guest's clock stood still while it was suspended (its time is saved with it): once its adb daemon answers
/// (two minutes at most), it is set to this computer's. Said in the run's log.
pub fn set_clock(m: &Machine, stop: std::sync::Arc<std::sync::atomic::AtomicBool>) {
    if crate::adb::port(m).is_none() {
        return;
    }
    let (id, run) = (m.id.clone(), m.run_dir());
    std::thread::spawn(move || {
        let until = Instant::now() + Duration::from_secs(120);
        while Instant::now() < until && !stop.load(std::sync::atomic::Ordering::SeqCst) {
            std::thread::sleep(Duration::from_secs(1));
            if !crate::adblink::state(&run).is_some_and(|s| s["phase"] == "connected") {
                continue;
            }
            let Ok(c) = Machine::open(&id).and_then(|m| crate::adb::Connection::to(&m)) else { continue };
            let when = utc_for_date(now() as i64);
            match crate::adbfiles::sh(&c, &format!("date -u {when}")) {
                Ok(_) => println!("the guest's clock is set to this computer's ({when} UTC): it stood still while suspended"),
                Err(e) => println!("the guest's clock could not be set after the resume: {e:#}"),
            }
            return;
        }
    });
}

/// At the end of a run, and before a start that is no resume: what a suspend left that is no machine's any more
/// (the overlays of a resumed run that has ended, an attempt that did not finish). A saved state is kept.
pub fn tidy(m: &Machine) {
    let d = dir(m);
    if d.is_dir() && !is_suspended(m) {
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// Throws the saved state away: the machine is off, as if its plug had been pulled when it was suspended.
pub fn discard(m: &Machine) -> Result<()> {
    if m.running() {
        bail!("it is running: anthem stop {} switches it off", m.id);
    }
    if !is_suspended(m) {
        bail!("it is not suspended");
    }
    std::fs::remove_dir_all(dir(m)).with_context(|| format!("removing {}", dir(m).display()))
}

/// "3 minutes ago", for a time in seconds since 1970.
pub fn ago(at: f64) -> String {
    let s = (now() - at).max(0.0) as u64;
    match s {
        0..=89 => format!("{s} seconds ago"),
        90..=5399 => format!("{} minutes ago", (s + 30) / 60),
        5400..=129_599 => format!("{} hours ago", (s + 1800) / 3600),
        _ => format!("{} days ago", (s + 43_200) / 86_400),
    }
}

/// For `anthem status`: when it was suspended, and where its state is.
pub fn status(m: &Machine) -> Option<Value> {
    let s = saved(m)?;
    let file = PathBuf::from(s["state_file"].as_str().unwrap_or_default());
    Some(json!({"at": s["saved"], "was": s["was"], "file": file, "bytes": disk_use(&file),
                "overlays": s["overlays"], "changed": changed_files(&s)}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split('|').map(str::to_string).collect()
    }

    #[test]
    fn the_drives_kept_in_temporary_files() {
        let a = words(
            "-m|8G|-drive|if=pflash,format=raw,readonly=on,file=/fw/CODE.fd|-drive|if=pflash,format=raw,file=/w/m/vars.fd|\
             -drive|file=/w/m,,x/stick.img,format=raw,if=none,id=stick,snapshot=on|-device|usb-storage,drive=stick|\
             -drive|file=/w/m/disk.qcow2,format=qcow2,if=none,id=target,snapshot=off",
        );
        let t = temporary_drives(&a);
        assert_eq!(t, vec![(7, "stick".to_string(), PathBuf::from("/w/m,x/stick.img"), "raw".to_string())]);
        let r = with_overlays(&a, &[(7, "stick".into(), PathBuf::from("/w/m,x/suspend/stick.qcow2"))]);
        assert_eq!(r[7], "file=/w/m,,x/suspend/stick.qcow2,format=qcow2,if=none,id=stick");
        assert_eq!(r.len(), a.len());
        assert!(temporary_drives(&r).is_empty());
        // disk_writes=discard: the disk too
        let discard = words("-drive|file=/w/m/disk.qcow2,format=qcow2,if=none,id=target,snapshot=on");
        assert_eq!(temporary_drives(&discard)[0].1, "target");
        assert_eq!(temporary_drives(&discard)[0].3, "qcow2");
        // a drive of qemu_args with snapshot=on is not one of ours
        assert!(temporary_drives(&words("-drive|file=/x.img,id=extra,snapshot=on")).is_empty());
        assert_eq!(memory(&a), Some(8 << 30));
        assert_eq!(memory(&words("-m|6144M")), Some(6144 << 20));
        assert_eq!(memory(&words("-m|size=4G,slots=2")), Some(4 << 30));
    }

    #[test]
    fn the_watched_files_are_the_writable_ones() {
        let a = words(
            "-drive|if=pflash,format=raw,readonly=on,file=/fw/CODE.fd|-drive|if=pflash,format=raw,file=/nonexistent/vars.fd|\
             -drive|file=/nonexistent/suspend/stick.qcow2,format=qcow2,if=none,id=stick",
        );
        assert_eq!(watched(&a), vec![PathBuf::from("/nonexistent/vars.fd"), PathBuf::from("/nonexistent/suspend/stick.qcow2")]);
    }

    #[test]
    fn devices_that_cannot_be_saved() {
        // (sound and the AX200 family: saved by Anthem's QEMU)
        assert!(unsaveable(&words(
            "-device|virtio-net-pci,netdev=n0|-device|virtio-vga,id=vgpu,blob=true|-device|vhost-vsock-pci,guest-cid=3|\
             -device|virtio-sound-pci,audiodev=a0|-device|iwl-ax200,id=wifi,netdev=wan|-device|iwl-ax201,id=wifi"
        ))
        .is_empty());
        let no = unsaveable(&words("-device|vhost-user-fs-pci,chardev=vfs|-device|usb-rtl8153,bus=xhci.0|-device|iwl-9260"));
        assert_eq!(no.len(), 3);
        assert!(no[0].contains("share=") && no[1].contains("Wi-Fi") && no[2].contains("USB"), "{no:?}");
        assert_eq!(unsaveable(&words("-device|virtio-vga-gl,id=vgpu,venus=on")).len(), 1);
        let what = |a: &str| blockers(&words(a)).into_iter().map(|b| b.0).collect::<Vec<_>>();
        assert_eq!(what("-device|virtio-vga-gl,id=vgpu,venus=on|-device|vfio-pci,host=0000:01:00.0"), ["3d", "pci"]);
        assert_eq!(what("-device|virtio-vga,id=vgpu,blob=true"), [""; 0]);
    }

    #[test]
    fn a_file_changed_since_is_found() {
        let d = std::env::temp_dir().join(format!("anthem-suspend-fp-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("disk.qcow2");
        std::fs::write(&f, b"QFI\xfb one").unwrap();
        let saved = json!({"files": [fingerprint(&f), fingerprint(&d.join("none"))]});
        assert!(changed_files(&saved).is_empty(), "{:?}", changed_files(&saved));
        std::fs::write(&f, b"QFI\xfb two").unwrap();
        let c = changed_files(&saved);
        assert_eq!(c.len(), 1);
        assert!(c[0].contains("written to") || c[0].contains("touched"), "{c:?}");
        std::fs::write(d.join("none"), b"").unwrap();
        assert_eq!(changed_files(&saved).len(), 2);
        std::fs::remove_file(&f).unwrap();
        assert!(changed_files(&saved)[0].ends_with("is gone"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_resume_is_the_saved_line_waiting_for_its_state() {
        let saved = json!({"program": "/q/qemu-system-x86_64", "own": true, "args": ["-name", "anthem: a", "-m", "6G"],
                           "vnc": ["vnc"], "env": [["VK_DRIVER_FILES", "/x.json"]]});
        let p = resume_plan(&saved).unwrap();
        assert_eq!(p.args, ["-name", "anthem: a", "-m", "6G", "-incoming", "defer"]);
        assert_eq!(p.program, PathBuf::from("/q/qemu-system-x86_64"));
        assert_eq!(p.env, vec![("VK_DRIVER_FILES".to_string(), "/x.json".to_string())]);
        assert_eq!(p.vnc, ["vnc"]);
        assert!(resume_plan(&json!({})).is_err());
    }

    #[test]
    fn the_time_as_date_sets_it() {
        assert_eq!(utc_for_date(0), "010100001970.00");
        // 2026-12-16 09:56:38 UTC
        assert_eq!(utc_for_date(1_797_414_998), "121609562026.38");
        assert_eq!(utc_for_date(951_782_400), "022900002000.00");
    }

    #[test]
    fn sizes() {
        assert_eq!(size_of("8G"), Some(8 << 30));
        assert_eq!(size_of("512"), Some(512 << 20));
        assert_eq!(size_of("1T"), Some(1 << 40));
        assert_eq!(size_of("x"), None);
        assert_eq!(patience(8 << 30), Duration::from_secs(300));
    }
}
