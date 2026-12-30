//! QEMU's priority on this computer: the nice value its threads run at (the setting `priority`, a machine's own or
//! the one `anthem defaults priority=N` gives every machine, else 0).
//!
//! A run's QEMU is started at that value whatever the program that started it runs at (a shell or a window at another
//! nice value would hand its own on), with its I/O priority following it (the kernel's default: from the nice value).
//! Something else may set it afterwards: ananicy-cpp's stock rule for `qemu-system-x86_64` ("Heavy_CPU": nice 9, I/O
//! best-effort 7) is applied within a second or two of QEMU's start, once. So the run looks at QEMU's threads every
//! two seconds while it runs and sets any that differ back (`Keeper`), saying the first time why that was needed.

use anyhow::{bail, Result};
use serde_json::{json, Value};

pub const KEY: &str = "priority";

/// The nice value of `defaults priority`, for every machine without one of its own.
pub fn global() -> Option<i32> {
    crate::engine::work_json()["defaults"][KEY].as_str().and_then(|t| t.parse().ok())
}

/// `anthem defaults KEY=VALUE`: only priority is there so far. None/"default": back to 0.
pub fn set_global(value: &str) -> Result<()> {
    let v = crate::settings::check(KEY, &json!(value))?;
    let mut w = crate::engine::work_json();
    if !w["defaults"].is_object() {
        w["defaults"] = json!({});
    }
    match v {
        Some(v) => w["defaults"][KEY] = v,
        None => {
            w["defaults"].as_object_mut().unwrap().remove(KEY);
        }
    }
    std::fs::create_dir_all(crate::paths::work())?;
    std::fs::write(crate::paths::work_file(), crate::jsonfmt::to_string(&w))?;
    Ok(())
}

/// The nice value a machine's QEMU runs at: its own setting, else the global one, else 0.
pub fn wanted(settings: &Value) -> i32 {
    of(settings, global())
}

fn of(settings: &Value, global: Option<i32>) -> i32 {
    settings
        .get(KEY)
        .and_then(|v| v.as_str().map(str::to_string).or_else(|| v.as_i64().map(|n| n.to_string())))
        .and_then(|t| t.parse().ok())
        .or(global)
        .unwrap_or(0)
        .clamp(-20, 19)
}

/// A process's or thread's nice value, from /proc (None: it is gone).
pub fn nice_of(pid: u32, tid: u32) -> Option<i32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/task/{tid}/stat")).ok()?;
    // (after the command's name, in parentheses that may hold anything: state is the first field, nice the 17th)
    stat.rsplit_once(')')?.1.split_whitespace().nth(16)?.parse().ok()
}

#[cfg(target_os = "linux")]
fn set(tid: u32, nice: i32) -> std::io::Result<()> {
    unsafe {
        if libc::setpriority(libc::PRIO_PROCESS, tid as libc::id_t, nice) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        // I/O: no class of its own, so the kernel derives it from the nice value (IOPRIO_WHO_PROCESS, class none)
        libc::syscall(libc::SYS_ioprio_set, 1, tid as libc::c_int, 0);
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn set(_: u32, _: i32) -> std::io::Result<()> {
    Ok(())
}

/// The child (QEMU) starts at `nice`; where it may not (below 0 without the right), the run says so later.
pub(crate) fn at_start(c: &mut std::process::Command, nice: i32) {
    #[cfg(target_os = "linux")]
    unsafe {
        use std::os::unix::process::CommandExt;
        c.pre_exec(move || {
            let _ = set(0, nice);
            Ok(())
        });
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (c, nice);
}

/// Keeps a running QEMU's threads at the wanted nice value.
pub(crate) struct Keeper {
    pid: u32,
    pub wanted: i32,
    said: bool,
}

impl Keeper {
    pub fn new(pid: u32, wanted: i32) -> Keeper {
        Keeper { pid, wanted, said: false }
    }

    /// Sets back what differs. Some(text): what the user should know (said once).
    pub fn keep(&mut self) -> Option<String> {
        let tasks = std::fs::read_dir(format!("/proc/{}/task", self.pid)).ok()?;
        let mut moved: Option<i32> = None;
        let mut denied: Option<(i32, std::io::Error)> = None;
        for t in tasks.flatten() {
            let Some(tid) = t.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
            let Some(now) = nice_of(self.pid, tid) else { continue };
            if now != self.wanted {
                match set(tid, self.wanted) {
                    Ok(()) => moved = moved.or(Some(now)),
                    Err(e) => denied = Some((now, e)),
                }
            }
        }
        if self.said {
            return None;
        }
        if let Some((now, e)) = denied {
            self.said = true;
            return Some(refused(now, self.wanted, &e.to_string()));
        }
        let from = moved?;
        self.said = true;
        Some(format!(
            "QEMU's threads were at nice {from} (ananicy-cpp's rule for qemu-system-x86_64 sets 9): set back to {}, and kept so",
            self.wanted
        ))
    }
}

/// QEMU stays at `now`: the kernel lets a program without the right only go to higher nice values, never back, so a
/// run started at nice 10 (`nice anthem ...`, a script, a scheduler) keeps QEMU there although 0 is wanted.
fn refused(now: i32, wanted: i32, e: &str) -> String {
    let who = if wanted < 0 && now <= 0 { "" } else { ": Anthem was started at a higher nice value or something else set it, and other programs go before the VM" };
    format!("QEMU runs at nice {now}, not {wanted} ({e}){who}; a lower nice value needs the right to it (ulimit -e, limits.conf)")
}

/// How long the vCPUs were ready to run but waited for a host CPU (VMware's "CPU ready"), as a share of the time they
/// wanted to run, measured over 10 s. From about half on the guest's picture stands still for seconds at a time (seen
/// with macOS 27.3's first login and 8 vCPUs on a host with every thread busy), and nothing in the guest says why.
pub(crate) struct Ready {
    pid: u32,
    last: Option<(std::time::Instant, u64, u64)>,
    percent: Option<u32>,
}

/// Over which time the share is taken.
pub(crate) const READY_OVER: std::time::Duration = std::time::Duration::from_secs(10);
/// Told from this share on, and until it is under the second one.
const READY_FROM: u64 = 50;
const READY_UNTIL: u64 = 40;

impl Ready {
    pub fn new(pid: u32) -> Ready {
        Ready { pid, last: None, percent: None }
    }

    /// The share in percent while it is high enough to be told, else None. Call it as often as you like.
    pub fn look(&mut self) -> Option<u32> {
        let now = std::time::Instant::now();
        if self.last.is_some_and(|(at, ..)| now - at < READY_OVER) {
            return self.percent;
        }
        let Some((ran, waited)) = vcpu_times(self.pid) else { return self.percent };
        if let Some((_, r, w)) = self.last {
            self.percent = told(ran.saturating_sub(r), waited.saturating_sub(w), self.percent.is_some());
        }
        self.last = Some((now, ran, waited));
        self.percent
    }
}

/// `ran`, `waited`: ns of all vCPUs in one spell. A guest that hardly wants to run (under 2 s of waiting) is not slowed.
fn told(ran: u64, waited: u64, already: bool) -> Option<u32> {
    let share = waited * 100 / (ran + waited).max(1);
    (waited >= 2_000_000_000 && share >= if already { READY_UNTIL } else { READY_FROM }).then_some(share as u32)
}

/// The vCPU threads' time on a CPU and waiting for one, in ns (/proc's schedstat; None: not on this system).
fn vcpu_times(pid: u32) -> Option<(u64, u64)> {
    let mut sum = None;
    for t in std::fs::read_dir(format!("/proc/{pid}/task")).ok()?.flatten() {
        // (a QEMU that does not name its threads "CPU 0/KVM" is not measured; 11.2 does so by itself)
        if !std::fs::read_to_string(t.path().join("comm")).is_ok_and(|c| is_vcpu(&c)) {
            continue;
        }
        let Ok(line) = std::fs::read_to_string(t.path().join("schedstat")) else { continue };
        let mut n = line.split_whitespace().map(|x| x.parse::<u64>().unwrap_or(0));
        let (r, w) = sum.unwrap_or((0, 0));
        sum = Some((r + n.next()?, w + n.next()?));
    }
    sum
}

fn is_vcpu(comm: &str) -> bool {
    comm.trim_end().strip_prefix("CPU ").and_then(|r| r.split_once('/')).is_some_and(|(n, _)| n.parse::<u32>().is_ok())
}

/// For `anthem status`: what it is to be, and what QEMU's main thread is at.
pub fn status(settings: &Value, qemu_pid: Option<u32>) -> Value {
    let wanted = wanted(settings);
    let mut v = json!({"wanted": wanted, "from": if settings.get(KEY).is_some_and(|v| !v.is_null()) { "machine" } else if global().is_some() { "defaults" } else { "normal" }});
    if let Some(n) = qemu_pid.and_then(|p| nice_of(p, p)) {
        v["qemu"] = json!(n);
    }
    v
}

/// `anthem defaults`: what is set for every machine.
pub fn show_defaults() -> Value {
    json!({KEY: global().map(|n| json!(n)).unwrap_or(json!("default (0)"))})
}

pub fn check_global_key(key: &str) -> Result<()> {
    if key != KEY {
        bail!("defaults has priority only so far, not \"{key}\"");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_its_own_else_the_global_else_normal() {
        assert_eq!(of(&json!({}), None), 0);
        assert_eq!(of(&json!({}), Some(5)), 5);
        assert_eq!(of(&json!({"priority": "0"}), Some(5)), 0);
        assert_eq!(of(&json!({"priority": "-3"}), None), -3);
        assert_eq!(of(&json!({"priority": 40}), None), 19);
    }

    #[test]
    fn the_setting_takes_nice_values() {
        assert_eq!(crate::settings::check(KEY, &json!("10")).unwrap(), Some(json!("10")));
        assert_eq!(crate::settings::check(KEY, &json!("0")).unwrap(), Some(json!("0")));
        assert_eq!(crate::settings::check(KEY, &json!("default")).unwrap(), None);
        assert!(crate::settings::check(KEY, &json!("20")).is_err());
        assert!(crate::settings::check(KEY, &json!("high")).is_err());
    }

    #[test]
    fn a_refused_priority_says_where_qemu_runs() {
        let t = refused(10, 0, "Permission denied");
        assert!(t.contains("runs at nice 10, not 0") && t.contains("started at a higher nice value"), "{t}");
        assert!(!t.contains("below 0"), "0 is wanted, not less: {t}");
        assert!(!refused(0, -5, "Permission denied").contains("started at"));
    }

    #[test]
    fn waiting_vcpus_are_told_from_half_on() {
        let s = 1_000_000_000;
        // the spells measured: 14.8 s run and 27.8 s waited (the picture stood 7 s); 34 % beside it, no standstill
        assert_eq!(told(148 * s / 10, 278 * s / 10, false), Some(65));
        assert_eq!(told(66 * s, 34 * s, false), None);
        // no flicker around the limit, and none for a guest that is idle
        assert_eq!(told(55 * s, 45 * s, false), None);
        assert_eq!(told(55 * s, 45 * s, true), Some(45));
        assert_eq!(told(s / 10, s, false), None);
        assert_eq!(told(0, 0, true), None);
    }

    #[test]
    fn vcpu_threads_by_name() {
        assert!(is_vcpu("CPU 0/KVM\n") && is_vcpu("CPU 11/TCG"));
        assert!(!is_vcpu("qemu-system-x86") && !is_vcpu("CPU x/KVM") && !is_vcpu("IO iothread0"));
    }

    // a thread named as QEMU's vCPUs are, on a CPU with a busy one beside it: its waiting is counted
    #[cfg(target_os = "linux")]
    #[test]
    fn a_vcpu_threads_waiting_is_counted() {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cpu = unsafe { libc::sched_getcpu() } as usize;
        let spin = |name: &str| {
            let stop = stop.clone();
            std::thread::Builder::new().name(name.into()).spawn(move || unsafe {
                let mut one: libc::cpu_set_t = std::mem::zeroed();
                libc::CPU_SET(cpu, &mut one);
                libc::sched_setaffinity(0, std::mem::size_of_val(&one), &one);
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    std::hint::spin_loop();
                }
            })
        };
        let threads = [spin("CPU 0/KVM").unwrap(), spin("beside").unwrap()];
        std::thread::sleep(std::time::Duration::from_millis(600));
        let t = vcpu_times(std::process::id());
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        threads.into_iter().for_each(|t| t.join().unwrap());
        let (ran, waited) = t.unwrap();
        assert!(ran > 0 && waited > 50_000_000, "ran {ran} ns, waited {waited} ns");
    }

    #[test]
    fn this_process_nice_is_read() {
        let me = std::process::id();
        let n = nice_of(me, me).unwrap();
        assert!((-20..=19).contains(&n));
    }
}
