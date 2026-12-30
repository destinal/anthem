//! What Anthem does inside the guest once it answers, after every start of the guest's system: the
//! parts of a setting that QEMU's command line cannot do.
//!
//! - `share`: the shared folder is mounted (`mount_virtiofs TAG /Volumes/TAG`).
//! - `vsock`: the guest's receive buffer for vsock is set to 256 KiB. With macOS's own 512 KiB a
//!   stream from a Linux socket with the default buffer stops after 256 KiB: xnu sends its next
//!   credit only when the reader is within 64 KiB of what it advertised, and Linux never sends
//!   past its own buffer (seen with macOS 27.3, qemu/RECIPES.md).
//!
//! And one thing is asked, not done: which build of macOS it is (`sw_vers`), which is written into the
//! machine's folder (versions.rs: the build of the system on its disk).
//!
//! They go through the machine's adb console, as root, so a machine without adb gets none of them
//! (its status says so). What was done, and what the guest said, is in `run/guest.json`.

use crate::machine::Machine;
use crate::{adb, adbfiles, adblink, settings, vdisk, versions};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// What is written down of the fixes of this start (`Machine::status`'s "guest").
pub const STATE_FILE: &str = "guest.json";

/// The virtual disk was increased (vdisk.rs): the guest takes the space.
const EXTEND: &str = "the APFS container over all of the virtual disk";

/// A word for the guest's shell, whatever is in it.
fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// (what it is, the command): what a machine's settings ask to be done in its guest.
pub fn fixes(set: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let share = settings::text(set, "share");
    if !share.is_empty() {
        let tag = settings::text(set, "share_tag");
        let (at, tag) = (quoted(&format!("/Volumes/{tag}")), quoted(&tag));
        // (mounted already after a restart of the adb daemon alone: left as it is)
        out.push((
            format!("the shared folder {share} at /Volumes/{}", settings::text(set, "share_tag")),
            format!("mkdir -p {at} && {{ mount | grep -qF \" on \"{at}\" (\" || mount_virtiofs {tag} {at}; }}"),
        ));
    }
    if settings::on(set, "vsock") {
        out.push(("vsock's receive buffer at 256 KiB".to_string(), "sysctl -w net.vsock.recvspace=262144".to_string()));
    }
    out
}

/// Does the machine's fixes each time its guest's adb daemon is a new one (the guest started, or
/// started again), until `stop`. On a thread of its own.
pub fn watch(m: &Machine, stop: Arc<AtomicBool>) {
    let mut fixes = fixes(m.settings());
    if vdisk::pending(m) {
        fixes.push((EXTEND.to_string(), vdisk::IN_GUEST.to_string()));
    }
    let (id, run): (String, PathBuf) = (m.id.clone(), m.run_dir());
    if adb::port(m).is_none() {
        if fixes.is_empty() {
            return;
        }
        let _ = std::fs::write(run.join(STATE_FILE), json!({"error": "adb is off (adb=on): nothing is done in the guest"}).to_string());
        return;
    }
    std::thread::spawn(move || {
        let mut done: Option<String> = None;
        while !stop.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_secs(1));
            // (the daemon's instance is new with every start of the guest's system)
            let instance =
                adblink::state(&run).filter(|s| s["phase"] == "connected").and_then(|s| s["instance"].as_str().map(str::to_string));
            let Some(instance) = instance.filter(|i| done.as_ref() != Some(i)) else { continue };
            let Ok(c) = Machine::open(&id).and_then(|m| adb::Connection::to(&m)) else { continue };
            if let Ok(build) = adbfiles::sh(&c, "sw_vers -buildVersion") {
                versions::guest_said(&Machine::open(&id).map(|m| m.dir).unwrap_or_default(), build.trim());
            }
            if fixes.is_empty() {
                done = Some(instance);
                continue;
            }
            let results: Vec<Value> = fixes
                .iter()
                .map(|(what, command)| match adbfiles::sh(&c, command) {
                    Ok(said) => json!({"what": what, "ok": true, "said": said.trim()}),
                    Err(e) => json!({"what": what, "ok": false, "said": format!("{e:#}")}),
                })
                .collect();
            // (once: the next start of the guest finds nothing left to extend)
            if results.iter().any(|r| r["what"] == EXTEND && r["ok"] == true) {
                if let Ok(m) = Machine::open(&id) {
                    vdisk::guest_took_it(&m.dir);
                }
                println!("the guest's APFS container has all of the virtual disk now");
                fixes.retain(|(what, _)| what != EXTEND);
            }
            for r in results.iter().filter(|r| r["ok"] == false) {
                eprintln!("in the guest, {} failed: {}", r["what"].as_str().unwrap_or(""), r["said"].as_str().unwrap_or(""));
            }
            let _ = std::fs::write(run.join(STATE_FILE), json!({"at": crate::machine::now(), "fixes": results}).to_string());
            done = Some(instance);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_settings_ask_of_the_guest() {
        assert!(fixes(&json!({})).is_empty());
        let f = fixes(&json!({"share": "/srv/my files", "share_tag": "host", "vsock": "on"}));
        assert_eq!(f.len(), 2);
        assert!(f[0].1.contains("mount_virtiofs") && f[0].1.contains("/Volumes/host"), "{}", f[0].1);
        assert_eq!(f[1].1, "sysctl -w net.vsock.recvspace=262144");
        assert_eq!(quoted("it's"), "'it'\\''s'");
    }
}
