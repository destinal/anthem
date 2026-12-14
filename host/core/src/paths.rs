//! Where things are: the work folder with the machines, QEMU, the helper programs.

use std::path::{Path, PathBuf};

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

/// The platform's place for an application's data.
fn app_data() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local").join("share")).join("anthem")
}

/// $ANTHEM_WORK; else ~/anthem-work where that exists (a build from source); else the platform's
/// place for an application's data.
pub fn work() -> PathBuf {
    if let Some(w) = std::env::var_os("ANTHEM_WORK") {
        return PathBuf::from(w);
    }
    let dev = home().join("anthem-work");
    if dev.is_dir() {
        return dev;
    }
    app_data()
}

pub fn machines() -> PathBuf {
    work().join("machines")
}

/// What Anthem keeps of its own between machines (`work.json`: the engine's checkout, choices made once).
pub fn work_file() -> PathBuf {
    work().join("work.json")
}

/// This program's file. On Linux, once the file was replaced while the program ran (an update
/// installed under a running machine), the system names it "<path> (deleted)"; the program now at
/// the original path is the one to start again, so that path is given.
pub fn own_exe() -> std::io::Result<PathBuf> {
    std::env::current_exe().map(undeleted)
}

fn undeleted(me: PathBuf) -> PathBuf {
    if !me.exists() {
        if let Some(p) = me.to_str().and_then(|s| s.strip_suffix(" (deleted)")).map(PathBuf::from) {
            if p.is_file() {
                return p;
            }
        }
    }
    me
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

/// A program on the PATH.
pub fn on_path(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(name)).find(|f| f.is_file()))
}

/// The places a QEMU of Anthem's own is looked for, in order: $ANTHEM_QEMU (the program, or the
/// folder it is in), beside this program (a package), the build in the work folder (build.sh).
pub fn qemu_places() -> Vec<PathBuf> {
    let mut places = Vec::new();
    if let Some(d) = std::env::var_os("ANTHEM_QEMU") {
        places.push(PathBuf::from(d));
    }
    if let Some(d) = exe_dir() {
        places.push(d.join("qemu"));
        places.push(d.join("../lib/anthem/qemu"));
    }
    places.push(work().join("qemu").join("build"));
    places
}

/// qemu-system-x86_64: one of `qemu_places`, else the system's (true: it is Anthem's own, which
/// has the changes the modern VirtIO devices need with macOS; false: the system's, which has not).
pub fn qemu() -> anyhow::Result<(PathBuf, bool)> {
    const NAME: &str = "qemu-system-x86_64";
    for p in qemu_places() {
        if p.is_file() {
            return Ok((p, true));
        }
        if p.join(NAME).is_file() {
            return Ok((p.join(NAME), true));
        }
    }
    if let Some(p) = on_path(NAME) {
        return Ok((p, false));
    }
    anyhow::bail!(
        "{NAME} was not found (looked in {} and on the PATH); build.sh builds Anthem's",
        qemu_places().iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")
    )
}

/// A helper program of the system's that is not always on the PATH (virtiofsd lives in /usr/lib
/// or /usr/libexec).
pub fn helper(name: &str) -> Option<PathBuf> {
    on_path(name).or_else(|| ["/usr/lib", "/usr/libexec", "/usr/lib/qemu"].iter().map(|d| Path::new(d).join(name)).find(|f| f.is_file()))
}

/// The UEFI firmware (code, the variables' template): the first pair that is there.
pub fn firmware() -> Option<(PathBuf, PathBuf)> {
    let pairs = [
        ("/usr/share/OVMF/OVMF_CODE_4M.fd", "/usr/share/OVMF/OVMF_VARS_4M.fd"),
        ("/usr/share/edk2/x64/OVMF_CODE.4m.fd", "/usr/share/edk2/x64/OVMF_VARS.4m.fd"),
        ("/usr/share/edk2/ovmf/OVMF_CODE.fd", "/usr/share/edk2/ovmf/OVMF_VARS.fd"),
        ("/usr/share/OVMF/OVMF_CODE.fd", "/usr/share/OVMF/OVMF_VARS.fd"),
    ];
    pairs.iter().map(|(c, v)| (PathBuf::from(c), PathBuf::from(v))).find(|(c, v)| c.is_file() && v.is_file())
}

static AM_CLI: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Said by the command line tool about itself, so that `cli` is this very program.
pub fn i_am_the_cli() {
    AM_CLI.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// This project's command line tool ("anthem"), which also keeps a running machine together: this
/// program if it is that, else beside it, else where a build from source leaves it.
pub fn cli() -> PathBuf {
    const NAME: &str = "anthem";
    if let Ok(me) = own_exe() {
        if AM_CLI.load(std::sync::atomic::Ordering::SeqCst) {
            return me;
        }
        if let Some(d) = me.parent() {
            let p = d.join(NAME);
            if p.is_file() && p != me {
                return p;
            }
            // a build from source: the window in gui/build, this in host/target/release
            for kind in ["release", "debug"] {
                let c = d.join("../../host/target").join(kind).join(NAME);
                if c.is_file() {
                    return c;
                }
            }
        }
    }
    if let Some(p) = option_env!("CARGO_MANIFEST_DIR") {
        for kind in ["release", "debug"] {
            let c = Path::new(p).join("../target").join(kind).join(NAME);
            if c.is_file() {
                return c;
            }
        }
    }
    PathBuf::from(NAME)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    #[test]
    fn a_replaced_program_is_found_at_its_path() {
        let d = std::env::temp_dir().join(format!("anthem-undeleted-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let file = d.join("anthem");
        std::fs::write(&file, b"x").unwrap();
        let gone = PathBuf::from(format!("{} (deleted)", file.display()));
        assert_eq!(super::undeleted(gone.clone()), file);
        assert_eq!(super::undeleted(file.clone()), file);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(super::undeleted(gone.clone()), gone);
        let _ = std::fs::remove_dir_all(&d);
    }
}
