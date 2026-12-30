//! The size of a machine's virtual disk: chosen when the system disk is made (release.rs) or when a machine is created,
//! and increased later while the machine is powered off. Never reduced: the guest's file system is on all of it.
//!
//! Increasing it takes two hands. The host enlarges the qcow2 image (dynamically allocated: it takes no space for that) and
//! moves the backup of the partition table (GPT) to the new end, which macOS wants there before it touches the table.
//! The partition and its APFS container are then the guest's: `diskutil apfs resizeContainer`, on the running system.
//! Anthem's helper does it at the next start (guest.rs); without the helper the user is told the command.
//!
//! Every step leaves a disk that starts: the old table stays valid until the new header, one sector, is written last.
//! The image is only written with qemu-img, which holds QEMU's own lock on it.

use crate::machine::{qemu_img, Machine};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

pub const GIB: u64 = 1 << 30;
/// Dynamically allocated: what is not used costs nothing.
pub const DEFAULT: u64 = 128 * GIB;
/// What an installation needs to be used (docs/DESIGN.md has the measurement).
pub const MIN: u64 = 64 * GIB;
/// The empty disk of a machine that Anathema's installer installs on: it builds macOS on that disk.
pub const MIN_INSTALLER: u64 = 128 * GIB;
pub const MAX: u64 = 8192 * GIB;

/// In the machine's folder: its disk is larger than the guest's container. Its text is the disk's size.
const PENDING: &str = "disk-grow";

/// What the guest runs, as root: the container that holds the running system takes all that is free behind it.
/// -69743 is diskutil's "The new size must be different than the existing size": it was done before.
pub const IN_GUEST: &str = "s=$(diskutil info -plist / | plutil -extract APFSPhysicalStores.0.APFSPhysicalStore raw -) || exit 1; \
    o=$(diskutil apfs resizeContainer \"$s\" 0 2>&1); r=$?; printf '%s\\n' \"$o\"; [ $r = 0 ] || case $o in *-69743*) true ;; *) false ;; esac";

/// For a machine without Anthem's helper: what the user has to do, once.
pub const BY_HAND: &str = "To use the added space, run this once in the guest's Terminal: sudo diskutil apfs resizeContainer \"$(diskutil info -plist / | plutil -extract APFSPhysicalStores.0.APFSPhysicalStore raw -)\" 0";

/// "200G", "200" (GB) or "1T", in bytes; the bounds are the caller's.
pub fn parse(text: &str) -> Result<u64> {
    let t = text.trim();
    let (n, unit) = match t.chars().last() {
        Some('T' | 't') => (&t[..t.len() - 1], 1024),
        Some('G' | 'g') => (&t[..t.len() - 1], 1),
        _ => (t, 1),
    };
    let gb = n.trim().parse::<u64>().ok().and_then(|n| n.checked_mul(unit)).filter(|n| (1..=MAX / GIB).contains(n));
    match gb {
        Some(gb) => Ok(gb * GIB),
        None => bail!("virtual disk size: as 200G or 1T ({} at most), not \"{text}\"", show(MAX)),
    }
}

/// "128 GB", "1.5 TB"
pub fn show(bytes: u64) -> String {
    let gb = bytes as f64 / GIB as f64;
    let (n, unit) = if gb >= 1024.0 { (gb / 1024.0, "TB") } else { (gb, "GB") };
    let n = format!("{n:.1}");
    format!("{} {unit}", n.strip_suffix(".0").unwrap_or(&n))
}

/// The size for a new disk, from what the user gave ("": the default).
pub fn chosen(text: &str, min: u64) -> Result<u64> {
    if text.trim().is_empty() {
        return Ok(DEFAULT.max(min));
    }
    let bytes = parse(text)?;
    ensure!(bytes >= min, "virtual disk size: {} at least, not {}", show(min), show(bytes));
    Ok(bytes)
}

/// Said where the host could run out of space before the guest does. None: it can't.
pub fn overcommitted(bytes: u64, free: u64) -> Option<String> {
    (bytes > free).then(|| {
        format!(
            "The virtual disk ({}) is larger than the free space on the host ({}). It is dynamically allocated: if the host's storage fills up, the guest is paused or its writes fail",
            show(bytes),
            show(free)
        )
    })
}

/// The same for a disk of `bytes` (0: the default) in the folder `dir`.
pub fn overcommits(dir: &Path, bytes: u64) -> Option<String> {
    overcommitted(if bytes == 0 { DEFAULT } else { bytes }, crate::doctor::disk_free(dir)?)
}

/// The bounds and the default, for a window's control: in GB.
pub fn limits(free: Option<u64>) -> Value {
    json!({"min_gb": MIN / GIB, "min_installer_gb": MIN_INSTALLER / GIB, "default_gb": DEFAULT / GIB, "max_gb": MAX / GIB,
           "free_gb": free.map(|f| f / GIB), "allocation": "dynamic"})
}

/// The size the guest sees, from the image's own header (qcow2) or its length (raw).
pub fn virtual_size(image: &Path) -> Option<u64> {
    use std::io::Read;
    let mut b = [0; 32];
    let mut f = std::fs::File::open(image).ok()?;
    let len = f.metadata().ok()?.len();
    if f.read_exact(&mut b).is_ok() && b.starts_with(b"QFI\xfb") {
        return Some(u64::from_be_bytes(b[24..32].try_into().ok()?));
    }
    Some(len)
}

// ---- the partition table (GPT, sectors of 512 bytes) ----

const SECTOR: u64 = 512;
/// The protective MBR, the header and the table.
const HEAD: u64 = 34 * SECTOR;

pub(crate) fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |c, b| (0..8).fold(c ^ u32::from(*b), |c, _| (c >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(c & 1))))
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn le64(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

const APFS: [u8; 16] = [0xef, 0x57, 0x34, 0x7c, 0x00, 0x00, 0xaa, 0x11, 0xaa, 0x11, 0x00, 0x30, 0x65, 0x43, 0xec, 0xac];

/// What to write, in this order, so that the table fits a disk of `bytes`: (offset, data). `head`: the disk's first 34
/// sectors. Empty: it fits already. An error: a disk whose space the guest could not take.
fn moved(head: &[u8], bytes: u64) -> Result<Vec<(u64, Vec<u8>)>> {
    ensure!(head.len() as u64 == HEAD, "the partition table could not be read");
    let mut h = head[512..1024].to_vec();
    ensure!(h.starts_with(b"EFI PART"), "the disk has no GPT partition table (or sectors other than 512 bytes)");
    let len = le32(&h, 12) as usize;
    let sum = |h: &[u8]| {
        let mut h = h[..len].to_vec();
        h[16..20].fill(0);
        crc32(&h)
    };
    ensure!((92..=512).contains(&len) && sum(&h) == le32(&h, 16), "the partition table's header is damaged");
    let (count, each) = (le32(&h, 80) as usize, le32(&h, 84) as usize);
    ensure!(le64(&h, 24) == 1 && le64(&h, 72) == 2 && count * each == 128 * 128 && each == 128, "the partition table has a layout Anthem does not know");
    let table = &head[1024..];
    ensure!(crc32(table) == le32(&h, 88), "the partition table is damaged");
    let last_part = table.chunks(each).filter(|e| e[..16] != [0; 16]).max_by_key(|e| le64(e, 40));
    let last_part = last_part.context("the disk has no partitions: install macOS first")?;
    ensure!(last_part[..16] == APFS, "the last partition on the disk is not APFS: macOS could not extend its container into the added space");
    let last = bytes / SECTOR - 1;
    ensure!(le64(last_part, 40) <= last - 33, "the disk is smaller than its partitions");
    if le64(&h, 32) == last {
        return Ok(Vec::new());
    }
    // the backup: the table, then the header in the last sector
    h[48..56].copy_from_slice(&(last - 33).to_le_bytes());
    let mut backup = h.clone();
    backup[24..32].copy_from_slice(&last.to_le_bytes());
    backup[32..40].copy_from_slice(&1u64.to_le_bytes());
    backup[72..80].copy_from_slice(&(last - 32).to_le_bytes());
    let c = sum(&backup);
    backup[16..20].copy_from_slice(&c.to_le_bytes());
    h[32..40].copy_from_slice(&last.to_le_bytes());
    let c = sum(&h);
    h[16..20].copy_from_slice(&c.to_le_bytes());
    // (the protective MBR says how long the disk is, as far as it can)
    let mut mbr = head[..512].to_vec();
    if mbr[450] == 0xee {
        mbr[458..462].copy_from_slice(&u32::try_from(last).unwrap_or(u32::MAX).to_le_bytes());
    }
    Ok(vec![((last - 32) * SECTOR, [table, &backup[..]].concat()), (0, mbr), (SECTOR, h)])
}

fn run(img: &Path, args: &[&str], what: &str) -> Result<()> {
    let out = Command::new(img).args(args).output()?;
    ensure!(out.status.success(), "{what}: {}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(())
}

/// Enlarges a qcow2 image that no QEMU has open and moves the backup of its partition table to the new end.
/// Repeating it with the same size finishes what was interrupted.
pub(crate) fn enlarge(image: &Path, bytes: u64) -> Result<()> {
    let img = qemu_img()?;
    let at = image.to_str().context("the disk's path is not UTF-8")?;
    let folder = image.parent().context("the disk is in no folder")?;
    let (head, part) = (folder.join("disk-grow.head"), folder.join("disk-grow.part"));
    let (head_at, part_at) = (head.to_str().context("path")?, part.to_str().context("path")?);
    let done = (|| {
        run(&img, &["dd", "-f", "qcow2", "-O", "raw", "bs=512", "count=34", &format!("if={at}"), &format!("of={head_at}")], "qemu-img could not read the disk")?;
        // (looked at before anything is changed)
        let writes = moved(&std::fs::read(&head)?, bytes)?;
        if virtual_size(image).unwrap_or(0) < bytes {
            run(&img, &["resize", "-q", "-f", "qcow2", at, &bytes.to_string()], "qemu-img could not resize the disk")?;
        }
        for (offset, data) in writes {
            std::fs::write(&part, &data)?;
            let to = format!(
                "driver=raw,offset={offset},size={},file.driver=qcow2,file.file.driver=file,file.file.filename={}",
                data.len(),
                at.replace(',', ",,")
            );
            run(&img, &["convert", "-n", "-f", "raw", "--target-image-opts", part_at, &to], "qemu-img could not write the partition table")?;
        }
        Ok(())
    })();
    let _ = std::fs::remove_file(&head);
    let _ = std::fs::remove_file(&part);
    done
}

/// Is the guest still to take the space its disk was given?
pub fn pending(m: &Machine) -> bool {
    m.dir.join(PENDING).is_file()
}

pub(crate) fn guest_took_it(folder: &Path) {
    let _ = std::fs::remove_file(folder.join(PENDING));
}

pub(crate) fn expect_guest(folder: &Path, bytes: u64) -> Result<()> {
    Ok(std::fs::write(folder.join(PENDING), format!("{bytes}\n"))?)
}

/// The disk of a machine, for `anthem disk` and a window.
pub fn status(m: &Machine) -> Value {
    let disk = m.disk();
    let size = virtual_size(&disk);
    let mut v = json!({"file": disk, "size_gb": size.map(|s| s as f64 / GIB as f64), "size": size.map(show),
                       "allocated": std::fs::metadata(&disk).ok().map(|md| show(allocated(&md))), "guest_pending": pending(m)});
    if pending(m) && !crate::adb::has(m) {
        v["in_guest"] = json!(BY_HAND);
    }
    v
}

fn allocated(md: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    return std::os::unix::fs::MetadataExt::blocks(md) * 512;
    #[cfg(not(unix))]
    md.len()
}

/// Increases a powered-off machine's virtual disk. Answers what happens next.
pub fn grow(m: &Machine, bytes: u64) -> Result<String> {
    match m.state().as_str() {
        "off" => {}
        "suspended" => bail!("\"{}\" is suspended: resume it and shut the guest down first. The saved state belongs to a disk of the old size", m.name()),
        _ => bail!("\"{}\" is running: shut the guest down first. The virtual disk is resized while the VM is powered off", m.name()),
    }
    ensure!(m.meta["disk"]["from"] != "link", "this machine uses a linked disk image, which other machines may use too: Anthem does not resize it");
    let disk = m.disk();
    let now = virtual_size(&disk).with_context(|| format!("there is no disk {}", disk.display()))?;
    ensure!(bytes <= MAX, "virtual disk size: {} at most", show(MAX));
    ensure!(bytes >= now, "the virtual disk has {}: it can be increased, not reduced", show(now));
    if bytes == now && !pending(m) {
        return Ok(format!("The virtual disk already has {}", show(now)));
    }
    let was_pending = pending(m);
    expect_guest(&m.dir, bytes)?;
    if let Err(e) = enlarge(&disk, bytes) {
        if !was_pending && virtual_size(&disk) == Some(now) {
            guest_took_it(&m.dir); // (nothing was changed)
        }
        return Err(e);
    }
    let warning = overcommits(&m.dir, bytes).map(|w| format!(". Warning: {w}")).unwrap_or_default();
    Ok(format!(
        "The virtual disk has {}. {}{warning}",
        show(bytes),
        if crate::adb::has(m) { "The guest extends its APFS container at the next start" } else { BY_HAND }
    ))
}

#[cfg(test)]
#[path = "vdisk/tests.rs"]
mod tests;
