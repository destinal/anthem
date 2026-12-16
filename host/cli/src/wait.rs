//! `anthem wait ID adb|off|panic [--timeout S]`: stays until the machine is that far, for a script
//! that starts a machine and then wants something of it. One line on standard output says how
//! it ended, and the exit status says the same to a program:
//!
//! - 0: reached.
//! - 1: not within the time.
//! - 2: it cannot come any more - the machine went off, or its kernel panicked, while adb was
//!   waited for; it went off while a panic was waited for.
//! - 3: nothing to wait for (no such machine, a machine without adb): said on standard error.

use anthem_core::adb::{self, Connection};
use anthem_core::machine::Machine;
use anyhow::{anyhow, bail, Result};
use std::time::{Duration, Instant};

const USAGE: &str = "wait ID adb|off|panic [--timeout SECONDS]";
/// Long enough for a start to the desktop on a slow disk; a script that knows better says so.
const TIMEOUT: f64 = 300.0;

/// What the machine's kernel said first when it panicked (the run reads it off the console), or
/// that QEMU was told of a panic (pvpanic); None: no panic.
fn panic(status: &serde_json::Value) -> Option<String> {
    let seen = &status["run"]["panic"];
    if !seen.is_null() {
        return Some(seen["line"].as_str().unwrap_or("the kernel panicked").to_string());
    }
    (status["state"] == "panicked").then(|| "the guest's kernel reported a panic to QEMU".to_string())
}

/// An adb command succeeds through the machine's adb port: the guest is up as far as its daemon,
/// and a shell runs.
fn adb_answers(m: &Machine) -> Result<()> {
    match Connection::to(m)?.run_status("true")? {
        (_, Some(0) | None) => Ok(()),
        (_, Some(n)) => bail!("`true` ended with status {n} in the guest"),
    }
}

/// The exit status (see the top of this file).
pub fn run(args: &[String]) -> i32 {
    match wait(args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("anthem: {e:#}");
            3
        }
    }
}

fn wait(args: &[String]) -> Result<i32> {
    let mut words = Vec::new();
    let mut timeout = TIMEOUT;
    let mut rest = args.iter().skip(1);
    while let Some(a) = rest.next() {
        if a == "--timeout" {
            let s = rest.next().ok_or_else(|| anyhow!("--timeout SECONDS"))?;
            timeout =
                s.parse().ok().filter(|t: &f64| t.is_finite() && *t >= 0.0).ok_or_else(|| anyhow!("--timeout {s}: a number of seconds"))?;
        } else if a.starts_with("--") {
            bail!("{USAGE} (not {a})");
        } else {
            words.push(a.as_str());
        }
    }
    let [id, want] = words.as_slice() else { bail!("{USAGE}") };
    if !["adb", "off", "panic"].contains(want) {
        bail!("{USAGE} (not \"{want}\")");
    }
    let m = Machine::open(id)?;
    let name = m.name();
    if *want == "adb" && adb::port(&m).is_none() {
        bail!("\"{name}\" has no adb to wait for (set {} adb=on; it is there from the next start)", m.id);
    }
    let began = Instant::now();
    let after = |began: Instant| format!("{:.0} s", began.elapsed().as_secs_f64());
    loop {
        // (read anew each time: a start gives the machine other ports when its own are taken)
        let m = Machine::open(id)?;
        let status = m.status();
        // (a suspended machine's QEMU has ended too: nothing more comes from it until it is resumed)
        let off = status["state"] == "off" || status["state"] == "suspended";
        let panicked = panic(&status);
        let now = match *want {
            "off" if off => {
                println!("off: \"{name}\" is {}", if status["state"] == "suspended" { "suspended" } else { "switched off" });
                return Ok(0);
            }
            "panic" | "adb" if panicked.is_some() => {
                println!("{}: {}", if *want == "panic" { "panic" } else { "panicked" }, panicked.unwrap_or_default());
                return Ok(if *want == "panic" { 0 } else { 2 });
            }
            "panic" | "adb" if off => {
                println!("off: \"{name}\" is switched off{}", if *want == "adb" { "" } else { ", and no panic was seen" });
                return Ok(2);
            }
            "adb" => match adb_answers(&m) {
                Ok(()) => {
                    println!("adb: \"{name}\" answers on 127.0.0.1:{} (after {})", adb::port(&m).unwrap_or(0), after(began));
                    return Ok(0);
                }
                Err(e) => format!("{e:#}"),
            },
            _ => format!("\"{name}\" is {}", status["state"].as_str().unwrap_or("running")),
        };
        if began.elapsed().as_secs_f64() >= timeout {
            println!("timed out after {}: {now}", after(began));
            return Ok(1);
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::panic;
    use serde_json::json;

    #[test]
    fn a_panic_is_the_consoles_line_or_qemus_word() {
        let seen =
            json!({"state": "running", "run": {"status": "running", "panic": {"at": 1.0, "line": "panic(cpu 0 caller 0x1): Kernel trap"}}});
        assert_eq!(panic(&seen).as_deref(), Some("panic(cpu 0 caller 0x1): Kernel trap"));
        assert!(panic(&json!({"state": "panicked", "run": {"status": "guest-panicked"}})).is_some());
        assert!(panic(&json!({"state": "running", "run": {"status": "running"}})).is_none());
        assert!(panic(&json!({"state": "off"})).is_none());
    }
}
