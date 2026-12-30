//! `anthem tweak`: the changes a test machine often wants that are neither a QEMU setting nor a new stick.
//!
//! - Boot args (`bootargs+=WORD`, `bootargs-=WORD`): the words of `anathema/xargs.txt` on the stick the machine
//!   starts from (`Machine::boot_stick`: its writable copy with stick_writable=on, else stick.img), which Anathema's
//!   loader hands the kernel. Edited with mtools while the machine is off (QEMU has the stick open while it runs).
//!   `anthem stick ID build` writes a new stick.img, with the boot args of the build.
//! - `autologin=on|off`: inside the guest, over its adb daemon as root (nocry-adbd; the machine running). As
//!   Anathema's core does with `--test-autologin`: on, loginwindow's autoLoginUser and autoLoginUserScreenLocked =
//!   false and /etc/kcpassword (600, root:wheel); off, none of the three. kcpassword is the password, recoverable
//!   by anyone who can read it (test machines only): off keeps it in /var/db/anthem-kcpassword (600, root), so
//!   that on needs no password again; the first on without one needs it (`--password-stdin`). It takes effect
//!   at the guest's next start. The guest's disk is synced after the change: `anthem stop` cuts the power, and a
//!   change still in the guest's caches would be lost (seen: autologin=on then stop came back without it).
//! - `stick=fresh`: the writable copy made again from stick.img (stick_writable=on), its changes gone.

use crate::adb::Connection;
use crate::adbfiles::sh;
use crate::machine::Machine;
use crate::settings;
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

/// What a `tweak` asks for.
#[derive(Default, Debug, PartialEq)]
pub struct Asked {
    pub autologin: Option<bool>,
    /// the account to log in (else the one logged in by now, else the only one there is)
    pub user: Option<String>,
    pub password: Option<String>,
    pub add: Vec<String>,
    pub remove: Vec<String>,
    pub fresh_stick: bool,
}

impl Asked {
    /// From `KEY=VALUE` words: autologin=on|off, user=NAME, bootargs+=WORDS, bootargs-=WORDS, stick=fresh.
    pub fn parse(words: &[String]) -> Result<Asked> {
        let mut a = Asked::default();
        for w in words {
            if let Some(v) = w.strip_prefix("bootargs+=") {
                a.add.extend(v.split_whitespace().map(str::to_string));
            } else if let Some(v) = w.strip_prefix("bootargs-=") {
                a.remove.extend(v.split_whitespace().map(str::to_string));
            } else if let Some(v) = w.strip_prefix("autologin=") {
                a.autologin = Some(match v {
                    "on" => true,
                    "off" => false,
                    _ => bail!("autologin is on or off, not \"{v}\""),
                });
            } else if let Some(v) = w.strip_prefix("user=") {
                a.user = Some(v.to_string());
            } else if w == "stick=fresh" {
                a.fresh_stick = true;
            } else {
                bail!("\"{w}\" is no tweak: autologin=on|off [user=NAME], bootargs+=WORD, bootargs-=WORD, stick=fresh");
            }
        }
        if a.user.is_some() && a.autologin != Some(true) {
            bail!("user= goes with autologin=on");
        }
        Ok(a)
    }

    fn boot_args(&self) -> bool {
        !self.add.is_empty() || !self.remove.is_empty()
    }
}

/// A boot arg's name: what is before its "=" (the word itself for a flag such as -v).
fn key(word: &str) -> &str {
    word.split_once('=').map_or(word, |(k, _)| k)
}

/// The boot args with `remove` taken out - a word as it is, or every word of a name given without "=" - and `add`
/// put in: in the place of a word of the same name, else at the end.
pub fn edit_args(line: &str, add: &[String], remove: &[String]) -> String {
    let mut words: Vec<String> = line.split_whitespace().map(str::to_string).collect();
    words.retain(|w| !remove.iter().any(|r| w == r || (!r.contains('=') && key(w) == r)));
    for a in add {
        match words.iter().position(|w| key(w) == key(a)) {
            Some(i) => {
                words[i] = a.clone();
                // (a name twice before: once now)
                let k = key(a).to_string();
                let mut seen = false;
                words.retain(|w| key(w) != k || !std::mem::replace(&mut seen, true));
            }
            None => words.push(a.clone()),
        }
    }
    words.join(" ")
}

const XARGS: &str = "::/anathema/xargs.txt";

fn mtool(name: &str) -> Result<std::path::PathBuf> {
    crate::paths::on_path(name)
        .ok_or_else(|| anyhow!("the program {name} is not installed (mtools): the boot args are on the stick's FAT file system"))
}

/// The boot args on a stick (anathema/xargs.txt).
pub fn read_args(stick: &Path) -> Result<String> {
    let out = Command::new(mtool("mtype")?).env("MTOOLS_SKIP_CHECK", "1").arg("-i").arg(stick).arg(XARGS).output()?;
    if !out.status.success() {
        bail!("{} has no anathema/xargs.txt: {}", stick.display(), String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn write_args(stick: &Path, line: &str) -> Result<()> {
    let tmp = stick.with_extension("xargs.txt");
    std::fs::write(&tmp, format!("{line}\n"))?;
    let out = Command::new(mtool("mcopy")?).env("MTOOLS_SKIP_CHECK", "1").arg("-o").arg("-i").arg(stick).arg(&tmp).arg(XARGS).output();
    let _ = std::fs::remove_file(&tmp);
    let out = out?;
    if !out.status.success() {
        bail!("the boot args could not be written to {}: {}", stick.display(), String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

/// A word for the guest's shell, whatever is in it.
fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// /etc/kcpassword: the password, one NUL, NULs to a multiple of 12, XOR Apple's fixed key (as Anathema's
/// gen_credentials.py and m27_apply make it).
pub fn kcpassword(pw: &[u8]) -> Vec<u8> {
    const KEY: [u8; 11] = [0x7D, 0x89, 0x52, 0x23, 0xD2, 0xBC, 0xDD, 0xEA, 0xA3, 0xB9, 0x1F];
    let mut d = pw.to_vec();
    d.push(0);
    while !d.len().is_multiple_of(12) {
        d.push(0);
    }
    d.iter().enumerate().map(|(i, b)| b ^ KEY[i % KEY.len()]).collect()
}

const LOGINWINDOW: &str = "/Library/Preferences/com.apple.loginwindow";
const KEPT: &str = "/var/db/anthem-kcpassword";

/// The guest's adb connection, or why there is none.
fn guest(m: &Machine) -> Result<Connection> {
    if !m.running() {
        bail!("autologin is set inside the guest, over adb: start the machine first (anthem start {})", m.id);
    }
    if crate::adb::port(m).is_none() && !settings::on(m.settings(), "iommu") {
        bail!(
            "this machine has no adb (adb=off): autologin is set inside the guest over adb. anthem set {} adb=on, then start it again",
            m.id
        );
    }
    Connection::to(m).context("autologin is set over adb, and the guest's adb daemon (nocry-adbd) does not answer: is it a system Anthem's set-up made, and has it started?")
}

/// What the guest's loginwindow is set to: (autoLoginUser, kcpassword there, kept copy there).
fn autologin_state(c: &Connection) -> Result<(Option<String>, bool, bool)> {
    let said = sh(
        c,
        &format!("defaults read {LOGINWINDOW} autoLoginUser 2>/dev/null; echo \"|$([ -f /etc/kcpassword ] && echo k)|$([ -f {KEPT} ] && echo k)\""),
    )?;
    let (user, marks) = said.rsplit_once('\n').map_or(("", said.as_str()), |(u, m)| (u.trim(), m));
    let marks: Vec<&str> = marks.split('|').collect();
    Ok((Some(user.to_string()).filter(|u| !u.is_empty()), marks.get(1) == Some(&"k"), marks.get(2) == Some(&"k")))
}

fn set_autologin(c: &Connection, a: &Asked, say: &mut dyn FnMut(&str)) -> Result<()> {
    let (now, has_kc, kept) = autologin_state(c)?;
    if a.autologin == Some(false) {
        sh(
            c,
            &format!(
                "defaults delete {LOGINWINDOW} autoLoginUser 2>/dev/null; defaults delete {LOGINWINDOW} autoLoginUserScreenLocked 2>/dev/null; \
                 if [ -f /etc/kcpassword ]; then mv -f /etc/kcpassword {KEPT} && chmod 600 {KEPT} && chown root:wheel {KEPT}; fi; sync"
            ),
        )?;
        say(&match now {
            Some(u) => format!("autologin off (it logged {u} in); the guest stops at the login window from its next start"),
            None => "autologin off (it was off); the guest stops at the login window".to_string(),
        });
        return Ok(());
    }
    // the account: asked, or the one autologin had, or the only one with a home in /Users
    let user = match (&a.user, &now) {
        (Some(u), _) => u.clone(),
        (None, Some(u)) => u.clone(),
        (None, None) => {
            let said = sh(c, "dscl . -list /Users UniqueID")?;
            let people: Vec<&str> = said
                .lines()
                .filter_map(|l| {
                    let mut w = l.split_whitespace();
                    let (name, id) = (w.next()?, w.next()?.parse::<u32>().ok()?);
                    (501..1000).contains(&id).then_some(name)
                })
                .collect();
            match people.as_slice() {
                [one] => one.to_string(),
                [] => bail!("the guest has no account to log in (no user with an id from 501)"),
                more => bail!("the guest has several accounts ({}): say which with user=NAME", more.join(", ")),
            }
        }
    };
    // its password for the login: given, or the kcpassword there or kept from an earlier off
    let kc = match &a.password {
        Some(pw) => {
            let bytes: String = kcpassword(pw.as_bytes()).iter().map(|b| format!("\\{b:03o}")).collect();
            format!("printf '{bytes}' > /etc/kcpassword")
        }
        None if has_kc => "true".to_string(),
        None if kept => format!("mv -f {KEPT} /etc/kcpassword"),
        None => bail!(
            "autologin=on needs {user}'s password once (the guest has no /etc/kcpassword): anthem tweak ID autologin=on --password-stdin, the password on standard input"
        ),
    };
    let u = quoted(&user);
    sh(c, &format!("id {u} >/dev/null 2>&1 || {{ echo \"the guest has no account {user}\" >&2; exit 1; }}"))?;
    sh(
        c,
        &format!(
            "{kc} && chmod 600 /etc/kcpassword && chown root:wheel /etc/kcpassword && \
             defaults write {LOGINWINDOW} autoLoginUser {u} && defaults write {LOGINWINDOW} autoLoginUserScreenLocked -bool false && sync"
        ),
    )?;
    say(&format!("autologin on for {user}; it logs in at the guest's next start"));
    Ok(())
}

/// Does what `a` asks of machine `m`, saying each step; then what the machine has (`show`).
pub fn run(m: &mut Machine, a: &Asked, say: &mut dyn FnMut(&str)) -> Result<Value> {
    if (a.boot_args() || a.fresh_stick) && a.autologin.is_some() {
        bail!("boot args and the stick are changed with the machine off, autologin with it running: one at a time");
    }
    if a.boot_args() || a.fresh_stick {
        m.needs_stick()?;
        if m.running() {
            bail!("switch the machine off first: the boot args are on its stick, which QEMU has open while it runs");
        }
        if m.suspended() {
            bail!(
                "the machine is suspended, and its saved guest has its stick open: anthem resume {} and stop it, or anthem stop {} --discard",
                m.id,
                m.id
            );
        }
        if a.fresh_stick {
            if !settings::on(m.settings(), "stick_writable") {
                bail!("stick=fresh is for a machine with stick_writable=on: without it, every start is from stick.img as it is");
            }
            m.prepare_stick(true, say)?;
        } else {
            m.prepare_stick(false, say)?;
        }
        if a.boot_args() {
            let stick = m.boot_stick();
            let before = read_args(&stick)?;
            let after = edit_args(&before, &a.add, &a.remove);
            if after == before {
                say("The boot args are as asked already");
            } else {
                write_args(&stick, &after)?;
                let (b, n): (Vec<&str>, Vec<&str>) = (before.split_whitespace().collect(), after.split_whitespace().collect());
                let gone: Vec<&str> = b.iter().filter(|w| !n.contains(w)).copied().collect();
                let new: Vec<&str> = n.iter().filter(|w| !b.contains(w)).copied().collect();
                say(&format!(
                    "Boot args on {}: {}{}",
                    stick.file_name().unwrap_or_default().to_string_lossy(),
                    if new.is_empty() { String::new() } else { format!("+ {} ", new.join(" ")) },
                    if gone.is_empty() { String::new() } else { format!("- {}", gone.join(" ")) },
                ));
            }
        }
    }
    if a.autologin.is_some() {
        set_autologin(&guest(m)?, a, say)?;
    }
    show(m)
}

/// What the machine has: the stick it starts from and its boot args; autologin where the guest can be asked.
pub fn show(m: &Machine) -> Result<Value> {
    // (the writable copy not made yet: it will be stick.img's)
    let stick = Some(m.boot_stick()).filter(|s| s.is_file()).unwrap_or_else(|| m.stick());
    let mut v = json!({
        "stick": stick, "stick_writable": settings::on(m.settings(), "stick_writable"),
        "boot_args": read_args(&stick).map(Value::from).unwrap_or_else(|e| json!({"error": format!("{e:#}")})),
    });
    if settings::on(m.settings(), "stick_writable") {
        v["writable_copy"] = m.meta["stick_writable"].clone();
    }
    v["autologin"] = if !m.running() {
        json!({"error": "the VM is powered off: autologin is asked of the guest"})
    } else {
        match guest(m).and_then(|c| autologin_state(&c)) {
            Ok((user, kc, _)) => json!({"on": user.is_some() && kc, "user": user, "kcpassword": kc}),
            Err(e) => json!({"error": format!("{e:#}")}),
        }
    };
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn boot_args_edited() {
        let line = "-v keepsyms=1 cpus=1 debug=0x14e serial=3";
        assert_eq!(edit_args(line, &[], &w(&["cpus=1"])), "-v keepsyms=1 debug=0x14e serial=3");
        // a name alone takes every value of it; a word with another value stays
        assert_eq!(edit_args(line, &[], &w(&["cpus"])), "-v keepsyms=1 debug=0x14e serial=3");
        assert_eq!(edit_args(line, &[], &w(&["cpus=2"])), line);
        // a new value in the old one's place, a new word at the end, a flag
        assert_eq!(edit_args(line, &w(&["cpus=4", "anfb=1", "-s"]), &[]), "-v keepsyms=1 cpus=4 debug=0x14e serial=3 anfb=1 -s");
        assert_eq!(edit_args("a=1 b a=2", &w(&["a=3"]), &[]), "a=3 b");
        assert_eq!(edit_args(line, &w(&["-v"]), &w(&["-v"])), "keepsyms=1 cpus=1 debug=0x14e serial=3 -v");
    }

    #[test]
    fn asked() {
        let a = Asked::parse(&w(&["bootargs+=a=1 b", "bootargs-=cpus=1", "autologin=off"])).unwrap();
        assert_eq!((a.add, a.remove, a.autologin), (w(&["a=1", "b"]), w(&["cpus=1"]), Some(false)));
        assert!(Asked::parse(&w(&["autologin=maybe"])).is_err());
        assert!(Asked::parse(&w(&["user=x"])).is_err());
        assert!(Asked::parse(&w(&["colour=blue"])).is_err());
        assert!(Asked::parse(&w(&["stick=fresh"])).unwrap().fresh_stick);
    }

    #[test]
    fn kcpassword_as_apple_has_it() {
        // gen_credentials.py's: "0123456789abcdef" + NUL makes two blocks of 12
        let k = kcpassword(b"0123456789abcdef");
        assert_eq!(k.len(), 24);
        assert_eq!(k[0], b'0' ^ 0x7D);
        assert_eq!(k[11], b'b' ^ 0x7D);
        assert_eq!(k[16], 0xBC);
        assert_eq!(kcpassword(b"").len(), 12);
    }

    #[test]
    fn a_word_for_the_shell() {
        assert_eq!(quoted("it's"), "'it'\\''s'");
    }
}
