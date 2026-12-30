use super::*;

#[path = "gpt_fixture.rs"]
mod gpt_fixture;
use gpt_fixture::{head, seal, APFS_AT};

/// Is this a header that belongs in sector `at` of a disk whose last sector is `last`?
fn good(h: &[u8], at: u64, other: u64, table: &[u8]) {
    let mut z = h[..92].to_vec();
    z[16..20].fill(0);
    assert_eq!(crc32(&z), le32(h, 16));
    assert_eq!((le64(h, 24), le64(h, 32)), (at, other));
    assert_eq!(crc32(table), le32(h, 88));
}

#[test]
fn crc32_is_the_one_gpt_uses() {
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
}

#[test]
fn sizes_as_people_write_them() {
    assert_eq!(parse("200G").unwrap(), 200 * GIB);
    assert_eq!(parse(" 200 ").unwrap(), 200 * GIB);
    assert_eq!(parse("1T").unwrap(), 1024 * GIB);
    for bad in ["", "0", "-5G", "12M", "9T", "a lot", "99999999999999999999G", "18446744073709551615T"] {
        assert!(parse(bad).is_err(), "{bad}");
    }
    assert_eq!((show(128 * GIB), show(1536 * GIB)), ("128 GB".into(), "1.5 TB".into()));
    assert_eq!(chosen("", MIN).unwrap(), DEFAULT);
    assert_eq!(chosen("", 300 * GIB).unwrap(), 300 * GIB);
    assert!(chosen("32G", MIN).unwrap_err().to_string().contains("at least"));
    assert!(overcommitted(200 * GIB, 100 * GIB).unwrap().contains("dynamically allocated"));
    assert!(overcommitted(100 * GIB, 200 * GIB).is_none());
}

#[test]
fn the_backup_table_moves_to_the_new_end() {
    let (old, new) = (64 << 20, 200 * GIB);
    let d = head(old);
    let w = moved(&d, new).unwrap();
    let last = new / SECTOR - 1;
    // the primary header is written last: until then the old table is the valid one
    assert_eq!(w.iter().map(|(at, _)| *at).collect::<Vec<_>>(), [(last - 32) * SECTOR, 0, SECTOR]);
    assert_eq!(w[0].0 + w[0].1.len() as u64, new);
    good(&w[2].1, 1, last, &d[1024..]);
    good(&w[0].1[128 * 128..], last, 1, &w[0].1[..128 * 128]);
    assert_eq!(le64(&w[2].1, 48), last - 33);
    assert_eq!(le64(&w[0].1[128 * 128..], 72), last - 32);
    assert_eq!(le32(&w[1].1, 458), last as u32);
    // the same disk again: nothing left to do
    let mut after = d.clone();
    after[..512].copy_from_slice(&w[1].1);
    after[512..1024].copy_from_slice(&w[2].1);
    assert!(moved(&after, new).unwrap().is_empty());
    // a disk of more sectors than the MBR can say
    assert_eq!(le32(&moved(&d, 4096 * GIB).unwrap()[1].1, 458), u32::MAX);
}

#[test]
fn a_disk_the_guest_could_not_extend_is_left_alone() {
    let new = 200 * GIB;
    let refused = |d: &[u8]| moved(d, new).unwrap_err().to_string();
    assert!(refused(&vec![0; HEAD as usize]).contains("no GPT"));
    let mut d = head(64 << 20);
    d[APFS_AT + 40] ^= 1;
    assert!(refused(&d).contains("damaged"));
    let mut d = head(64 << 20);
    d[540] ^= 1;
    assert!(refused(&d).contains("header is damaged"));
    let mut d = head(64 << 20);
    d[APFS_AT] ^= 1;
    seal(&mut d);
    assert!(refused(&d).contains("not APFS"));
    let mut d = head(64 << 20);
    d[1024..].fill(0);
    seal(&mut d);
    assert!(refused(&d).contains("no partitions"));
    assert!(moved(&head(64 << 20), 32 << 20).unwrap_err().to_string().contains("smaller"));
}

/// With qemu-img: an overlay on a read-only image, in a folder with a comma in its name.
#[test]
fn an_overlay_is_enlarged_and_its_base_is_not_touched() {
    let Ok(img) = qemu_img() else { return eprintln!("no qemu-img here: not tested") };
    let dir = std::env::temp_dir().join(format!("anthem-vdisk,{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (base, disk) = (dir.join("base.img"), dir.join("disk.qcow2"));
    let (old, new) = (64u64 << 20, 200 * GIB);
    std::fs::write(&base, head(old)).unwrap();
    std::fs::OpenOptions::new().write(true).open(&base).unwrap().set_len(old).unwrap();
    let before = std::fs::read(&base).unwrap();
    run(&img, &["create", "-q", "-f", "qcow2", "-F", "raw", "-b", base.to_str().unwrap(), disk.to_str().unwrap()], "create").unwrap();
    assert_eq!(virtual_size(&disk), Some(old));
    enlarge(&disk, new).unwrap();
    assert_eq!(virtual_size(&disk), Some(new));
    assert!(std::fs::read(&base).unwrap() == before);
    // read back through qcow2
    let out = dir.join("head");
    let (from, to) = (format!("if={}", disk.display()), format!("of={}", out.display()));
    run(&img, &["dd", "-f", "qcow2", "-O", "raw", "bs=512", "count=34", &from, &to], "read").unwrap();
    let d = std::fs::read(&out).unwrap();
    good(&d[512..1024], 1, new / SECTOR - 1, &d[1024..]);
    let end = new / SECTOR - 33;
    let (count, skip) = (format!("count={}", end + 33), format!("skip={end}"));
    run(&img, &["dd", "-f", "qcow2", "-O", "raw", "bs=512", &count, &skip, &from, &to], "read").unwrap();
    let b = std::fs::read(&out).unwrap();
    assert_eq!(b.len() as u64, 33 * SECTOR);
    good(&b[128 * 128..], new / SECTOR - 1, 1, &b[..128 * 128]);
    // interrupted after the resize, before the table: the same size again finishes it
    run(&img, &["resize", "-q", "-f", "qcow2", disk.to_str().unwrap(), "300G"], "resize").unwrap();
    enlarge(&disk, 300 * GIB).unwrap();
    run(&img, &["dd", "-f", "qcow2", "-O", "raw", "bs=512", "count=34", &from, &to], "read").unwrap();
    assert_eq!(le64(&std::fs::read(&out).unwrap(), 544), 300 * GIB / SECTOR - 1);
    assert!(!dir.join("disk-grow.part").exists() && !dir.join("disk-grow.head").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_container_that_is_extended_already_is_no_failure() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("anthem-extend-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let tool = |name: &str, body: &str| {
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    tool("plutil", "cat >/dev/null; echo disk0s2");
    let run = |said: &str, rc: i32| {
        // (what macOS 27.3 says, word for word)
        tool("diskutil", &format!("[ \"$1\" = info ] && exit 0\n[ \"$*\" = 'apfs resizeContainer disk0s2 0' ] || exit 9\necho '{said}'\nexit {rc}"));
        let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
        Command::new("sh").args(["-c", IN_GUEST]).env("PATH", path).status().unwrap().success()
    };
    assert!(run("Finished APFS operation", 0));
    assert!(run("Error: -69743: The new size must be different than the existing size", 1));
    assert!(!run("Error: -69519: The target disk is too small for this operation", 1));
    std::fs::remove_dir_all(&dir).unwrap();
}
