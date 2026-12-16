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
        let mut denied = None;
        for t in tasks.flatten() {
            let Some(tid) = t.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
            let Some(now) = nice_of(self.pid, tid) else { continue };
            if now != self.wanted {
                match set(tid, self.wanted) {
                    Ok(()) => moved = moved.or(Some(now)),
                    Err(e) => denied = Some(e),
                }
            }
        }
        if self.said {
            return None;
        }
        if let Some(e) = denied {
            self.said = true;
            return Some(format!(
                "QEMU's priority could not be set to {} ({e}): below 0 needs the right to raise priority (ulimit -e, limits.conf)",
                self.wanted
            ));
        }
        let from = moved?;
        self.said = true;
        Some(format!(
            "QEMU's threads were at nice {from} (ananicy-cpp's rule for qemu-system-x86_64 sets 9): set back to {}, and kept so",
            self.wanted
        ))
    }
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
    fn this_process_nice_is_read() {
        let me = std::process::id();
        let n = nice_of(me, me).unwrap();
        assert!((-20..=19).contains(&n));
    }
}
