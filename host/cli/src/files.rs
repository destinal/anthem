//! `ls`, `push`, `pull`: files on a running machine through its adb service.

use anthem_core::adb::Connection;
use anthem_core::adbfiles::{self, Answer, Control};
use anthem_core::machine::Machine;
use anyhow::{anyhow, bail, Result};
use serde_json::json;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn size(n: u64) -> String {
    match n {
        0..=9999 => format!("{n} B"),
        10_000..=10_239_999 => format!("{:.1} KiB", n as f64 / 1024.0),
        _ => format!("{:.1} MiB", n as f64 / 1048576.0),
    }
}

/// A time of the machine's as "2026-06-19 14:03" (in UTC: the machine's clock, no zone of ours).
fn date(t: i64) -> String {
    let days = t.div_euclid(86400);
    let secs = t.rem_euclid(86400);
    // days since 1970 to a date of the calendar (Howard Hinnant's civil_from_days)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", secs / 3600, secs % 3600 / 60)
}

/// A folder's names, sorted; `json`: as an object for a program (sizes in bytes, times in
/// seconds since 1970, a link's target where it could be read).
pub fn ls(m: &Machine, path: &str, json: bool) -> Result<()> {
    let c = Connection::to(m)?;
    let mut l = adbfiles::list(&c, path)?;
    l.entries.sort_by(|a, b| a.name.cmp(&b.name));
    if json {
        let entries: Vec<_> = l
            .entries
            .iter()
            .map(|e| {
                json!({"name": e.name, "kind": e.kind(), "mode": adbfiles::mode_text(e.mode), "permissions": format!("{:o}", e.mode & 0o7777),
                       "size": e.size, "mtime": e.mtime, "target": l.targets.get(&e.name)})
            })
            .collect();
        let space = adbfiles::space(&c, &l.path).ok();
        let v = json!({"path": l.path, "entries": entries, "bytes": space.map(|s| s.0), "free": space.map(|s| s.1)});
        println!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(());
    }
    for e in &l.entries {
        let target = l.targets.get(&e.name).map(|t| format!(" -> {t}")).unwrap_or_default();
        println!("{} {:>11} {}  {}{}", adbfiles::mode_text(e.mode), e.size, date(e.mtime), e.name, target);
    }
    if let Ok((all, free)) = adbfiles::space(&c, &l.path) {
        eprintln!("{} name(s); {} free of {}", l.entries.len(), size(free), size(all));
    }
    Ok(())
}

/// Copies and says how it goes; an error if something was not copied.
fn copy(
    names: &[String],
    skip_existing: bool,
    work: impl FnOnce(&dyn Fn(&adbfiles::Conflict) -> Answer, &Control) -> Result<()>,
) -> Result<()> {
    let ctl = Arc::new(Control::new());
    let watcher = {
        let ctl = ctl.clone();
        let live = std::io::stderr().is_terminal();
        std::thread::spawn(move || loop {
            let p = ctl.progress();
            if live && !p.phase.is_empty() {
                let ((b, bt), (f, ft)) = (p.bytes(), p.files());
                eprint!(
                    "\r\x1b[K{} of {}, file {} of {}  {}",
                    size(b),
                    size(bt),
                    (f + 1).min(ft),
                    ft,
                    p.current.chars().rev().take(50).collect::<Vec<_>>().into_iter().rev().collect::<String>()
                );
                let _ = std::io::stderr().flush();
            }
            if p.phase == "done" {
                if live {
                    eprint!("\r\x1b[K");
                }
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
        })
    };
    let decide = move |c: &adbfiles::Conflict| {
        if skip_existing {
            Answer::Skip
        } else {
            let _ = c;
            Answer::Overwrite
        }
    };
    let r = work(&decide, &ctl);
    if r.is_err() {
        ctl.cancel();
    }
    // (a copy that could not begin never says "done")
    if r.is_ok() {
        let _ = watcher.join();
    }
    r?;
    let p = ctl.progress();
    for (i, name) in p.items.iter().zip(names) {
        for n in &i.notes {
            eprintln!("note: {n}");
        }
        for e in &i.errors {
            eprintln!("not copied: {e}");
        }
        println!(
            "{name}: {} - {} file(s), {}{}",
            i.state,
            i.files,
            size(i.bytes),
            if i.skipped > 0 { format!(", {} already there and skipped", i.skipped) } else { String::new() }
        );
    }
    if !p.fatal.is_empty() {
        bail!("{}", p.fatal);
    }
    if p.failed() {
        bail!("not everything was copied");
    }
    Ok(())
}

/// The arguments without "-n", and whether it was among them.
fn flags(args: &[String]) -> (Vec<String>, bool) {
    (args.iter().filter(|a| *a != "-n").cloned().collect(), args.iter().any(|a| a == "-n"))
}

/// Whether a path on the machine is a folder, or a link to one (/tmp on macOS).
fn remote_folder(c: &Connection, path: &str) -> Result<bool> {
    let mut s = adbfiles::Sync::open(c)?;
    let is = match s.stat(path)? {
        Some(e) if e.is_dir() => true,
        Some(e) if e.is_link() => s.list_raw(path)?.is_some(),
        _ => false,
    };
    s.quit();
    Ok(is)
}

/// `push ID [-n] LOCAL... REMOTE`, as cp has it: into REMOTE where that is a folder of the
/// machine; else REMOTE is the place and name of the one file or folder sent.
pub fn push(m: &Machine, args: &[String]) -> Result<()> {
    let (args, skip) = flags(args);
    let Some((dest, sources)) = args.split_last().filter(|(_, s)| !s.is_empty()) else { bail!("push ID [-n] LOCAL... REMOTE") };
    let c = Connection::to(m)?;
    let dest = adbfiles::clean(dest)?;
    let paths: Vec<PathBuf> = sources.iter().map(PathBuf::from).collect();
    if remote_folder(&c, &dest)? {
        return copy(sources, skip, |decide, ctl| adbfiles::push(&c, &paths, &dest, decide, ctl));
    }
    let [one] = paths.as_slice() else { bail!("{dest}: no such folder on the machine (several things are copied into a folder)") };
    let named = [(one.clone(), adbfiles::base(&dest).to_string())];
    copy(sources, skip, |decide, ctl| adbfiles::push_as(&c, &named, adbfiles::parent(&dest), decide, ctl))
}

/// `pull ID [-n] REMOTE... LOCAL`, as cp has it: into LOCAL where that is a folder of this
/// computer; else LOCAL is the place and name of the one file or folder fetched.
pub fn pull(m: &Machine, args: &[String]) -> Result<()> {
    let (args, skip) = flags(args);
    let Some((dest, sources)) = args.split_last().filter(|(_, s)| !s.is_empty()) else { bail!("pull ID [-n] REMOTE... LOCAL") };
    let c = Connection::to(m)?;
    let dest = Path::new(dest);
    if dest.is_dir() {
        return copy(sources, skip, |decide, ctl| adbfiles::pull(&c, sources, dest, decide, ctl));
    }
    let [one] = sources else { bail!("{}: no such folder on this computer (several things are copied into a folder)", dest.display()) };
    let name = dest.file_name().and_then(|n| n.to_str()).ok_or_else(|| anyhow!("{}: not a name a file can have here", dest.display()))?;
    let folder = dest.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let named = [(one.clone(), name.to_string())];
    copy(sources, skip, |decide, ctl| adbfiles::pull_as(&c, &named, folder, decide, ctl))
}

#[cfg(test)]
mod tests {
    use super::{date, size};

    #[test]
    fn times_and_sizes_as_they_are_shown() {
        assert_eq!((date(0), date(-1)), ("1970-01-01 00:00".to_string(), "1969-12-31 23:59".to_string()));
        // a leap day, and a time of this century
        assert_eq!((date(951_782_400), date(1_700_000_100)), ("2000-02-29 00:00".to_string(), "2023-11-14 22:15".to_string()));
        assert_eq!(
            (size(0), size(9999), size(20_480), size(20_971_520)),
            ("0 B".into(), "9999 B".into(), "20.0 KiB".into(), "20.0 MiB".to_string())
        );
    }
}
