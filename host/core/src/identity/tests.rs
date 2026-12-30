use super::*;

const NEW: Loader = Loader { reads: true, by_hand: false };

#[test]
fn random_values_are_the_generators() {
    let a = random().unwrap();
    assert!(a.outside_generated().is_empty());
    assert_ne!(a.serial, random().unwrap().serial);
    let text = file_for(&a, NEW).unwrap();
    assert_eq!(read_file(&text), Some((a, false)));
}

#[test]
fn a_value_the_loader_would_ignore_is_refused_at_its_field() {
    let mut v = random().unwrap();
    v.serial = "TEST00000000".into();
    v.rom = "01".into();
    let wrong: Vec<&str> = file_for(&v, NEW).unwrap_err().into_iter().map(|w| w.0).collect();
    assert_eq!(wrong, ["serial", "rom"]);
    v.model = "MacTest1,1".into();
    assert_eq!(file_for(&v, NEW).unwrap_err()[0].0, "model");
}

#[test]
fn values_typed_by_hand_need_a_loader_that_takes_them() {
    let hand = Loader { reads: true, by_hand: true };
    let typed = Values::from_json(&serde_json::json!({"model": "Test1,1", "board_id": "mac-0123456789abcdef", "serial": "testserial01", "mlb": "TESTBOARDSERIAL01", "rom": "01:23:45:67:89:AB"}));
    assert!(file_for(&typed, NEW).is_err());
    let text = file_for(&typed, hand).unwrap();
    assert!(text.contains("\nkind=hand\nmodel=Test1,1\nboard-id=Mac-0123456789ABCDEF\nserial=TESTSERIAL01\n"), "{text}");
    assert_eq!(read_file(&text), Some((typed, true)));
    // only a serial number: the others are left out
    let one = Values { serial: "TESTSERIAL01".into(), ..Values::default() };
    let text = file_for(&one, hand).unwrap();
    assert!(!text.contains("mlb=") && !text.contains("model="));
    assert_eq!(read_file(&text), Some((one, true)));
    for (field, value) in [("model", "Test,1"), ("board_id", "Mac-012"), ("serial", "SHORT"), ("mlb", "TEST"), ("rom", "000000000000")] {
        let mut v = serde_json::json!({"mlb": "TESTBOARDSERIAL01", "rom": "0123456789ab"});
        v[field] = value.into();
        assert_eq!(file_for(&Values::from_json(&v), hand).unwrap_err()[0].0, field, "{field}={value}");
    }
    assert_eq!(file_for(&Values::from_json(&serde_json::json!({"rom": "0123456789ab"})), hand).unwrap_err()[0].0, "mlb");
    assert!(file_for(&Values::default(), hand).is_err());
    assert!(Loader::of(b"..anathema-identity..").by_hand);
}

#[test]
fn a_damaged_file_is_not_read() {
    let text = file_for(&random().unwrap(), NEW).unwrap();
    assert_eq!(read_file(&text.replace("rom=", "rom=0")), None);
}

#[test]
fn the_loader_is_asked_what_it_reads() {
    let mut program = b"MZ....".to_vec();
    assert!(!Loader::of(&program).reads);
    program.extend("\\anathema\\xmacid".encode_utf16().flat_map(u16::to_le_bytes));
    assert!(Loader::of(&program).reads);
}

#[test]
fn a_uuid_that_tells_nothing_is_refused() {
    assert!(uuid_ok("01234567-89AB-CDEF-0123-456789ABCDEF"));
    for bad in ["", "00000000-0000-0000-0000-000000000000", "FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF", "01234567-89AB-CDEF-0123-456789ABCDE"] {
        assert!(!uuid_ok(bad), "{bad}");
    }
}

/// A GPT disk with a FAT EFI partition, as a qcow2 over a raw base: the file goes in and out through the overlay, and
/// the base keeps its bytes. Needs qemu-img, qemu-io and mtools; says so and passes where they are not there.
#[test]
fn the_file_goes_onto_a_disk_and_off_again() {
    let there = |n: &str| paths::on_path(n).is_some();
    if !["qemu-img", "qemu-io", "mcopy", "mtype", "mdel", "mmd", "mformat"].into_iter().all(there) {
        eprintln!("skipped: qemu-img, qemu-io or mtools is not here");
        return;
    }
    let tmp = Scratch::new(&std::env::temp_dir()).unwrap();
    let d = &tmp.0;
    let (base, disk) = (d.join("base.raw"), d.join("disk,1.qcow2"));
    let (first, sectors) = (2048u64, 64 * 2048u64);
    let mut image = vec![0u8; ((first + sectors + 40) * 512) as usize];
    image[512..520].copy_from_slice(b"EFI PART");
    image[1024..1040].copy_from_slice(&ESP);
    image[1056..1064].copy_from_slice(&first.to_le_bytes());
    image[1064..1072].copy_from_slice(&(first + sectors - 1).to_le_bytes());
    std::fs::write(&base, &image).unwrap();
    let fat = format!("{}@@{}", base.display(), first * 512);
    let run = |name: &str, args: &[&str]| assert!(Command::new(name).env("MTOOLS_SKIP_CHECK", "1").args(args).status().unwrap().success(), "{name}");
    run("mformat", &["-i", &fat, "-T", &sectors.to_string(), "::"]);
    run("mmd", &["-i", &fat, "::/EFI", "::/EFI/BOOT"]);
    let loader = d.join("loader");
    let mut program = vec![0u8; 100];
    program.extend("\\anathema\\xmacid".encode_utf16().flat_map(u16::to_le_bytes));
    std::fs::write(&loader, &program).unwrap();
    run("mcopy", &["-i", &fat, loader.to_str().unwrap(), LOADER]);
    let before = std::fs::read(&base).unwrap();
    run("qemu-img", &["create", "-q", "-f", "qcow2", "-F", "raw", "-b", base.to_str().unwrap(), disk.to_str().unwrap()]);

    let (l, file) = look_at(&disk, true, d).unwrap();
    assert_eq!((l.map(|l| l.reads), file), (Some(true), None));
    let text = file_for(&random().unwrap(), NEW).unwrap();
    write_to(&disk, true, d, Some(&text)).unwrap();
    assert_eq!(look_at(&disk, true, d).unwrap().1.as_deref(), Some(text.as_bytes()));
    assert!(strip(&disk, true, d).unwrap());
    assert_eq!(look_at(&disk, true, d).unwrap().1, None);
    assert!(!strip(&disk, true, d).unwrap());
    assert_eq!(std::fs::read(&base).unwrap(), before, "the base image was written to");
    assert_eq!(std::fs::read_dir(d).unwrap().filter(|e| e.as_ref().unwrap().path().is_dir()).count(), 0, "scratch left");
}
