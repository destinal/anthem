//! A machine's run (`anthem run ID`): the process that starts its QEMU and helpers, keeps them
//! together and ends with them. It is started detached (detach.rs) by `Machine::start`, so the
//! machine goes on when the window or the terminal that started it is closed.
//!
//! - It holds `run.lock` for as long as it lives: whether a machine runs is told by that lock,
//!   which the system lets go of however the run ends.
//! - QEMU is its child and is told to end with it (the kernel's parent-death signal), as are the
//!   helpers: a run that is killed leaves nothing behind.
//! - A stop is QEMU's `quit` (`Machine::stop`), or a signal to the run (SIGTERM, SIGINT, SIGHUP).
//! - While the machine runs it writes `run/state.json` once a second: QEMU's state, when the
//!   guest's kernel was first seen to panic and the panic's first line (from the kernel's console).
//! - It holds the guest's adb console, where the machine has one, and serves it to every adb
//!   client on the machine's adb port (`adblink`); how that line is, is in `run/adb-link.json`.

use crate::machine::Machine;
#[cfg(target_os = "linux")]
use crate::passthrough::Held;
use crate::qmp::{Endpoints, Qmp};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

static STOP: AtomicBool = AtomicBool::new(false);

/// The file in the run folder that `Machine::stop` puts there before it tells QEMU to quit.
pub const STOPPING: &str = "stopping";
/// The folder of the machine's where its QEMU keeps temporary files (TMPDIR), emptied at every start.
pub const TMP_DIR: &str = "tmp";
/// What the run knows of the machine, rewritten as it changes (`Machine::status`'s "run").
pub const STATE_FILE: &str = "state.json";

#[cfg(unix)]
fn catch_signals() {
    extern "C" fn on_signal(_: libc::c_int) {
        STOP.store(true, Ordering::SeqCst);
    }
    unsafe {
        libc::signal(libc::SIGTERM, on_signal as usize);
        libc::signal(libc::SIGINT, on_signal as usize);
        libc::signal(libc::SIGHUP, on_signal as usize);
    }
}

/// The child is sent SIGTERM (QEMU: a clean quit) when this process ends, however it ends.
fn ends_with_us(c: &mut Command) {
    #[cfg(target_os = "linux")]
    unsafe {
        use std::os::unix::process::CommandExt;
        c.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    #[cfg(not(target_os = "linux"))]
    let _ = c;
}

/// A machine started tied (`Machine::start_tied`: the launcher, where its user chose that the
/// machines are switched off when it quits) reads its standard input, a pipe from that program.
/// The letter "k" means: keep running whatever becomes of me. The pipe's end without that letter
/// means the program crashed or was killed: the machine is switched off.
fn tied() {
    if std::env::var_os("ANTHEM_TIED").is_none() {
        return;
    }
    std::thread::spawn(|| {
        if !kept(std::io::stdin()) {
            eprintln!("the program that started this machine is gone without saying to keep it running (a crash, a kill): switching the machine off");
            STOP.store(true, Ordering::SeqCst);
        }
    });
}

fn kept(mut from: impl Read) -> bool {
    let mut kept = false;
    let mut b = [0u8; 1];
    loop {
        match from.read(&mut b) {
            Ok(1) => kept = kept || b[0] == b'k',
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            _ => return kept,
        }
    }
}

pub fn owner_file(dir: &Path) -> std::path::PathBuf {
    dir.join("run.owner")
}

pub fn lock_file(dir: &Path) -> std::path::PathBuf {
    dir.join("run.lock")
}

/// This process holds a machine's run lock (it is that machine's run): `run_lives` leaves the
/// question to QEMU here.
static HOLDS_RUN_LOCK: AtomicBool = AtomicBool::new(false);

fn hold_run_lock(dir: &Path) -> std::io::Result<Option<std::fs::File>> {
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(lock_file(dir))?;
    // (`run_lives` elsewhere holds it shared for a moment while it asks: tried again for a second)
    for _ in 0..20 {
        match f.try_lock() {
            Ok(()) => {
                HOLDS_RUN_LOCK.store(true, Ordering::SeqCst);
                return Ok(Some(f));
            }
            Err(std::fs::TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
            Err(std::fs::TryLockError::Error(e)) => return Err(e),
        }
    }
    Ok(None)
}

/// Whether another process's run holds this machine's run lock (it runs, however busy its QEMU is).
pub fn run_lives(dir: &Path) -> bool {
    !HOLDS_RUN_LOCK.load(Ordering::SeqCst) && lock_held(&lock_file(dir))
}

fn lock_held(file: &Path) -> bool {
    let Ok(f) = std::fs::File::open(file) else { return false };
    matches!(f.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock))
}

fn process_lives(pid: u32) -> bool {
    // (no signal is sent; EPERM would mean somebody else's process: there)
    pid > 0
        && pid <= i32::MAX as u32
        && (unsafe { libc::kill(pid as libc::pid_t, 0) } == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM))
}

/// Waits until the run that owned this machine's run folder has gone (it removes its sockets at
/// its end - they must not be a newer run's). False: it is still there after `limit`. A file left
/// by a run that was killed is cleared away.
pub fn wait_gone(dir: &Path, limit: Duration) -> bool {
    let file = owner_file(dir);
    let until = Instant::now() + limit;
    loop {
        let Ok(text) = std::fs::read_to_string(&file) else { return true };
        if !text.trim().parse::<u32>().is_ok_and(process_lives) {
            let _ = std::fs::remove_file(&file);
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A run's end: its sockets are removed - unless the run folder is another run's by now.
fn tidy(dir: &Path, run: &Path, mine: &str) {
    let file = owner_file(dir);
    if std::fs::read_to_string(&file).is_ok_and(|t| t.trim() != mine) {
        return;
    }
    for f in crate::glob::matching(run, "*.sock") {
        let _ = std::fs::remove_file(f);
    }
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_file(run.join(crate::adblink::STATE_FILE));
}

fn end(child: &mut Child, patience: Duration) {
    let until = Instant::now() + patience;
    while Instant::now() < until {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn last_line(file: &Path) -> String {
    String::from_utf8_lossy(&crate::machine::tail(file, 2000)).trim().lines().last().unwrap_or("").to_string()
}

/// The first line of a kernel panic in what the kernel's console has said so far, from `from` on.
fn panic_line(log: &Path, from: &mut u64) -> Option<String> {
    use std::io::{Seek, SeekFrom};
    let mut f = std::fs::File::open(log).ok()?;
    f.seek(SeekFrom::Start(*from)).ok()?;
    let mut new = Vec::new();
    f.read_to_end(&mut new).ok()?;
    // (a line still being written is read again next time)
    let whole = new.iter().rposition(|b| *b == b'\n').map(|p| p + 1).unwrap_or(0);
    *from += whole as u64;
    String::from_utf8_lossy(&new[..whole]).lines().find(|l| l.contains("panic(")).map(|l| l.trim().chars().take(300).collect())
}

/// Starts the machine's QEMU and waits until it ends (the machine is switched off).
pub fn run(m: &Machine) -> Result<()> {
    // (first: before any thread or program could take the open files along)
    #[cfg(target_os = "linux")]
    let mut held = Held::received();
    catch_signals();
    tied();
    if m.running() {
        bail!("this machine is running already");
    }
    let _lock = match hold_run_lock(&m.dir) {
        Ok(Some(f)) => Some(f),
        Ok(None) => bail!("this machine is running already"),
        Err(e) => {
            eprintln!("the run's lock file could not be made ({e}): whether the machine runs is asked of its QEMU only");
            None
        }
    };
    let run = m.run_dir();
    wait_gone(&m.dir, Duration::from_secs(10));
    std::fs::create_dir_all(&run)?;
    let mine = std::process::id().to_string();
    std::fs::write(owner_file(&m.dir), &mine)?;
    let mut children: Vec<Child> = Vec::new();
    // started by hand (`anthem run`): the host's devices are taken here
    #[cfg(target_os = "linux")]
    let taken = if held.is_none() && !crate::suspend::is_suspended(m) { take_devices(m).map(|h| held = h) } else { Ok(()) };
    #[cfg(not(target_os = "linux"))]
    let taken = Ok(());
    let mut once = |children: &mut Vec<Child>, no_3d: Option<&str>| {
        run_once(
            m,
            &run,
            children,
            no_3d,
            #[cfg(target_os = "linux")]
            &mut held,
        )
    };
    let mut result = taken.and_then(|()| once(&mut children, None));
    // 3D that gpu=auto chose and QEMU could not start (the host's EGL or Vulkan driver): the same start again in 2D
    if let Some(failed) = result.as_ref().err().and_then(|e| e.downcast_ref::<No3d>()).map(|e| e.0.clone()) {
        eprintln!("3D acceleration did not start ({failed}); starting again with virtio-gpu 2D");
        crate::graphics::remember(m, Some(&failed));
        for c in children.iter_mut().rev() {
            end(c, Duration::from_secs(3));
        }
        children.clear();
        result = once(&mut children, Some(&failed));
    }
    for c in children.iter_mut().rev() {
        end(c, Duration::from_secs(3));
    }
    #[cfg(target_os = "linux")]
    if let Some(h) = held {
        h.give_back();
    }
    tidy(&m.dir, &run, &mine);
    let _ = std::fs::remove_dir_all(m.dir.join(TMP_DIR));
    // a resumed run's overlays go with it, unless it was suspended again
    crate::suspend::tidy(m);
    result
}

/// The host's devices of a machine whose run was started by hand, not by `Machine::start`.
#[cfg(target_os = "linux")]
fn take_devices(m: &Machine) -> Result<Option<Held>> {
    let mut m = Machine::open(&m.id)?;
    let plan = crate::qemu::plan(&m, &mut Endpoints::new(&m.run_dir()))?;
    let mut notes = Vec::new();
    let held = m.take_devices(crate::suspend::memory(&plan.args).unwrap_or(0), &mut notes)?;
    notes.iter().for_each(|n| println!("{n}"));
    Ok(held)
}

/// QEMU ended at its start with the 3D that gpu=auto had chosen; what it said.
#[derive(Debug)]
struct No3d(String);

impl std::fmt::Display for No3d {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "QEMU did not start with 3D acceleration: {}", self.0)
    }
}

impl std::error::Error for No3d {}

/// A QEMU that ended by itself sooner than this never got as far as the guest's system.
const AT_START: Duration = Duration::from_secs(10);

/// Is it worth another start without 3D? Not where the card was asked for by name: that start says what went wrong.
fn without_3d(settings: &Value, args: &[String], ran: Duration) -> bool {
    crate::settings::text(settings, "gpu") == crate::graphics::AUTO && crate::graphics::card_of(args) == "virtio-3d" && ran < AT_START
}

/// What QEMU's end means for the machine.
#[derive(Debug, PartialEq)]
enum Ended {
    /// Switched off, or stopped.
    Off,
    /// The guest had shut down; QEMU crashed while closing.
    OffCrashed,
    /// Start again without 3D.
    Retry2d,
    Crashed,
}

fn ended(success: bool, stopping: bool, guest_off: bool, without_3d: bool) -> Ended {
    match () {
        _ if success || stopping => Ended::Off,
        _ if guest_off => Ended::OffCrashed,
        _ if without_3d => Ended::Retry2d,
        _ => Ended::Crashed,
    }
}

fn run_once(
    m: &Machine,
    run: &Path,
    children: &mut Vec<Child>,
    no_3d: Option<&str>,
    #[cfg(target_os = "linux")] held: &mut Option<Held>,
) -> Result<()> {
    let mut ends = Endpoints::new(run);
    // a suspended machine: the command line it was suspended with, waiting for its state (suspend.rs)
    let saved = crate::suspend::saved(m);
    let plan = match &saved {
        Some(s) => {
            for note in crate::suspend::check(m, s)? {
                println!("{note}");
            }
            crate::suspend::resume_plan(s)?
        }
        None => {
            crate::suspend::tidy(m);
            // stick_writable=on: the machine's writable copy of its stick, made where there is none yet
            Machine::open(&m.id)?.prepare_stick(false, &mut |s| println!("{s}"))?;
            crate::qemu::plan_without(m, &mut ends, no_3d)?
        }
    };
    ends.save()?;
    crate::suspend::write_plan(run, &plan)?;
    if let Some((program, args)) = &plan.virtiofsd {
        let log = std::fs::File::create(run.join("virtiofsd.log"))?;
        let mut c = Command::new(program);
        c.args(args).current_dir(run).stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log);
        ends_with_us(&mut c);
        children.push(c.spawn().with_context(|| format!("starting {}", program.display()))?);
        let until = Instant::now() + Duration::from_secs(5);
        while !run.join("virtiofs.sock").exists() {
            if Instant::now() > until || matches!(children[0].try_wait(), Ok(Some(_))) {
                bail!("virtiofsd did not start: {}", last_line(&run.join("virtiofsd.log")));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    let env: String = plan.env.iter().map(|(k, v)| format!("{k}={v} ")).collect();
    println!("{env}{} {}", plan.program.display(), plan.args.join(" "));
    let err = run.join("qemu.err");
    let mut c = Command::new(&plan.program);
    c.args(&plan.args).current_dir(run).stdin(Stdio::null()).stdout(Stdio::null()).stderr(std::fs::File::create(&err)?);
    c.envs(plan.env.iter().map(|(k, v)| (k, v)));
    // QEMU's temporary files - the overlay of a drive with snapshot=on (the stick without stick_writable, the disk
    // with disk_writes=discard), deleted while open and as large as what the guest writes - in the machine's folder,
    // not in /tmp, which is often a tmpfs that takes them from this computer's memory
    let tmp = m.dir.join(TMP_DIR);
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    c.env("TMPDIR", &tmp);
    ends_with_us(&mut c);
    // its priority on this computer, whatever this run's is (priority.rs)
    let nice = crate::priority::wanted(m.settings());
    crate::priority::at_start(&mut c, nice);
    #[cfg(target_os = "linux")]
    if let Some(h) = held.as_mut() {
        h.raise_limit()?;
    }
    let mut qemu = c.spawn().with_context(|| format!("starting {}", plan.program.display()))?;
    let started = crate::machine::now();
    let since = Instant::now();
    let adb_stop = Arc::new(AtomicBool::new(false));
    #[cfg(target_os = "linux")]
    if let Some(h) = held.as_mut() {
        h.attach_at_power_on(m, without_3d(m.settings(), &plan.args, Duration::ZERO), adb_stop.clone());
    }
    if let Some(s) = &saved {
        // its state read back before anything else talks to it; the saved files are kept when that fails
        let resumed = (|| -> Result<()> {
            let until = Instant::now() + Duration::from_secs(30);
            let mut q = loop {
                match Qmp::connect(&ends.get("run-qmp"), Duration::from_secs(300)) {
                    Ok(q) => break q,
                    Err(_) if Instant::now() < until && matches!(qemu.try_wait(), Ok(None)) => {
                        std::thread::sleep(Duration::from_millis(100))
                    }
                    Err(e) => return Err(e),
                }
            };
            crate::suspend::incoming(m, &mut q, s, &mut || matches!(qemu.try_wait(), Ok(None)))
        })();
        if let Err(e) = resumed {
            let _ = std::fs::write(run.join(STOPPING), b"");
            end(&mut qemu, Duration::from_secs(5));
            let said = last_line(&err);
            bail!("its state was not read back: {e:#}{}", if said.is_empty() { String::new() } else { format!(" (QEMU: {said})") });
        }
        println!("resumed: the guest goes on where it was suspended");
    }
    // the guest's adb console: held here while the machine runs, served to every adb client on the machine's port
    if let Some(port) = crate::adb::port(m) {
        let served = crate::adblink::serve(
            ends.get(crate::adblink::END),
            port,
            Some(ends.get(crate::adblink::RESET_QMP)),
            run.join(crate::adblink::STATE_FILE),
            adb_stop.clone(),
            saved.as_ref().is_some_and(|s| s["adb_open"] == true),
        );
        match served {
            Ok(()) => println!("adb: the guest's console is served on 127.0.0.1:{port}"),
            Err(e) => eprintln!("adb is not served: port {port} of this host could not be had ({e}); the machine runs without it"),
        }
    }
    // a resumed guest's clock stood still while it was suspended: set again over adb, once that answers
    if saved.is_some() {
        crate::suspend::set_clock(m, adb_stop.clone());
    }
    // screen=native: the machine's VNC sockets are this run's, served from QEMU's D-Bus display (vncserve.rs)
    #[cfg(unix)]
    if plan.native {
        let node = crate::dbusdisplay::render_node(m);
        for (head, name) in plan.vnc.iter().enumerate() {
            match ends.get(name).listen() {
                Ok(l) => {
                    let display = ends.get("display-qmp");
                    let find = move || Some(display.clone());
                    crate::vncserve::serve(l, find, head as u32, node.clone(), adb_stop.clone());
                }
                Err(e) => eprintln!("the display's VNC socket {name} could not be made ({e}): no VNC for it"),
            }
        }
    }
    println!("screen: {}", plan.screen);
    // what the settings ask to be done inside the guest, each time it has started (guest.rs)
    crate::guest::watch(m, adb_stop.clone());
    // a laptop's state written down as it changes, and its charge moving (laptop.rs)
    crate::laptop::watch(m, ends.get(crate::laptop::MONITOR), adb_stop.clone());
    let mine = ends.get("run-qmp");
    let mut monitor: Option<Qmp> = None;
    let mut guest_off = false;
    let mut state = json!({"started": started, "qemu_pid": qemu.id(), "own_qemu": plan.own, "displays": plan.vnc, "status": "starting",
                           "gpu": crate::graphics::card_of(&plan.args), "gpu_why": plan.gpu_why, "screen": plan.screen});
    let mut written = Value::Null;
    let mut seen = 0u64;
    let mut runs = false;
    let mut asked = Instant::now() - Duration::from_secs(5);
    let mut keeper = crate::priority::Keeper::new(qemu.id(), nice);
    let mut ready = crate::priority::Ready::new(qemu.id());
    let mut ready_said = false;
    let mut kept = Instant::now();
    state["priority"] = json!(nice);
    let result = loop {
        if let Some(st) = qemu.try_wait()? {
            // QEMU ended: asked to (a stop, the guest's own shutdown ends it with 0), or not
            if let Some(q) = monitor.as_mut() {
                q.drain();
                guest_off |= q.guest_shut_down();
            }
            let stopping = STOP.load(Ordering::SeqCst) || run.join(STOPPING).exists();
            let retry = saved.is_none() && without_3d(m.settings(), &plan.args, since.elapsed());
            let said = || last_line(&err);
            break match ended(st.success(), stopping, guest_off, retry) {
                Ended::Off => Ok(()),
                Ended::OffCrashed => {
                    println!("the guest OS shut down, the machine is powered off; QEMU crashed while closing ({st}): {}", said());
                    Ok(())
                }
                Ended::Retry2d => {
                    adb_stop.store(true, Ordering::SeqCst);
                    let said = said();
                    return Err(No3d(if said.is_empty() { st.to_string() } else { said }).into());
                }
                Ended::Crashed => {
                    let said = said();
                    Err(anyhow::anyhow!("QEMU ended by itself ({st}){}", if said.is_empty() { String::new() } else { format!(": {said}") }))
                }
            };
        }
        if STOP.load(Ordering::SeqCst) {
            let _ = std::fs::write(run.join(STOPPING), b"");
            if let Some(q) = monitor.as_mut() {
                let _ = q.cmd("quit", Value::Null);
            }
            end(&mut qemu, Duration::from_secs(10));
            break Ok(());
        }
        // a suspend asked for (suspend.rs): done here, where it cannot be cut off by the program that asked going away
        if run.join(crate::suspend::REQUEST).exists() {
            let _ = std::fs::remove_file(run.join(crate::suspend::REQUEST));
            // (its monitor for the suspend: one client at a time)
            monitor = None;
            let log = run.join(crate::suspend::LOG);
            let mut say = |s: &str| {
                use std::io::Write;
                println!("{s}");
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&log) {
                    let _ = writeln!(f, "{s}");
                }
            };
            let result = run.join(crate::suspend::RESULT);
            match crate::suspend::save_in_run(m, &mine, &mut say) {
                Ok(()) => {
                    end(&mut qemu, Duration::from_secs(30));
                    // (the state is saved whatever this says)
                    match crate::suspend::after_quit(m) {
                        Ok(text) => say(&text),
                        Err(e) => say(&format!("{e:#}")),
                    }
                    let _ = std::fs::write(&result, json!({"ok": true}).to_string());
                    break Ok(());
                }
                Err(e) => {
                    println!("{e:#}");
                    let _ = std::fs::write(&result, json!({"ok": false, "error": format!("{e:#}")}).to_string());
                }
            }
        }
        // (ananicy-cpp's rule for QEMU sets nice 9 a moment after the start; threads made later are checked too)
        if kept.elapsed() >= Duration::from_secs(2) {
            kept = Instant::now();
            if let Some(said) = keeper.keep() {
                println!("{said}");
            }
            // (how much the vCPUs wait for this computer's processor: the window says it while it is much)
            let share = ready.look();
            state["cpu_ready"] = json!(share);
            if let (Some(n), false) = (share, ready_said) {
                ready_said = true;
                println!("host CPU contention: the vCPUs waited {n} % of the time for a host CPU, the guest can stand still for seconds");
            }
        }
        if asked.elapsed() >= Duration::from_secs(1) {
            asked = Instant::now();
            // no second start in 2D from here on
            if !runs && since.elapsed() >= AT_START {
                runs = true;
                #[cfg(target_os = "linux")]
                if let Some(h) = held.as_mut() {
                    h.handed_over();
                }
                if state["gpu"] == "virtio-3d" {
                    crate::graphics::remember(m, None);
                }
            }
            if monitor.is_none() {
                monitor = Qmp::connect(&mine, Duration::from_secs(2)).ok();
            }
            if let Some(q) = monitor.as_mut() {
                let answer = q.cmd("query-status", Value::Null);
                // (a closing QEMU reports the shutdown and then no longer answers: keep it before the line is dropped)
                guest_off |= q.guest_shut_down();
                match answer {
                    Ok(v) => state["status"] = v["status"].clone(),
                    Err(_) => monitor = None,
                }
            }
            if let Some(line) = panic_line(&run.join("serial.log"), &mut seen) {
                if state["panic"].is_null() {
                    state["panic"] = json!({"at": crate::machine::now(), "line": line});
                }
            }
            if state != written {
                let new = run.join(format!("{STATE_FILE}.new"));
                if std::fs::write(&new, serde_json::to_vec_pretty(&state)?).is_ok() {
                    let _ = std::fs::rename(new, run.join(STATE_FILE));
                }
                written = state.clone();
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    adb_stop.store(true, Ordering::SeqCst);
    let _ = qemu.wait();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_is_tried_again_without_3d_only_where_auto_chose_it() {
        let (gl, flat) = (vec!["-device".to_string(), "virtio-vga-gl,id=vgpu".to_string()], vec!["virtio-vga,id=vgpu".to_string()]);
        let (auto, named) = (json!({"gpu": "auto"}), json!({"gpu": "virtio-3d"}));
        assert!(without_3d(&auto, &gl, Duration::from_secs(1)));
        assert!(!without_3d(&auto, &flat, Duration::from_secs(1)), "2D that fails is not tried for ever");
        assert!(!without_3d(&named, &gl, Duration::from_secs(1)));
        assert!(!without_3d(&auto, &gl, Duration::from_secs(60)), "a machine that ran is not started again");
    }

    #[test]
    fn a_crash_after_the_guests_shutdown_is_no_reason_for_2d() {
        assert_eq!(ended(false, false, true, true), Ended::OffCrashed);
        assert_eq!(ended(false, false, false, true), Ended::Retry2d);
        assert_eq!(ended(false, false, false, false), Ended::Crashed);
        assert_eq!(ended(true, false, false, true), Ended::Off);
    }

    #[test]
    fn the_tie_is_kept_by_its_letter() {
        assert!(kept(&b"k"[..]));
        assert!(!kept(&b""[..]));
        assert!(!kept(&b"x"[..]));
    }

    #[test]
    fn a_panic_is_found_once_its_line_is_whole() {
        let d = std::env::temp_dir().join(format!("anthem-panic-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let log = d.join("serial.log");
        let mut from = 0;
        std::fs::write(&log, "boot\nall fine\npanic(cpu 3 caller 0xffffff80").unwrap();
        assert_eq!(panic_line(&log, &mut from), None);
        std::fs::write(&log, "boot\nall fine\npanic(cpu 3 caller 0xffffff800040098a): Kernel trap\nmore\n").unwrap();
        assert_eq!(panic_line(&log, &mut from).as_deref(), Some("panic(cpu 3 caller 0xffffff800040098a): Kernel trap"));
        assert_eq!(panic_line(&log, &mut from), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}
