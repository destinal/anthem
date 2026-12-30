//! Releases that Anathema withdrew: a signed list, the assets of the release tagged `revoked`, checked as Anathema's updater
//! does before it installs anything (crates/anathema-update, revoked.rs and manifest.rs; MIT): the signature first, with the
//! release's own key; then what it says; then that it is no older than one seen before; then whether it names the version.
//! Without a good list nothing is set up.
//!
//!   <work>/revoked-serial-<channel>   the newest list's number seen, so that an older list can't be shown again

use super::{channel, open};
use crate::paths;
use anyhow::{anyhow, bail, ensure, Context, Result};
use serde_json::Value;
use std::io::Read;

const SERIAL_MAX: u64 = 9_000_000_000_000_000;
const LIST_MAX: u64 = 1024 * 1024;

fn fetch(from: &str, max: u64) -> Result<Vec<u8>> {
    let mut b = Vec::new();
    open(from, 0)?.0.take(max + 1).read_to_end(&mut b)?;
    ensure!(b.len() as u64 <= max, "{from} is too big");
    Ok(b)
}

/// X.Y.Z, one spelling each.
fn three(v: &str) -> bool {
    let p: Vec<&str> = v.split('.').collect();
    p.len() == 3 && p.iter().all(|n| (1..=9).contains(&n.len()) && n.bytes().all(|c| c.is_ascii_digit()) && (n.len() == 1 || !n.starts_with('0')))
}

/// The list's number and the system versions it withdraws.
fn read(list: &[u8], sig: &[u8], key: &str) -> Result<(u64, Vec<String>)> {
    super::signed(list, sig, key)?;
    let v: Value = serde_json::from_slice(list).context("not a list")?;
    ensure!(v["format"] == 1 && v["kind"] == "revoked", "not a list of withdrawn releases");
    let serial = v["serial"].as_u64().filter(|s| (1..=SERIAL_MAX).contains(s)).context("bad serial")?;
    let of = |kind: &str| -> Result<Vec<String>> {
        let all = v["revoked"][kind].as_array().context("a list is missing")?;
        all.iter().map(|x| x.as_str().filter(|x| three(x)).map(str::to_string).ok_or_else(|| anyhow!("bad version {x}"))).collect()
    };
    let system = of("system")?;
    of("app")?;
    of("drivers")?;
    Ok((serial, system))
}

/// Ok only when the channel's list is good and does not name `version` ("0.2.0-preview.1" is of 0.2.0).
pub(super) fn check(version: &str) -> Result<()> {
    let from = channel::now().source();
    let list = || -> Result<Vec<String>> {
        let base = from.folder().unwrap_or_else(|| format!("{}/revoked", from.downloads()));
        let key = from.key().context("no key")?;
        let (serial, system) = read(&fetch(&format!("{base}/revoked.json"), LIST_MAX)?, &fetch(&format!("{base}/revoked.json.sig"), 4096)?, &key)?;
        let file = paths::work().join(format!("revoked-serial-{}", from.id()));
        let seen = match std::fs::read_to_string(&file) {
            Ok(t) => t.trim().parse::<u64>().context("the stored serial is damaged")?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
            Err(e) => return Err(e).context("the stored serial can't be read"),
        };
        ensure!(serial >= seen, "serial {serial} is older than {seen}");
        if serial > seen {
            std::fs::create_dir_all(paths::work())?;
            let new = file.with_extension("new");
            std::fs::write(&new, format!("{serial}\n"))?;
            std::fs::rename(new, &file)?;
        }
        Ok(system)
    };
    let system = list().map_err(|why| anyhow!("Anthem could not check whether Anathema {version} was withdrawn, so it is not set up. Try again later ({why:#})"))?;
    if system.iter().any(|v| v == version.split('-').next().unwrap_or(version)) {
        bail!("Anathema withdrew version {version}, so Anthem does not set it up.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn b64(b: &[u8]) -> String {
        let a = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for c in b.chunks(3) {
            let n = c.iter().enumerate().fold(0u32, |n, (i, x)| n | u32::from(*x) << (16 - 8 * i));
            (0..4).for_each(|i| out.push(if i <= c.len() { a[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' }));
        }
        out
    }

    #[test]
    fn a_list_is_read_only_under_its_signature() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let public = b64(key.verifying_key().as_bytes());
        let signed = |t: &str| b64(&key.sign(t.as_bytes()).to_bytes());
        let good = r#"{"format":1,"kind":"revoked","serial":3,"revoked":{"system":["0.2.0"],"app":[],"drivers":[]}}"#;
        assert_eq!(read(good.as_bytes(), signed(good).as_bytes(), &public).unwrap(), (3, vec!["0.2.0".to_string()]));
        assert!(read(good.as_bytes(), signed("other").as_bytes(), &public).is_err());
        for bad in [good.replace("\"serial\":3", "\"serial\":0"), good.replace("0.2.0", "0.2"), good.replace("\"app\":[],", ""), good.replace("revoked\",", "x\",")] {
            assert!(read(bad.as_bytes(), signed(&bad).as_bytes(), &public).is_err(), "{bad}");
        }
    }
}
