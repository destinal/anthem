//! What every set-up has, whatever it makes: a job of its own with its events file, the licences and their answers, the room on
//! the disk. The one set-up there is is release.rs: macOS as Anathema's installer makes it.
//!
//! Earlier versions of Anthem set up each build of macOS from an Anathema checkout, in steps of their own, in the build's
//! `system` folder (versions.rs). What they finished is a system still: machines on it work as before, and new ones can be made
//! from it (`systems`). What they left unfinished nobody goes on with (`left_behind`); it stays until the user deletes it.

use crate::paths;
use crate::release;
use crate::versions::{self, Version};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

const NAME: &str = "anthem";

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

/// A system disk of a kind ("desktop", "headless") that set-up made: (the disk, its stick).
pub fn image(sys: &Path, kind: &str) -> Option<(PathBuf, PathBuf)> {
    let d = sys.join("deb");
    let (disk, stick) = (d.join(format!("{NAME}-{kind}.target.qcow2")), d.join(format!("{NAME}-{kind}.stick.img")));
    (disk.is_file() && stick.is_file()).then_some((disk, stick))
}

/// The system disks there are of a version: [{"kind", "disk", "stick", "macos", "label"}].
pub fn systems(v: &Version) -> Value {
    if let Some(c) = release::channel::Channel::of_build(&v.build) {
        // (no stick: it starts from its own disk)
        let disk = c.with(release::disk).into_iter();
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

/// The plain word on set-ups of earlier Anthems that were never finished: nothing goes on with them, and nothing of them is
/// deleted. None: there is none.
pub fn left_behind() -> Option<String> {
    let old: Vec<String> = versions::list()
        .iter()
        .filter(|v| !release::is(&v.build) && v.system_dir().join("done").is_dir() && systems(v).as_array().is_some_and(Vec::is_empty))
        .map(|v| v.system_dir().display().to_string())
        .collect();
    (!old.is_empty()).then(|| {
        format!(
            "A set-up that an earlier Anthem began was not finished, and this version can't go on with it: macOS is set up afresh. The old files \
             are still in {}; Anthem doesn't delete them, and you can.",
            old.join(" and ")
        )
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
        s.push_str(&format!("Building Anathema's components needs programs that this host doesn't have yet: {}\n", m.join(", ")));
    }
    if let Some(t) = p["left_behind"].as_str() {
        s.push_str(&format!("{t}\n"));
    }
    // where everything comes from (release.rs)
    for from in ["from_apple", "from_anathema"] {
        if let Some(t) = p[from].as_str() {
            s.push_str(&format!("{t}\n"));
        }
    }
    s.push_str(&match p["next"].as_str() {
        // (where an earlier Anthem's system is the one meant, this one has to be named)
        None => format!("Ready: anthem create NAME system=desktop{}\n", if versions::default() == release::version() { String::new() } else { format!(" macos={}", release::version().build) }),
        Some(next) => format!("Next: {next} (anthem setup run); about {} minutes for what is left\n", p["minutes_left"]),
    });
    s
}

// ---- licences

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

/// The events file, empty for a set-up about to begin: not while another runs, whose events a window is showing out of it.
pub fn events_begin(v: &Version) -> Result<()> {
    anyhow::ensure!(!running(v), "a set-up is running already: anthem setup says how far it is");
    std::fs::create_dir_all(v.system_dir())?;
    std::fs::write(events_file(v), b"")?;
    Ok(())
}

/// The job itself. `first`: a line for its standard input, which it reads before anything else.
pub(crate) fn spawn_job(v: &Version, only: Option<&str>, words: &[String], first: Option<&str>) -> Result<()> {
    events_begin(v)?;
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
    let ended = (0..50).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        !running(v)
    });
    if !ended {
        unsafe { libc::kill(-pid, libc::SIGKILL) };
    }
    // (its number must not outlive it: a later stop would signal whoever has it then)
    job_ends(v);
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
