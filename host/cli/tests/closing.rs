//! `anthem run` with a stand-in for QEMU that dies of a signal while it closes: with the guest's
//! own shutdown reported before, the machine is switched off; without it, that is a crash.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

const FAKE: &str = r#"#!/usr/bin/env python3
import json, os, signal, socket, sys, time
if not any("run-qmp.sock" in a for a in sys.argv):
    sys.exit(0)
reason, guest = os.environ["FAKE_REASON"], os.environ["FAKE_REASON"].startswith("guest-")
s = socket.socket(socket.AF_UNIX)
s.bind("run-qmp.sock")
s.listen()
c = s.accept()[0]
f = c.makefile("rw")
def say(x):
    f.write(json.dumps(x) + "\n")
    f.flush()
say({"QMP": {}})
f.readline()
say({"return": {}})
if os.environ["FAKE_WHEN"] == "answering":
    f.readline()
if reason != "none":
    say({"event": "SHUTDOWN", "data": {"guest": guest, "reason": reason}})
signal.signal(signal.SIGSEGV, signal.SIG_DFL)
os.kill(os.getpid(), signal.SIGSEGV)
"#;

fn anthem(home: &Path, env: &[(&str, &str)], args: &[&str]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_anthem"));
    c.args(args).env("HOME", home).env("ANTHEM_WORK", home.join("work")).env("ANTHEM_QEMU", home.join("qemu-system-x86_64"));
    for v in ["XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME", "XDG_RUNTIME_DIR"] {
        c.env(v, home.join(v));
    }
    c.envs(env.iter().copied()).output().unwrap()
}

/// `anthem run` against the stand-in; `reason` of its SHUTDOWN event ("none": no event), sent `when`.
fn run(name: &str, reason: &str, when: &str) -> (bool, String) {
    let home = std::env::temp_dir().join(format!("ac-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let qemu = home.join("qemu-system-x86_64");
    std::fs::write(&qemu, FAKE).unwrap();
    std::fs::set_permissions(&qemu, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::File::create(home.join("disk.raw")).unwrap().set_len(1 << 20).unwrap();
    let disk = format!("disk={}", home.join("disk.raw").display());
    let made = anthem(
        &home,
        &[],
        &[
            "create",
            "m",
            &disk,
            "stick=none",
            "screen=vnc",
            "gpu=std",
            "audio=none",
            "sound=off",
            "disk_bus=nvme",
            "nic=e1000e",
            "input=usb",
        ],
    );
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    let out = anthem(&home, &[("FAKE_REASON", reason), ("FAKE_WHEN", when)], &["run", "m"]);
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let _ = std::fs::remove_dir_all(&home);
    (out.status.success(), said)
}

#[test]
fn a_crash_while_closing_after_the_guests_shutdown_is_a_machine_switched_off() {
    // the event left unread when QEMU is gone, and read in place of an answer
    for when in ["at-once", "answering"] {
        let (ok, said) = run(&when[..2], "guest-shutdown", when);
        assert!(ok && said.contains("crashed while closing") && !said.contains("ended by itself"), "{when}: {said}");
    }
}

#[test]
fn a_crash_without_a_reported_shutdown_is_shown() {
    for reason in ["none", "host-signal"] {
        let (ok, said) = run(reason, reason, "answering");
        assert!(!ok && said.contains("QEMU ended by itself"), "{reason}: {said}");
    }
}
