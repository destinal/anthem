//! The ports of this computer (and vsock CIDs) that machines keep, chosen across all of Anthem's
//! work folders. A work folder ($ANTHEM_WORK) knows only its own machines, so a machine made in
//! another folder could be given a port one of them keeps, and of two such machines the one started
//! second failed (the first had not bound its ports yet when the second looked). The folders that
//! gave out ports are written down in one file of this computer, and a machine's ports are chosen and
//! saved under a lock beside it, away from those every machine of every such folder keeps.

use anyhow::{anyhow, Context, Result};
use serde_json::{json, Value};
use std::fs::File;
use std::path::{Path, PathBuf};

/// The first port of this computer given to a machine's adb. Not in 5555..5585: the adb servers
/// of this computer search that range for Android emulators, and a machine listening there is in
/// everyone's `adb devices` as "emulator-5554 offline".
pub const ADB_FROM: u64 = 6555;

/// The port can be listened on now (nothing else of this computer has it).
pub fn free_now(port: u64) -> bool {
    port <= u16::MAX as u64 && std::net::TcpListener::bind(("127.0.0.1", port as u16)).is_ok()
}

/// $ANTHEM_STATE; else $XDG_STATE_HOME/anthem; else ~/.local/state/anthem. Tests get a folder of
/// their own, so that they never write to this computer's list.
pub fn state_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("ANTHEM_STATE") {
        return PathBuf::from(d);
    }
    if cfg!(test) {
        return std::env::temp_dir().join(format!("anthem-state-test-{}", std::process::id()));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local").join("state")).join("anthem")
}

fn same(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// The list of work folders, held: no other Anthem chooses ports until this is dropped.
pub struct Held {
    _lock: File,
    folders: Vec<PathBuf>,
}

/// Locks the list in `state`, puts `work` on it and leaves out folders that have no machines any more.
pub fn hold(state: &Path, work: &Path) -> Result<Held> {
    std::fs::create_dir_all(state).with_context(|| format!("making {}", state.display()))?;
    let lock = File::options().create(true).truncate(false).write(true).open(state.join("ports.lock"))?;
    lock.lock().with_context(|| format!("locking {}", state.join("ports.lock").display()))?;
    let list = state.join("work-folders");
    let text = std::fs::read_to_string(&list).unwrap_or_default();
    let mut folders: Vec<PathBuf> = Vec::new();
    for f in text.lines().map(str::trim).filter(|l| !l.is_empty()).map(PathBuf::from).chain([same(work)]) {
        if f.join("machines").is_dir() && !folders.contains(&f) {
            folders.push(f);
        }
    }
    let new: String = folders.iter().map(|f| format!("{}\n", f.display())).collect();
    if new != text {
        let tmp = state.join("work-folders.new");
        std::fs::write(&tmp, new)?;
        std::fs::rename(tmp, &list)?;
    }
    Ok(Held { _lock: lock, folders })
}

/// What another machine keeps: its folder and its machine.json.
pub struct Claim {
    pub dir: PathBuf,
    pub meta: Value,
}

impl Held {
    /// Every machine of every folder on the list but the one in `own`.
    pub fn others(&self, own: &Path) -> Vec<Claim> {
        let own = same(own);
        let mut out = Vec::new();
        for f in &self.folders {
            for e in std::fs::read_dir(f.join("machines")).into_iter().flatten().flatten() {
                let dir = e.path();
                if dir == own {
                    continue;
                }
                if let Some(meta) = std::fs::read(dir.join("machine.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
                    out.push(Claim { dir, meta });
                }
            }
        }
        out
    }
}

fn who(c: &Claim) -> String {
    let name =
        c.meta["name"].as_str().map(str::to_string).unwrap_or_else(|| c.dir.file_name().unwrap_or_default().to_string_lossy().into());
    format!("the machine \"{name}\" ({}) keeps it", c.dir.display())
}

/// Gives `meta` (a machine.json) its adb ports and vsock CID: those it has where no other machine
/// keeps them and, for the ports, nothing on this computer has them now; else the first that are
/// free. Returns what was moved, said for the user.
pub fn choose(meta: &mut Value, others: &[Claim], free: &dyn Fn(u64) -> bool) -> Result<Vec<String>> {
    const PORTS: [&str; 2] = ["adb_port", "adb_net_port"];
    let holder = |p: u64| others.iter().find(|c| PORTS.iter().any(|k| c.meta[*k].as_u64() == Some(p)));
    let mut used: Vec<u64> = others.iter().flat_map(|c| PORTS.iter().filter_map(|k| c.meta[*k].as_u64())).collect();
    let mut notes = Vec::new();
    for (key, what) in [("adb_port", "adb"), ("adb_net_port", "adb over the guest's network")] {
        let had = meta[key].as_u64();
        if let Some(p) = had.filter(|p| !used.contains(p) && free(*p)) {
            used.push(p);
            continue;
        }
        let p = (ADB_FROM..ADB_FROM + 2000)
            .find(|p| !used.contains(p) && free(*p))
            .ok_or_else(|| anyhow!("no free port from {ADB_FROM} up for {what}"))?;
        if let Some(old) = had {
            let why = holder(old).map(who).unwrap_or_else(|| "it is in use on this computer".into());
            notes.push(format!("Port {old} was taken ({why}): {what} is on port {p} now."));
        }
        used.push(p);
        meta[key] = json!(p);
    }
    let cids: Vec<u64> = others.iter().filter_map(|c| c.meta["vsock_cid"].as_u64()).collect();
    let had = meta["vsock_cid"].as_u64();
    if had.map_or(true, |c| cids.contains(&c)) {
        let c = (ADB_FROM..).find(|c| !cids.contains(c)).unwrap_or(ADB_FROM);
        if let Some(old) = had {
            let why = others.iter().find(|o| o.meta["vsock_cid"].as_u64() == Some(old)).map(who).unwrap_or_default();
            notes.push(format!("vsock CID {old} was taken ({why}): the machine's CID is {c} now."));
        }
        meta["vsock_cid"] = json!(c);
    }
    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("anthem-ports-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn machine(work: &Path, id: &str, meta: Value) -> PathBuf {
        let dir = work.join("machines").join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("machine.json"), meta.to_string()).unwrap();
        dir
    }

    #[test]
    fn two_work_folders_never_share_a_port() {
        let d = scratch("two");
        let (a, b, state) = (d.join("a"), d.join("b"), d.join("state"));
        let all = |_: u64| true;
        machine(&a, "ma", json!({"name": "ma", "adb_port": 6555, "adb_net_port": 6556, "vsock_cid": 6555}));
        let mb = machine(&b, "mb", json!({"name": "mb", "adb_port": 6555, "adb_net_port": 6556, "vsock_cid": 6555}));
        // the first folder alone: its machine keeps what it has
        let held = hold(&state, &a).unwrap();
        let mut m: Value = serde_json::from_slice(&std::fs::read(a.join("machines/ma/machine.json")).unwrap()).unwrap();
        assert!(choose(&mut m, &held.others(&a.join("machines/ma")), &all).unwrap().is_empty());
        drop(held);
        // the second folder's machine moves, and says why
        let held = hold(&state, &b).unwrap();
        let mut m: Value = serde_json::from_slice(&std::fs::read(mb.join("machine.json")).unwrap()).unwrap();
        let notes = choose(&mut m, &held.others(&mb), &all).unwrap();
        assert_eq!((m["adb_port"].as_u64(), m["adb_net_port"].as_u64(), m["vsock_cid"].as_u64()), (Some(6557), Some(6558), Some(6556)));
        assert_eq!(notes.len(), 3, "{notes:?}");
        assert!(
            notes[0].starts_with("Port 6555 was taken (the machine \"ma\"") && notes[0].ends_with("adb is on port 6557 now."),
            "{notes:?}"
        );
        // a new machine of the second folder: away from both
        let mut n = json!({"name": "new"});
        std::fs::write(mb.join("machine.json"), m.to_string()).unwrap();
        assert!(choose(&mut n, &held.others(&b.join("machines/new")), &all).unwrap().is_empty());
        assert_eq!((n["adb_port"].as_u64(), n["adb_net_port"].as_u64(), n["vsock_cid"].as_u64()), (Some(6559), Some(6560), Some(6557)));
        drop(held);
        // a folder whose machines are gone leaves the list
        std::fs::remove_dir_all(&a).unwrap();
        drop(hold(&state, &b).unwrap());
        let list = std::fs::read_to_string(state.join("work-folders")).unwrap();
        assert_eq!(list, format!("{}\n", same(&b).display()));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_port_another_program_has_is_left() {
        let taken = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let p = taken.local_addr().unwrap().port() as u64;
        let q = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port() as u64;
        let mut m = json!({"adb_port": p, "adb_net_port": q, "vsock_cid": 9});
        let notes = choose(&mut m, &[], &free_now).unwrap();
        let now = m["adb_port"].as_u64().unwrap();
        assert!((ADB_FROM..ADB_FROM + 2000).contains(&now) && free_now(now), "{m}");
        assert_eq!(m["adb_net_port"].as_u64(), Some(q), "{m}");
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].starts_with(&format!("Port {p} was taken (it is in use on this computer): adb is on port {now}")), "{notes:?}");
        assert_eq!(m["vsock_cid"].as_u64(), Some(9));
        // nothing claimed, the first free port skipped where another program has it
        let mut n = json!({});
        choose(&mut n, &[], &|p| p != ADB_FROM).unwrap();
        assert_eq!((n["adb_port"].as_u64(), n["adb_net_port"].as_u64(), n["vsock_cid"].as_u64()), (Some(6556), Some(6557), Some(6555)));
    }

    #[test]
    fn the_lock_keeps_two_folders_apart() {
        // two folders choosing at the same time, each saving under the lock: never the same port
        let d = scratch("race");
        let state = d.join("state");
        let threads: Vec<_> = (0..2)
            .map(|i| {
                let (w, state) = (d.join(format!("w{i}")), state.clone());
                std::fs::create_dir_all(w.join("machines")).unwrap();
                std::thread::spawn(move || {
                    for j in 0..5 {
                        let held = hold(&state, &w).unwrap();
                        let dir = w.join("machines").join(format!("m{j}"));
                        let mut m = json!({});
                        choose(&mut m, &held.others(&dir), &|_| true).unwrap();
                        machine(&w, &format!("m{j}"), m);
                    }
                })
            })
            .collect();
        threads.into_iter().for_each(|t| t.join().unwrap());
        let held = hold(&state, &d.join("w0")).unwrap();
        let mut ports: Vec<u64> =
            held.others(&d).iter().flat_map(|c| [c.meta["adb_port"].as_u64().unwrap(), c.meta["adb_net_port"].as_u64().unwrap()]).collect();
        assert_eq!(ports.len(), 20);
        ports.sort();
        ports.dedup();
        assert_eq!(ports.len(), 20);
        drop(held);
        let _ = std::fs::remove_dir_all(&d);
    }
}
