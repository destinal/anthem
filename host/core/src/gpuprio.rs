//! High-priority GPU queues for a guest's Vulkan (the setting `gpu_priority=high`, gpu=virtio-3d).
//!
//! A guest asks for a queue's priority (VK_KHR_global_priority) and Venus passes the request to this computer's
//! driver, in virglrenderer's render server: the process QEMU starts for Venus, which makes the host's Vulkan device.
//! NVIDIA's driver grants HIGH and REALTIME only to a process with CAP_SYS_NICE in effect (otherwise
//! VK_ERROR_NOT_PERMITTED, and the guest gets the normal priority); so does the AMD kernel driver for context
//! priorities above normal.
//!
//! So `anthem install-qemu` puts two programs in a root-owned folder (`PREFIX`, by sudo, once and after each build of
//! virglrenderer): a copy of the render server, and `anthem-render-server` (qemu/render-server-launch.c), which has
//! the file capability cap_sys_nice+p and starts only the render server beside it, with CAP_SYS_NICE alone, as the
//! user, and with an environment of its own making (see the program for the details). A machine with
//! gpu_priority=high has QEMU's virglrenderer start the render server through it (RENDER_SERVER_EXEC_PATH). QEMU
//! itself gets no capability: what holds it is the one process that makes the Vulkan device and reads the guest's
//! Venus commands, and nothing the user can write decides what runs with it.
//!
//! What CAP_SYS_NICE allows besides (capabilities(7)): changing the nice value, real-time scheduling, CPU affinity and
//! I/O priority of any process of this computer, and moving any process's memory between NUMA nodes. No files, no
//! network, no root. A guest that broke into the render server (a bug in virglrenderer or the driver) could use these
//! to slow this computer down; and a high-priority guest queue goes before the desktop's own GPU work.

use anyhow::{anyhow, bail, Context, Result};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const KEY: &str = "gpu_priority";
/// Where install-qemu puts the programs: root's, outside anything the user can write.
pub const PREFIX: &str = "/opt/anthem/qemu";
const LAUNCHER: &str = "anthem-render-server";
const SERVER: &str = "virgl_render_server";

pub fn launcher() -> PathBuf {
    Path::new(PREFIX).join("libexec").join(LAUNCHER)
}

/// Root's, and writable by no one else, from the file up to /.
fn root_owned(path: &Path) -> bool {
    let mut p = Some(path);
    while let Some(here) = p {
        match std::fs::symlink_metadata(here) {
            Ok(md) if md.uid() == 0 && md.mode() & 0o022 == 0 && !md.file_type().is_symlink() => {}
            _ => return false,
        }
        p = here.parent();
    }
    true
}

/// The file has a file capability (the extended attribute security.capability).
fn has_file_caps(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return false };
    let n = unsafe { libc::getxattr(c.as_ptr(), c"security.capability".as_ptr(), std::ptr::null_mut(), 0) };
    n > 0
}

/// Ok when install-qemu was done: both programs root's, the launcher with its capability.
pub fn installed() -> Result<()> {
    let (l, s) = (launcher(), Path::new(PREFIX).join("libexec").join(SERVER));
    if !l.is_file() || !s.is_file() {
        bail!("{} is not there: anthem install-qemu puts it there (once, with sudo)", l.display());
    }
    if !root_owned(&l) || !root_owned(&s) {
        bail!("{} or {} is not root's alone (or a folder above it): anthem install-qemu again", l.display(), s.display());
    }
    if !has_file_caps(&l) {
        bail!("{} has no capability (cap_sys_nice): anthem install-qemu again", l.display());
    }
    Ok(())
}

/// The render server to copy (virglrenderer's, as build.sh builds it) and the launcher (build.sh compiles it).
fn sources() -> Result<(PathBuf, PathBuf)> {
    let work = crate::paths::work();
    let server = work.join("virgl/prefix/libexec").join(SERVER);
    let launcher = work.join("qemu/build").join(LAUNCHER);
    for f in [&server, &launcher] {
        if !f.is_file() {
            bail!("{} is not there: build.sh builds it (with gpu=virtio-3d's 3D, ANTHEM_3D not off)", f.display());
        }
        // (a library path of its own would let what is there run with the capability: none, only the system's)
        let dynamic = Command::new("readelf").args(["-d", &f.to_string_lossy()]).output().context("readelf (binutils) is needed")?;
        let text = String::from_utf8_lossy(&dynamic.stdout);
        if text.contains("(RPATH)") || text.contains("(RUNPATH)") {
            bail!("{} has a library path of its own (RPATH/RUNPATH): not installed with a capability", f.display());
        }
    }
    Ok((server, launcher))
}

/// The commands install-qemu runs with sudo, in order.
pub fn install_commands() -> Result<Vec<Vec<String>>> {
    let (server, launch) = sources()?;
    let libexec = format!("{PREFIX}/libexec");
    let empty = format!("{PREFIX}/share/anthem-empty");
    let s = |v: &[&str]| v.iter().map(|w| w.to_string()).collect::<Vec<_>>();
    Ok(vec![
        s(&["install", "-d", "-o", "root", "-g", "root", "-m", "0755", &libexec, &empty]),
        s(&["install", "-o", "root", "-g", "root", "-m", "0755", &server.to_string_lossy(), &format!("{libexec}/{SERVER}")]),
        s(&["install", "-o", "root", "-g", "root", "-m", "0755", &launch.to_string_lossy(), &format!("{libexec}/{LAUNCHER}")]),
        s(&["setcap", "cap_sys_nice+p", &format!("{libexec}/{LAUNCHER}")]),
    ])
}

/// `anthem install-qemu`: the commands said, then run with sudo (which asks for the password itself).
pub fn install(dry_run: bool) -> Result<()> {
    let cmds = install_commands()?;
    for c in &cmds {
        println!("sudo {}", c.join(" "));
    }
    if dry_run {
        return Ok(());
    }
    for c in &cmds {
        let st = Command::new("sudo").args(c).status().context("sudo could not be started")?;
        if !st.success() {
            bail!("sudo {} failed ({st})", c.join(" "));
        }
    }
    installed().map_err(|e| anyhow!("installed, but: {e}"))?;
    println!("gpu_priority=high can be used now (anthem set ID gpu_priority=high)");
    Ok(())
}

/// QEMU's environment for a machine that asks for high-priority GPU queues.
pub fn env_for(settings: &serde_json::Value) -> Result<Option<(String, String)>> {
    let text = |k: &str| crate::settings::text(settings, k);
    if text(KEY) != "high" || text("gpu") != "virtio-3d" {
        return Ok(None);
    }
    installed().map_err(|e| anyhow!("gpu_priority=high: {e}"))?;
    Ok(Some(("RENDER_SERVER_EXEC_PATH".to_string(), launcher().to_string_lossy().to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_root_folders_count() {
        assert!(root_owned(Path::new("/usr/bin")));
        assert!(!root_owned(&std::env::temp_dir().join("nothing-here")));
        let me = std::env::current_exe().unwrap();
        assert!(!root_owned(&me) || unsafe { libc::geteuid() } == 0);
    }

    #[test]
    fn nothing_without_the_setting() {
        let s = serde_json::json!({"gpu": "virtio-3d"});
        assert!(env_for(&s).unwrap().is_none());
        let std = serde_json::json!({"gpu": "std", "gpu_priority": "high"});
        assert!(env_for(&std).unwrap().is_none());
    }
}
