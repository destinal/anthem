//! Values typed by hand: `kind=hand` of the identity file (FORMAT.md of Anathema's branch local/macid-by-hand, whose
//! crates/anathema-xboot/src/macid.rs decides). Form only: no production codes, dates or checksums. A field left
//! empty is left out, and the guest keeps its own value for it.
use super::Values;
use crate::vdisk::crc32;

/// The device tree property a loader that takes `kind=hand` names what it found in.
pub(super) fn loader_has_it(has: &dyn Fn(&[u8]) -> bool) -> bool {
    has(b"anathema-identity")
}

fn upper_or_digit(s: &str) -> bool {
    s.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

fn model_ok(s: &str) -> bool {
    let Some((name, minor)) = s.split_once(',') else { return false };
    s.len() <= 32
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.bytes().all(|c| c.is_ascii_alphanumeric())
        && name.ends_with(|c: char| c.is_ascii_digit())
        && !minor.is_empty()
        && minor.bytes().all(|c| c.is_ascii_digit())
}

fn board_id_ok(s: &str) -> bool {
    s.strip_prefix("Mac-").is_some_and(|h| matches!(h.len(), 8 | 16) && h.bytes().all(|c| c.is_ascii_digit() || (b'A'..=b'F').contains(&c)))
}

/// The fields that are filled in and not of the form the loader takes.
fn wrong(v: &Values) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let mut check = |field: &'static str, value: &str, ok: bool, reason: &str| {
        if !value.is_empty() && !ok {
            out.push((field, reason.to_string()));
        }
    };
    check("model", &v.model, model_ok(&v.model), "a model looks like Name1,2");
    check("board_id", &v.board_id, board_id_ok(&v.board_id), "Mac- and 8 or 16 digits 0-9, A-F");
    check("serial", &v.serial, (8..=14).contains(&v.serial.len()) && upper_or_digit(&v.serial), "8 to 14 letters and digits");
    check("mlb", &v.mlb, (13..=17).contains(&v.mlb.len()) && upper_or_digit(&v.mlb), "13 to 17 letters and digits");
    let rom = v.rom_bytes();
    check("rom", &v.rom, rom.is_some_and(|r| r.iter().any(|b| *b != r[0])), "12 digits 0-9, A-F, not six times the same byte");
    if v.mlb.is_empty() != v.rom.is_empty() {
        out.push((if v.mlb.is_empty() { "mlb" } else { "rom" }, "logic board serial and ROM go together: both or neither".into()));
    }
    out
}

fn lines(v: &Values) -> [(&'static str, &str); 5] {
    [("model", &v.model), ("board-id", &v.board_id), ("serial", &v.serial), ("mlb", &v.mlb), ("rom", &v.rom)]
}

pub(super) fn render(v: &Values) -> std::result::Result<String, Vec<(&'static str, String)>> {
    let mut out = wrong(v);
    if out.is_empty() && lines(v).iter().all(|(_, value)| value.is_empty()) {
        out.push(("serial", "fill in at least one field".into()));
    }
    if !out.is_empty() {
        return Err(out);
    }
    let mut text = String::from("# A machine identity typed by hand in Anthem. Delete this file to go back to the system's own values.\nkind=hand\n");
    for (key, value) in lines(v).iter().filter(|l| !l.1.is_empty()) {
        text.push_str(&format!("{key}={value}\n"));
    }
    let sum = crc32(text.as_bytes());
    text.push_str(&format!("check={sum:08x}\n"));
    Ok(text)
}

/// Reads a `kind=hand` file as the loader does: all of it, or nothing.
pub(super) fn parse(text: &str) -> Option<Values> {
    let (body, sum) = text.split_at(text.rfind("check=")?);
    if text.len() > 1024 || !text.is_ascii() || sum != format!("check={:08x}\n", crc32(body.as_bytes())) {
        return None;
    }
    let mut fields = body.lines().filter(|l| !l.starts_with('#'));
    if fields.next()? != "kind=hand" {
        return None;
    }
    let mut v = Values::default();
    for line in fields {
        let (key, value) = line.split_once('=')?;
        let to = match key {
            "model" => &mut v.model,
            "board-id" => &mut v.board_id,
            "serial" => &mut v.serial,
            "mlb" => &mut v.mlb,
            "rom" => &mut v.rom,
            _ => return None,
        };
        if value.is_empty() || !to.is_empty() {
            return None;
        }
        *to = value.to_string();
    }
    v.rom = v.rom.to_lowercase();
    (wrong(&v).is_empty() && v != Values::default()).then_some(v)
}
