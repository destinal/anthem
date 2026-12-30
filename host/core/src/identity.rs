//! The machine identity: model, board ID, serial numbers and ROM value that Anathema's loader reads from
//! `\anathema\xmacid` on the boot partition, and the system UUID QEMU reports in SMBIOS. Off unless asked for:
//! without them the guest keeps its own values (model Anathema1,1, no serial number).
//!
//! The file on the boot partition is the one copy of the identity. That partition is on the machine's stick, or,
//! for a machine that starts from its own disk, on the disk: its EFI partition is taken out into a file, changed
//! with mtools, and the blocks that differ are written back (qemu-io, into the machine's own qcow2: a base image
//! below it is not touched). Only while the machine is off. No root, no nbd.

use crate::machine::{qemu_img, Machine};
use crate::macid::{self, MacId};
use crate::paths;
use anyhow::{anyhow, bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

const FILE: &str = "::/anathema/xmacid";
const LOADER: &str = "::/EFI/BOOT/BOOTX64.EFI";

/// The values as they are written, all text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Values {
    pub model: String,
    pub board_id: String,
    pub serial: String,
    pub mlb: String,
    pub rom: String,
}

/// The fields, in the order they are shown.
pub const FIELDS: [&str; 5] = ["model", "board_id", "serial", "mlb", "rom"];

impl Values {
    pub fn from_json(v: &Value) -> Values {
        let text = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
        // (what may be typed in small letters or with separators is written in the one form the loader takes)
        let mut board_id = text("board_id");
        if board_id.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("mac-")) {
            board_id = format!("Mac-{}", board_id[4..].to_uppercase());
        }
        let rom = text("rom").replace([':', '-', ' '], "").to_lowercase();
        Values { model: text("model"), board_id, serial: text("serial").to_uppercase(), mlb: text("mlb").to_uppercase(), rom }
    }

    pub fn json(&self) -> Value {
        json!({"model": self.model, "board_id": self.board_id, "serial": self.serial, "mlb": self.mlb, "rom": self.rom})
    }

    fn of(id: &MacId) -> Values {
        let rom = id.rom.iter().map(|b| format!("{b:02x}")).collect();
        Values { model: id.model.id.into(), board_id: id.model.board_id.into(), serial: id.serial.clone(), mlb: id.mlb.clone(), rom }
    }

    fn rom_bytes(&self) -> Option<[u8; 6]> {
        if self.rom.len() != 12 || !self.rom.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let mut rom = [0; 6];
        for (i, b) in rom.iter_mut().enumerate() {
            *b = u8::from_str_radix(&self.rom[2 * i..2 * i + 2], 16).ok()?;
        }
        Some(rom)
    }

    /// The identity as Anathema's generator could have made it, if it is one.
    fn generated(&self) -> Option<MacId> {
        let model = *macid::MODELS.iter().find(|m| m.id == self.model && m.board_id == self.board_id)?;
        let id = MacId { model, serial: self.serial.clone(), mlb: self.mlb.clone(), rom: self.rom_bytes()? };
        id.valid().then_some(id)
    }

    /// What keeps each field from being of the generator's form: (field, reason). Empty: a loader of 0.2.0 takes it.
    pub fn outside_generated(&self) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        let filled = [&self.model, &self.board_id, &self.serial, &self.mlb, &self.rom];
        let empty: Vec<(&str, String)> = FIELDS.iter().zip(filled).filter(|f| f.1.is_empty()).map(|f| (*f.0, "this macOS version's loader needs all five values".into())).collect();
        if !empty.is_empty() {
            return empty;
        }
        let Some(model) = macid::MODELS.iter().find(|m| m.id == self.model).copied() else {
            let ids: Vec<&str> = macid::MODELS.iter().map(|m| m.id).collect();
            return vec![("model", format!("this macOS version's loader only takes the model {}", ids.join(", ")))];
        };
        if self.board_id != model.board_id {
            out.push(("board_id", format!("the loader takes only {} with {}", model.board_id, model.id)));
        }
        if macid::serial_date(model, self.serial.as_bytes()).is_none() {
            out.push(("serial", format!("not a serial number of the form the generator makes for {}: this macOS version's loader ignores it", model.id)));
        }
        if !macid::mlb_ok(model, self.mlb.as_bytes()) {
            out.push(("mlb", format!("not a logic board serial of the form the generator makes for {} (checksum included): this macOS version's loader ignores it", model.id)));
        }
        match self.rom_bytes() {
            None => out.push(("rom", "12 hexadecimal digits".into())),
            Some(r) if r[0] & 1 != 0 => out.push(("rom", "a multicast address (the first byte is odd) is not taken".into())),
            _ => {}
        }
        out
    }
}

/// What a machine's loader reads, seen in the program itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Loader {
    pub reads: bool,
    pub by_hand: bool,
}

impl Loader {
    pub fn of(program: &[u8]) -> Loader {
        let has = |needle: &[u8]| program.windows(needle.len()).any(|w| w == needle);
        let name: Vec<u8> = "\\anathema\\xmacid".encode_utf16().flat_map(u16::to_le_bytes).collect();
        Loader { reads: has(&name), by_hand: by_hand::loader_has_it(&has) }
    }
}

mod by_hand;

/// A new identity, by the generator of Anathema 0.2.0, from the OS's random numbers.
pub fn random() -> Result<Values> {
    use std::io::Read;
    let mut from = std::fs::File::open("/dev/urandom").context("/dev/urandom")?;
    let mut failed = false;
    let mut next = || {
        let mut b = [0; 8];
        failed |= from.read_exact(&mut b).is_err();
        u64::from_le_bytes(b)
    };
    let id = macid::generate(&macid::IMAC20_1, &mut next);
    ensure!(!failed && id.valid(), "the random numbers could not be read");
    Ok(Values::of(&id))
}

/// The file for `v`, for a loader that reads `loader`; or what is wrong, field by field.
pub fn file_for(v: &Values, loader: Loader) -> std::result::Result<String, Vec<(&'static str, String)>> {
    if let Some(id) = v.generated() {
        return Ok(id.render());
    }
    if loader.by_hand {
        by_hand::render(v)
    } else {
        Err(v.outside_generated())
    }
}

/// The values in a file, and whether they were typed by hand. None: damaged, the loader ignores it.
pub fn read_file(text: &str) -> Option<(Values, bool)> {
    MacId::parse(text).map(|id| (Values::of(&id), false)).or_else(|| by_hand::parse(text).map(|v| (v, true)))
}

// ---- the boot partition ----

fn tool(name: &str) -> Result<PathBuf> {
    paths::on_path(name).ok_or_else(|| anyhow!("the program {name} is not installed (mtools): it reads and writes the boot partition"))
}

fn mtools(name: &str, image: &Path) -> Result<Command> {
    let mut c = Command::new(tool(name)?);
    c.env("MTOOLS_SKIP_CHECK", "1").arg("-i").arg(image);
    Ok(c)
}

fn fat_read(image: &Path, file: &str) -> Result<Option<Vec<u8>>> {
    let out = mtools("mtype", image)?.arg(file).output()?;
    Ok(out.status.success().then_some(out.stdout))
}

/// Puts `text` into the boot partition image as the identity's file, or takes the file away.
fn fat_write(image: &Path, text: Option<&str>, scratch: &Path) -> Result<()> {
    let out = match text {
        Some(t) => {
            // (there already on any stick or disk of Anathema's; then this says so, and that is fine)
            let _ = mtools("mmd", image)?.arg("::/anathema").output()?;
            let tmp = scratch.join("xmacid");
            std::fs::write(&tmp, t)?;
            mtools("mcopy", image)?.arg("-o").arg(&tmp).arg(FILE).output()?
        }
        None if fat_read(image, FILE)?.is_none() => return Ok(()),
        None => mtools("mdel", image)?.arg(FILE).output()?,
    };
    ensure!(out.status.success(), "the boot partition could not be written: {}", String::from_utf8_lossy(&out.stderr).trim());
    ensure!(fat_read(image, FILE)?.as_deref() == text.map(str::as_bytes), "the boot partition does not read back as written");
    Ok(())
}

/// A folder of our own beside the machine's files, gone when it goes out of scope.
struct Scratch(PathBuf);

impl Scratch {
    fn new(beside: &Path) -> Result<Scratch> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = beside.join(format!("identity-tmp.{}.{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&dir)?;
        Ok(Scratch(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `--image-opts` for the bytes `at..at+len` of a qcow2 image as the guest sees it.
fn window(disk: &Path, at: u64, len: u64) -> String {
    format!("driver=raw,offset={at},size={len},file.driver=qcow2,file.file.filename={}", disk.to_string_lossy().replace(',', ",,"))
}

fn take_out(disk: &Path, at: u64, len: u64, to: &Path) -> Result<()> {
    // (-U: reading beside a running machine is fine, the boot partition is at rest)
    let out = Command::new(qemu_img()?).args(["convert", "-U", "-O", "raw", "--image-opts", &window(disk, at, len)]).arg(to).output()?;
    ensure!(out.status.success(), "the virtual disk could not be read: {}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(())
}

const ESP: [u8; 16] = [0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0x00, 0xa0, 0xc9, 0x3e, 0xc9, 0x3b];

/// The EFI system partition of a GPT (`head`: its first 34 sectors): (offset, length).
fn esp_of(head: &[u8]) -> Option<(u64, u64)> {
    let le64 = |b: &[u8]| u64::from_le_bytes(b.try_into().unwrap());
    if head.get(512..520)? != b"EFI PART" {
        return None;
    }
    let e = head.get(1024..)?.chunks_exact(128).find(|e| e[..16] == ESP)?;
    let (first, last) = (le64(&e[32..40]), le64(&e[40..48]));
    // (an EFI partition is some hundred MB: a table that says otherwise is not to be copied around)
    (last >= first && last - first < 4 << 21).then(|| (first * 512, (last - first + 1) * 512))
}

/// The disk's boot partition, copied into `scratch`: (the copy, where it is on the disk). None: no system on it.
fn esp_copy(disk: &Path, scratch: &Path) -> Result<Option<(PathBuf, u64)>> {
    let head = scratch.join("head");
    take_out(disk, 0, 34 * 512, &head)?;
    let Some((at, len)) = esp_of(&std::fs::read(&head)?) else { return Ok(None) };
    let esp = scratch.join("esp");
    take_out(disk, at, len, &esp)?;
    Ok(Some((esp, at)))
}

/// Writes what differs between `before` and the file `after` into the disk at `at`.
fn put_back(disk: &Path, at: u64, before: &[u8], after: &Path, scratch: &Path) -> Result<()> {
    const BLOCK: usize = 64 << 10;
    let after = std::fs::read(after)?;
    ensure!(after.len() == before.len(), "the boot partition's copy changed its size");
    let mut writes = Vec::new();
    for (i, (a, b)) in after.chunks(BLOCK).zip(before.chunks(BLOCK)).enumerate() {
        if a != b {
            std::fs::write(scratch.join(format!("b{i}")), a)?;
            writes.push(format!("write -q -s b{i} {} {}", at + (i * BLOCK) as u64, a.len()));
        }
    }
    if writes.is_empty() {
        return Ok(());
    }
    let img = qemu_img()?;
    let io = Some(img.with_file_name("qemu-io")).filter(|p| p.is_file()).or_else(|| paths::on_path("qemu-io"));
    let mut c = Command::new(io.context("the program qemu-io is not installed (it comes with qemu-img)")?);
    c.current_dir(scratch).args(["-f", "qcow2"]);
    for w in &writes {
        c.args(["-c", w]);
    }
    let out = c.arg(std::fs::canonicalize(disk)?).output()?;
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    ensure!(out.status.success() && said.trim().is_empty(), "the virtual disk could not be written: {}", said.trim());
    Ok(())
}

/// What a boot partition image holds: its loader, and the identity's file.
fn look(image: &Path) -> Result<(Option<Loader>, Option<Vec<u8>>)> {
    Ok((fat_read(image, LOADER)?.map(|p| Loader::of(&p)), fat_read(image, FILE)?))
}

/// The boot partition of a disk or a stick, looked at. (None, None): there is none.
fn look_at(medium: &Path, is_disk: bool, beside: &Path) -> Result<(Option<Loader>, Option<Vec<u8>>)> {
    if !is_disk {
        return look(medium);
    }
    let scratch = Scratch::new(beside)?;
    match esp_copy(medium, &scratch.0)? {
        Some((esp, _)) => look(&esp),
        None => Ok((None, None)),
    }
}

/// Writes or takes away the identity's file on a disk's or a stick's boot partition.
fn write_to(medium: &Path, is_disk: bool, beside: &Path, text: Option<&str>) -> Result<()> {
    let scratch = Scratch::new(beside)?;
    if !is_disk {
        return fat_write(medium, text, &scratch.0);
    }
    let (esp, at) = esp_copy(medium, &scratch.0)?.context("the virtual disk has no EFI partition: install macOS first")?;
    let before = std::fs::read(&esp)?;
    fat_write(&esp, text, &scratch.0)?;
    put_back(medium, at, &before, &esp, &scratch.0)
}

/// Takes an identity off a disk or stick just made from another one: a clone does not carry it on. Said: there was one.
pub(crate) fn strip(medium: &Path, is_disk: bool, beside: &Path) -> Result<bool> {
    if look_at(medium, is_disk, beside)?.1.is_none() {
        return Ok(false);
    }
    write_to(medium, is_disk, beside, None)?;
    Ok(true)
}

/// Carries a stick's identity over to the stick built anew in its place.
pub(crate) fn carry(from: &Path, to: &Path, beside: &Path) -> Result<()> {
    if let Some(text) = fat_read(from, FILE)? {
        write_to(to, false, beside, Some(std::str::from_utf8(&text).context("the identity's file is damaged")?))?;
    }
    Ok(())
}

/// The system UUID a machine's QEMU is given, if one was set.
pub fn uuid(m: &Machine) -> Option<&str> {
    m.meta["identity_uuid"].as_str().filter(|u| uuid_ok(u))
}

pub fn uuid_ok(u: &str) -> bool {
    let b = u.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { *c == b'-' } else { c.is_ascii_hexdigit() })
        // (all zeros or all ones tells nothing: the loader would make its own)
        && b.iter().any(|c| !matches!(c, b'0' | b'-'))
        && b.iter().any(|c| !matches!(c, b'f' | b'F' | b'-'))
}

/// The media the machine starts from, the one it starts from first: (file, whether it is the disk).
fn media(m: &Machine) -> Vec<(PathBuf, bool)> {
    if m.own_boot() {
        return vec![(m.disk(), true)];
    }
    let mut all = vec![(m.boot_stick(), false), (m.stick(), false), (m.writable_stick(), false)];
    all.retain(|(p, _)| p.is_file());
    all.dedup();
    all
}

/// {"available", "why", "running", "by_hand", "on", "values", "typed", "damaged", "uuid"}
pub fn info(m: &Machine) -> Result<Value> {
    let media = media(m);
    let (loader, file) = match media.first() {
        Some((p, is_disk)) => look_at(p, *is_disk, &m.dir)?,
        None => (None, None),
    };
    let why = match loader {
        None => "no macOS system is installed on this virtual machine yet",
        Some(l) if !l.reads => "this machine's Anathema loader does not read an identity: it needs Anathema 0.2.0 or later",
        _ => "",
    };
    let read = file.as_deref().and_then(|f| std::str::from_utf8(f).ok()).and_then(read_file);
    // (typed by hand, on a loader that takes generated ones only: it is ignored there)
    let ignored = read.as_ref().is_some_and(|(_, typed)| *typed && !loader.is_some_and(|l| l.by_hand));
    Ok(json!({
        "available": why.is_empty(), "why": why, "running": m.running() || m.suspended(),
        "by_hand": loader.is_some_and(|l| l.by_hand), "on": file.is_some() || uuid(m).is_some(),
        "values": read.as_ref().map_or(Value::Null, |(v, _)| v.json()), "typed": read.as_ref().is_some_and(|r| r.1),
        "damaged": file.is_some() && (read.is_none() || ignored), "uuid": uuid(m).unwrap_or(""),
    }))
}

fn off(m: &Machine) -> Result<()> {
    if m.running() || m.suspended() {
        bail!("power the virtual machine off first: the identity is on the disk it has open");
    }
    Ok(())
}

/// Writes the identity: `asked` has the five values and "uuid" (empty: the machine keeps its own). The answer has
/// "fields" with a reason for each value refused; then nothing is written.
pub fn set(m: &mut Machine, asked: &Value) -> Result<Value> {
    off(m)?;
    let media = media(m);
    let (first, is_disk) = media.first().context("this machine has no boot partition yet")?;
    let loader = look_at(first, *is_disk, &m.dir)?.0.context("no macOS system is installed on this virtual machine yet")?;
    ensure!(loader.reads, "this machine's Anathema loader does not read an identity: it needs Anathema 0.2.0 or later");
    let v = Values::from_json(asked);
    let uuid = asked["uuid"].as_str().unwrap_or("").trim().to_uppercase();
    let mut bad: Vec<(&str, String)> = Vec::new();
    if !uuid.is_empty() && !uuid_ok(&uuid) {
        bad.push(("uuid", "a UUID, as 01234567-89AB-CDEF-0123-456789ABCDEF".into()));
    }
    // (a system UUID alone: no file, the guest keeps its own model and serial)
    let text = match file_for(&v, loader) {
        _ if v == Values::default() && !uuid.is_empty() => None,
        Ok(t) => Some(t),
        Err(e) => {
            bad.extend(e);
            None
        }
    };
    if !bad.is_empty() {
        let fields: serde_json::Map<String, Value> = bad.into_iter().map(|(f, r)| (f.to_string(), json!(r))).collect();
        return Ok(json!({"fields": fields}));
    }
    for (p, is_disk) in &media {
        write_to(p, *is_disk, &m.dir, text.as_deref())?;
    }
    m.meta["identity_uuid"] = if uuid.is_empty() { Value::Null } else { json!(uuid) };
    m.save()?;
    Ok(json!({"fields": {}}))
}

/// Takes the identity out again: the guest has its own values from its next start.
pub fn remove(m: &mut Machine) -> Result<()> {
    off(m)?;
    for (p, is_disk) in media(m) {
        strip(&p, is_disk, &m.dir)?;
    }
    if !m.meta["identity_uuid"].is_null() {
        m.meta["identity_uuid"] = Value::Null;
        m.save()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
