//! Two versions of macOS side by side, and a work folder from before there was a choice. In a program of
//! its own, with one test at a time: the work folder is named by the environment. Every file is made up.

use anthem_core::machine::{Create, DiskFrom, Machine};
use anthem_core::setup;
use anthem_core::versions::{self, Version};
use anthem_core::{engine, settings};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

static ONE: Mutex<()> = Mutex::new(());

struct Work {
    at: PathBuf,
    _one: MutexGuard<'static, ()>,
}

impl Work {
    fn new(name: &str) -> Work {
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let at = std::env::temp_dir().join(format!("anthem-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(&at).unwrap();
        let at = at.canonicalize().unwrap();
        std::env::set_var("ANTHEM_WORK", at.join("work"));
        Work { at, _one: one }
    }
    fn file(&self, name: &str, text: &str) -> PathBuf {
        let f = self.at.join(name);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, text).unwrap();
        f
    }
    /// An Anathema checkout with the files set-up looks for; `conf`: its builds.conf.
    fn checkout(&self, name: &str, conf: Option<&str>) -> PathBuf {
        for (f, text) in [
            ("crates/anathema-media/Cargo.toml", ""),
            ("tools/m27/aot/Cargo.toml", ""),
            ("tools/m27/r273/pipeline/fetch_apple.py", "--license-only"),
            ("tools/m27/kext/fetch_kernel_headers.py", "--license-only"),
            ("tools/m27/aot/rt/sdkfree/fetch-libcxx.sh", ""),
            ("tools/m27/r273/pipeline/05-src-portable.sh", ""),
            ("tools/m27/r273/pipeline/10-tahoe-portable.sh", "none"),
            ("tools/m27/r273/pipeline/30-root-portable.sh", ""),
            ("tools/m27/r273/pipeline/40-aot-portable.sh", ""),
            ("tools/m27/r273/pipeline/50-payload-portable.sh", ""),
            ("tools/m27/r273/pipeline/70-stick-portable.sh", "M27_HEADLESS"),
        ] {
            self.file(&format!("{name}/{f}"), text);
        }
        if let Some(c) = conf {
            self.file(&format!("{name}/tools/m27/r273/pipeline/builds.conf"), c);
        }
        self.at.join(name)
    }
    /// What an Anthem without versions left: its engine, its system, a machine made from it.
    fn old(&self) -> Value {
        let checkout = self.checkout("anathema", None);
        self.file("m27/kdk/k_26C5056a/kdk_files/System/Library/Kernels/kernel", "kernel");
        std::fs::create_dir_all(self.at.join("m27/sdk/MacOSX.sdk/System/Library/Frameworks/Kernel.framework/Headers")).unwrap();
        for f in ["deb/anthem-desktop.target.qcow2", "deb/anthem-desktop.stick.img", "tree273.meta.json", "aot/list.tsv", "adbd/nocry-adbd"]
        {
            self.file(&format!("work/system/{f}"), "");
        }
        std::fs::create_dir_all(self.at.join("work/system/tree273/System")).unwrap();
        let w = json!({"engine": {"checkout": checkout, "kdk": self.at.join("m27/kdk"), "sdk": self.at.join("m27/sdk/MacOSX.sdk")},
                       "something": "else"});
        self.file("work/work.json", &w.to_string());
        let base = self.at.join("work/system/deb/anthem-desktop.target.qcow2");
        let m = json!({"name": "Old", "kind": "desktop", "created": 1, "disk": {"from": "overlay", "base": base}, "settings": {"gpu": "virtio"},
                       "stick": {"built": 1, "engine": "a24b4a8", "switches": {}}});
        self.file("work/machines/old/machine.json", &m.to_string());
        self.file("work/machines/old/stick.img", "");
        w
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.at);
    }
}

fn tree(at: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut todo = vec![at.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            out.push(format!("{} {:?}", p.display(), std::fs::read(&p).ok().map(|b| b.len())));
            if p.is_dir() && !p.is_symlink() {
                todo.push(p);
            }
        }
    }
    out.sort();
    out
}

const FINAL: &str = "M27_BUILD=26C62\nM27_KDK_BUILD=26C60\n";

#[test]
fn an_old_work_folder_is_the_beta_and_stays_as_it_is() {
    let w = Work::new("old");
    // (nothing there yet: what Anathema's released installer makes)
    assert_eq!(versions::default(), anthem_core::release::version());
    w.old();
    let before = tree(&w.at);
    let first = Version::of(versions::FIRST);
    assert_eq!(versions::default(), first);
    assert!(setup::systems(&first)[0]["disk"].as_str().unwrap().starts_with(w.at.join("work/system").to_str().unwrap()));
    assert_eq!(setup::left_behind(), None, "what was finished is not left behind");
    let d = engine::describe(&first);
    assert!(d["set"] == true && d["kdk"] == json!(w.at.join("m27/kdk")), "{d}");
    assert!(!d["missing"].to_string().contains("Kernel Debug Kit") && !d["missing"].to_string().contains("headers"), "{d}");
    let m = Machine::open("old").unwrap();
    let s = m.summary();
    assert_eq!(
        (&s["macos"]["disk"], &s["macos"]["stick"], &s["macos"]["match"]),
        (&json!("26C5056a"), &json!("26C5056a"), &json!(true)),
        "{s}"
    );
    assert_eq!(m.macos().note_before_start("old"), None);
    // nothing of it was written to or moved by looking
    assert_eq!(tree(&w.at), before);
}

#[test]
fn a_second_version_stands_beside_the_first() {
    let w = Work::new("second");
    let old = w.old();
    let (first, last) = (Version::of(versions::FIRST), Version::of("26C62"));
    // a checkout goes to the version it is for, and is refused for another
    let checkout = w.checkout("final", Some(FINAL));
    assert!(engine::set(&json!({"checkout": checkout, "macos": "26C5056a"})).is_err());
    assert_eq!(engine::set(&json!({ "checkout": checkout })).unwrap(), last);
    let now: Value = serde_json::from_slice(&std::fs::read(w.at.join("work/work.json")).unwrap()).unwrap();
    assert_eq!((&now["engine"], &now["something"]), (&old["engine"], &json!("else")));
    let d = engine::describe(&last);
    assert!(d["missing"].to_string().contains("no extracted Kernel Debug Kit 26C60"), "{d}");
    // the beta's headers serve it, its Kernel Debug Kit does not
    assert_eq!(d["sdk"], json!(w.at.join("m27/sdk/MacOSX.sdk")));
    w.file("kits/k_26C60/kdk_files/System/Library/Kernels/kernel", "kernel");
    engine::set(&json!({"kdk": w.at.join("kits"), "macos": "26C62"})).unwrap();
    assert!(!engine::describe(&last)["missing"].to_string().contains("Kernel Debug Kit"));
    assert!(engine::set(&json!({"kdk": w.at.join("kits")})).is_err(), "the usual version is the beta still");

    // its files are its own
    for f in ["deb/anthem-desktop.target.qcow2", "deb/anthem-desktop.stick.img"] {
        w.file(&format!("work/macos/26C62/system/{f}"), "");
    }
    assert_eq!(versions::default(), first, "one set up later changes nothing for who used the one before");
    assert_eq!(versions::set_default("26C62").unwrap(), last);
    assert_eq!(versions::default(), last);
    versions::set_default("26C5056a").unwrap();
    assert_eq!(setup::systems(&last)[0]["macos"], "26C62");
    assert!(setup::systems(&first)[0]["disk"].as_str().unwrap().contains("work/system/deb"));

    // the checkout moved on: it is no longer the beta's, and says so
    w.file("anathema/tools/m27/r273/pipeline/builds.conf", FINAL);
    let d = engine::describe(&first);
    assert!(d["missing"].to_string().contains("is for macOS 26C62 now"), "{d}");
    assert_eq!(setup::systems(&first).as_array().unwrap().len(), 1);
}

#[test]
fn a_machine_knows_its_builds() {
    let w = Work::new("machine");
    w.old();
    let image = |build: &str| {
        let d = Version::of(build).system_dir().join("deb");
        std::fs::create_dir_all(&d).unwrap();
        let disk = d.join("anthem-desktop.target.qcow2");
        let made = std::process::Command::new("qemu-img").args(["create", "-q", "-f", "qcow2"]).arg(&disk).arg("1M").status();
        if !made.is_ok_and(|s| s.success()) {
            return None;
        }
        std::fs::write(d.join("anthem-desktop.stick.img"), b"").unwrap();
        Some((disk, d.join("anthem-desktop.stick.img")))
    };
    let Some((disk, stick)) = image("26C62") else { return eprintln!("no qemu-img: not tried") };
    let make = |name: &str, disk: PathBuf| {
        let c =
            Create { name: name.into(), disk, stick: stick.clone(), disk_from: DiskFrom::Copy, kind: String::new(), disk_size: None, settings: json!({}) };
        Machine::create(&c, &|_| {}).unwrap()
    };
    let mut m = make("New", disk.clone());
    let b = m.macos();
    assert_eq!((b.disk.as_deref(), b.stick.as_deref(), b.wanted.as_str()), (Some("26C62"), Some("26C62"), "26C62"));
    assert_eq!(b.note_before_build(), None);
    // its stick from another build: allowed, with a warning before it is built and before it starts
    m.set_settings(&json!({"macos": "26C5056a"})).unwrap();
    assert_eq!(m.macos().wanted, "26C5056a");
    assert!(m.macos().note_before_build().unwrap().contains("the system on the disk of macOS 27.3 (26C62)"));
    assert!(versions::mismatch("26C62", "26A1").contains("never tried"));
    assert!(m.macos().note_before_start("new").unwrap().contains("anthem stick new build"));
    m.meta["stick"]["macos"] = json!("26C5056a");
    m.save().unwrap();
    assert_eq!(Machine::open("new").unwrap().summary()["macos"]["match"], false);
    assert!(m.set_settings(&json!({"macos": "26Z99"})).is_err());
    m.set_settings(&json!({"macos": "disk"})).unwrap();
    assert!(m.settings().get("macos").is_none(), "the default is not written down");
    // an image from nowhere: not known, until the guest has said it
    let alone = w.at.join("alone/x.qcow2");
    std::fs::create_dir_all(alone.parent().unwrap()).unwrap();
    std::fs::copy(&disk, &alone).unwrap();
    let m = make("Alone", alone);
    assert_eq!(m.macos().disk, None);
    std::fs::write(m.dir.join("macos.json"), r#"{"build": "26B131"}"#).unwrap();
    assert_eq!(m.macos().disk.as_deref(), Some("26B131"));
    assert_eq!(settings::text(m.settings(), "macos"), "disk");
}

#[test]
fn a_licence_is_accepted_for_one_version() {
    let w = Work::new("licence");
    w.file("work/library/licences.json", r#"{"abc": {"what": "x", "accepted": "2026-12-14T00:00:00Z", "text": "/t"}}"#);
    assert!(setup::accepted("abc", &Version::of(versions::FIRST)).is_some());
    assert_eq!(setup::accepted("abc", &Version::of("26C62")), None);
    w.file("work/library/licences.json", r#"{"abc": {"accepted": "2", "macos": {"26C62": "2"}}}"#);
    assert_eq!(setup::accepted("abc", &Version::of(versions::FIRST)), None);
    assert_eq!(setup::accepted("abc", &Version::of("26C62")).as_deref(), Some("2"));
}

#[test]
fn an_old_set_up_that_was_not_finished_stands_in_nobodys_way() {
    let w = Work::new("half");
    w.file("work/macos/26C62/system/done/extract", "");
    w.file("work/macos/26C62/system/root27/file", "Apple's");
    // (it was the one meant where none was named)
    w.file("work/work.json", r#"{"macos": "26C62"}"#);
    let before = tree(&w.at);
    assert_eq!(versions::default(), anthem_core::release::version());
    let p = anthem_core::release::plan();
    assert_eq!((&p["next"], &p["ready"]), (&json!("get"), &json!(false)), "{p}");
    let said = p["left_behind"].as_str().unwrap();
    assert!(said.contains("set up afresh") && said.contains(w.at.join("work/macos/26C62/system").to_str().unwrap()), "{said}");
    assert!(setup::plan_text(&p).contains(said));
    assert_eq!(tree(&w.at), before, "nothing of it is touched");
}

/// A second set-up beside a running one is refused, and leaves the events a window is showing.
#[test]
fn a_running_set_up_keeps_its_events() {
    let _w = Work::new("events");
    let v = versions::list().remove(0);
    setup::events_begin(&v).unwrap();
    let lock = setup::hold(&v).unwrap().unwrap();
    std::fs::write(setup::events_file(&v), "{}\n").unwrap();
    assert!(setup::events_begin(&v).is_err());
    assert_eq!(std::fs::read_to_string(setup::events_file(&v)).unwrap(), "{}\n");
    drop(lock);
    setup::events_begin(&v).unwrap();
    assert_eq!(std::fs::read_to_string(setup::events_file(&v)).unwrap(), "");
}

/// One system disk in a work folder: other choices are refused in words that say what to do, and a machine on it does not
/// start on another disk that was put in its place.
#[test]
fn a_finished_set_up_and_its_machines_keep_their_disk() {
    use anthem_core::release::{self, Account};
    use std::os::unix::fs::PermissionsExt;
    let w = Work::new("base");
    let asked = ["helper=on", "user=bob"];
    release::refuse_changes(&asked).unwrap();
    // (a partition table's first sector with the number of the disk, and nothing else)
    let disk = |id: u8| {
        let mut b = vec![0u8; 1 << 20];
        b[512..520].copy_from_slice(b"EFI PART");
        b[568..584].fill(id);
        let f = w.at.join("work/release/system/disk.img");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, b).unwrap();
        f
    };
    let base = disk(1);
    w.file("work/release/system/state.json", r#"{"macos": "26C62", "version": "0.1.4", "user": "ann", "helper": false}"#);
    release::refuse_changes(&[]).unwrap();
    let why = release::refuse_changes(&asked).unwrap_err().to_string();
    for said in ["set up here already (macOS 27.3 (26C62), Anathema 0.1.4, account ann, without Anthem's helper)", "helper=on, user=bob", "ANTHEM_WORK=FOLDER", "go on working"] {
        assert!(why.contains(said), "{why}");
    }
    let bob = Account { user: "bob".into(), password: "p".into(), helper: true, ..Default::default() };
    assert!(release::start_job(Some(&bob)).unwrap_err().to_string().contains("can't be changed afterwards"));
    // a run without choices says that nothing is done; the folder is its owner's alone
    let said = std::cell::RefCell::new(String::new());
    release::run(false, None, &|| panic!("no account is asked for"), &|v| said.borrow_mut().push_str(&v.to_string()), &|_| false, false).unwrap();
    assert!(said.borrow().contains("is set up already; nothing was changed"), "{}", said.borrow());
    assert_eq!(std::fs::metadata(base.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);

    let c = Create { name: "On It".into(), disk: base.clone(), stick: PathBuf::new(), disk_from: DiskFrom::Overlay, kind: String::new(), disk_size: None, settings: json!({}) };
    let Ok(m) = Machine::create(&c, &|_| {}) else { return eprintln!("no qemu-img: not tried") };
    assert_eq!(m.meta["disk"]["base_id"], "01".repeat(16));
    m.check_base().unwrap();
    disk(2);
    let mut m = Machine::open("on-it").unwrap();
    let before = tree(&m.dir);
    let why = m.start().unwrap_err().to_string();
    assert!(why.contains("is not the disk this machine was made from") && why.contains("not started"), "{why}");
    assert_eq!(tree(&m.dir), before);
    std::fs::remove_file(&base).unwrap();
    assert!(m.start().unwrap_err().to_string().contains("is gone"));
    disk(1);
    m.check_base().unwrap();
    // (one of an earlier Anthem has no number and starts as before)
    m.meta["disk"].as_object_mut().unwrap().remove("base_id");
    disk(2);
    m.check_base().unwrap();
}

#[path = "../src/vdisk/gpt_fixture.rs"]
mod gpt_fixture;

/// disk_size at creation and `anthem disk` later: the overlay is larger than its image, the guest is asked to extend its
/// container, and nothing makes the disk smaller.
#[test]
fn a_virtual_disk_grows_and_never_shrinks() {
    use anthem_core::vdisk::{self, GIB};
    let w = Work::new("vdisk");
    let base = w.at.join("mac.img");
    std::fs::write(&base, gpt_fixture::head(64 * GIB)).unwrap();
    std::fs::OpenOptions::new().write(true).open(&base).unwrap().set_len(64 * GIB).unwrap();
    let make = |name: &str, size: Option<u64>, disk_from: DiskFrom| {
        Machine::create(&Create { name: name.into(), disk: base.clone(), stick: PathBuf::new(), disk_from, kind: String::new(), disk_size: size, settings: json!({"adb": "off"}) }, &|_| {})
    };
    let m = match make("As It Is", None, DiskFrom::Overlay) {
        Err(e) if e.to_string().contains("qemu-img was not found") => return eprintln!("no qemu-img: not tried"),
        m => m.unwrap(),
    };
    assert_eq!(vdisk::virtual_size(&m.disk()), Some(64 * GIB));
    assert!(!vdisk::pending(&m) && vdisk::status(&m)["guest_pending"] == false);
    // a new machine's vCPUs and RAM are this host's and written down; the caller's own go over them, also the old 4 and 6 GB
    for (k, v) in anthem_core::resources::Host::here().defaults() {
        assert_eq!(m.settings()[k], v);
    }
    let own = Machine::create(&Create { name: "Own".into(), disk: base.clone(), stick: PathBuf::new(), disk_from: DiskFrom::Overlay, kind: String::new(), disk_size: None, settings: json!({"cpus": 4, "memory": "6G"}) }, &|_| {}).unwrap();
    assert_eq!((settings::text(own.settings(), "cpus"), settings::text(own.settings(), "memory")), ("4".into(), "6G".into()));
    // smaller than the image: refused, and no half-made machine stays
    let why = make("Small", Some(32 * GIB), DiskFrom::Overlay).err().unwrap().to_string();
    assert!(why.contains("can't be smaller"), "{why}");
    assert!(Machine::open("small").is_err());
    // the size the image was made for: the installer's boot partition (202 MB here) comes on top of it, and that is no refusal
    let larger = w.at.join("made.img");
    let made = 64 * GIB + 211_812_352;
    std::fs::write(&larger, gpt_fixture::head(made)).unwrap();
    std::fs::OpenOptions::new().write(true).open(&larger).unwrap().set_len(made).unwrap();
    let same = Machine::create(&Create { name: "Same Size".into(), disk: larger, stick: PathBuf::new(), disk_from: DiskFrom::Overlay, kind: String::new(), disk_size: Some(64 * GIB), settings: json!({"adb": "off"}) }, &|_| {}).unwrap();
    assert_eq!(vdisk::virtual_size(&same.disk()), Some(made));
    assert!(!vdisk::pending(&same));
    let big = make("Big", Some(200 * GIB), DiskFrom::Overlay).unwrap();
    assert_eq!(vdisk::virtual_size(&big.disk()), Some(200 * GIB));
    assert!(vdisk::pending(&big));
    // without adb the user is told the command
    assert!(vdisk::status(&big)["in_guest"].as_str().unwrap().contains("diskutil apfs resizeContainer"));

    assert!(vdisk::grow(&m, 32 * GIB).unwrap_err().to_string().contains("can be increased, not reduced"));
    assert!(vdisk::grow(&m, 64 * GIB).unwrap().contains("already has 64 GB") && !vdisk::pending(&m));
    let said = vdisk::grow(&m, 96 * GIB).unwrap();
    assert!(said.contains("has 96 GB") && said.contains("Terminal"), "{said}");
    assert_eq!(vdisk::virtual_size(&m.disk()), Some(96 * GIB));
    assert!(vdisk::pending(&m));
    // a disk macOS could not extend is left as it is, and the guest is asked nothing
    std::fs::write(&base, vec![0u8; 1 << 20]).unwrap();
    let blank = make("Blank", None, DiskFrom::Overlay).unwrap();
    assert!(vdisk::grow(&blank, 200 * GIB).unwrap_err().to_string().contains("no GPT"));
    assert!(vdisk::virtual_size(&blank.disk()) == Some(1 << 20) && !vdisk::pending(&blank));
}

/// Two channels, two keys: what the previews' key signed is refused in Stable and the other way round, Stable takes no preview
/// even under its own key, each has its own folder, and the choice stands still while a set-up runs.
#[test]
fn a_channel_takes_only_what_its_own_key_signed() {
    use anthem_core::release::{self, channel::{self, Channel}};
    use ed25519_dalek::{Signer, SigningKey};
    let base64 = |b: &[u8]| -> String {
        let abc = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let bits = |c: &[u8]| c.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - c.len()));
        b.chunks(3).flat_map(|c| (0..4).map(move |i| if i > c.len() { '=' } else { abc[(bits(c) >> (18 - 6 * i) & 63) as usize] as char })).collect()
    };
    let w = Work::new("channel");
    assert_eq!((channel::chosen(), release::version().home()), (Channel::Stable, w.at.join("work/release")));
    // no key yet: the next version is offered as built here, and looking or choosing fetches and makes nothing
    std::env::remove_var("ANTHEM_PREVIEW_TEST_KEY");
    let d = channel::describe();
    assert_eq!((&d["chosen"], &d["channels"][0]["how"], &d["channels"][1]["how"], &d["channels"][1]["available"]), (&json!("stable"), &json!("release"), &json!("build"), &json!(true)), "{d}");
    assert!(d["channels"][1]["release"].is_null() && d["channels"][1]["note"].as_str().is_some_and(|n| n.contains("built on this host")), "{d}");
    let run = || {
        let said = std::cell::RefCell::new(String::new());
        let r = release::run(false, Some("get"), &|| panic!("no account is asked for"), &|v| said.borrow_mut().push_str(&v.to_string()), &|_| false, false);
        (said.into_inner(), format!("{:#}", r.unwrap_err()))
    };
    assert!(!w.at.join("work/experimental").exists());

    let (stable, preview) = (SigningKey::from_bytes(&[1; 32]), SigningKey::from_bytes(&[2; 32]));
    std::env::set_var("ANTHEM_RELEASE_TEST_KEY", base64(stable.verifying_key().as_bytes()));
    std::env::set_var("ANTHEM_PREVIEW_TEST_KEY", base64(preview.verifying_key().as_bytes()));
    // (the image itself is missing: a good signature gets as far as that)
    let release_of = |v: &str, by: &SigningKey| {
        let sums = format!("version: {v}\n{}  anathema-online-installer-{v}-x86_64.img.zst\n", "ab".repeat(32));
        w.file(&format!("{v}/SHA256SUMS.sig"), &base64(&by.sign(sums.as_bytes()).to_bytes()));
        let at = w.file(&format!("{v}/SHA256SUMS"), &sums).parent().unwrap().to_path_buf();
        std::env::set_var("ANTHEM_RELEASE_FROM", &at);
        std::env::set_var("ANTHEM_PREVIEW_FROM", &at);
    };
    let foreign = "signature is not Anathema's";
    release_of("0.2.0", &preview);
    assert!(run().1.contains(foreign), "{:?}", run());
    channel::choose(Channel::Experimental).unwrap();
    assert_eq!((release::version().build.as_str(), release::version().home()), ("experimental", w.at.join("work/experimental")));
    assert!(run().0.contains("Anathema 0.2.0: signature verified"), "{:?}", run());
    release_of("0.2.0-preview.1", &preview);
    assert!(run().0.contains("0.2.0-preview.1: signature verified"), "{:?}", run());
    release_of("0.2.0", &stable);
    assert!(run().1.contains(foreign), "{:?}", run());
    channel::choose(Channel::Stable).unwrap();
    assert!(run().0.contains("signature verified"), "{:?}", run());
    release_of("0.2.0-preview.1", &stable);
    assert!(run().1.contains("is a preview, and the Stable channel doesn't take one"), "{:?}", run());
    // the list of withdrawn releases: none, none that can be checked is nothing set up; one naming the version refuses it
    release_of("0.2.0", &stable);
    assert!(run().1.contains("could not check"), "{:?}", run());
    let listed = |serial: u32, system: &str| {
        let t = format!(r#"{{"format":1,"kind":"revoked","serial":{serial},"revoked":{{"system":[{system}],"app":[],"drivers":[]}}}}"#);
        w.file("0.2.0/revoked.json", &t);
        w.file("0.2.0/revoked.json.sig", &base64(&stable.sign(t.as_bytes()).to_bytes()));
    };
    listed(1, "");
    let why = run().1;
    assert!(!why.contains("could not check") && !why.contains("withdrew"), "{why}");
    listed(2, r#""0.2.0""#);
    assert!(run().1.contains("Anathema withdrew version 0.2.0"), "{:?}", run());
    listed(1, "");
    assert!(run().1.contains("older than"), "{:?}", run());
    for v in ["ANTHEM_RELEASE_TEST_KEY", "ANTHEM_RELEASE_FROM", "ANTHEM_PREVIEW_FROM"] {
        std::env::remove_var(v);
    }

    // both set up: the chosen one is meant where none is named, a machine keeps its own, and nothing moves during a run
    for (c, v) in [("release", "0.1.5"), ("experimental", "0.2.0-preview.1")] {
        w.file(&format!("work/{c}/system/disk.img"), c);
        w.file(&format!("work/{c}/system/state.json"), &format!(r#"{{"macos": "26C62", "version": "{v}", "virtio": {}}}"#, c == "experimental"));
    }
    assert_eq!((versions::default().build.as_str(), versions::default().label().as_str()), ("release", "macOS 27.3 (26C62), Anathema 0.1.5"));
    channel::choose(Channel::Experimental).unwrap();
    assert_eq!(release::from_anathema(), release::FROM_ANATHEMA);
    std::env::remove_var("ANTHEM_PREVIEW_TEST_KEY");
    // (no preview that can be checked: nothing is said to be downloaded that is built here)
    assert_eq!(release::from_anathema(), release::BUILT_HERE);
    assert_eq!(versions::default().label(), "macOS 27.3 (26C62), Anathema 0.2.0-preview.1 (Experimental)");
    assert_eq!(versions::list().iter().filter(|v| release::is(&v.build)).count(), 2);
    let d = channel::describe();
    assert_eq!((&d["channels"][0]["installed"], &d["channels"][1]["release"]), (&json!(true), &json!("0.2.0-preview.1")));
    // (one built here is told by its own version, not by that of the installer it was put together with)
    w.file("work/experimental/system/state.json", r#"{"macos": "26C62", "version": "0.1.5", "made_with": "0.1.5+e58b6b412ff", "built_version": "0.2.0", "virtio": true}"#);
    assert_eq!(channel::describe()["channels"][1]["release"], "0.2.0");
    assert_eq!(versions::default().label(), "macOS 27.3 (26C62), Anathema 0.2.0 built from e58b6b412 (Experimental)");
    let lock = setup::hold(&release::version()).unwrap().unwrap();
    assert!(channel::choose(Channel::Stable).unwrap_err().to_string().contains("is running"));
    drop(lock);
    // (the disk of the channel that is not chosen: the machine gets that one's settings)
    let c = Create { name: "Kept".into(), disk: w.at.join("work/release/system/disk.img"), stick: PathBuf::new(), disk_from: DiskFrom::Overlay, kind: String::new(), disk_size: None, settings: json!({}) };
    let Ok(m) = Machine::create(&c, &|_| {}) else { return eprintln!("no qemu-img: not tried") };
    assert_eq!((m.channel(), &m.meta["settings"]["disk_bus"]), (Some("stable"), &json!("nvme")));
    let m = Machine::create(&Create { name: "New".into(), disk: w.at.join("work/experimental/system/disk.img"), ..c }, &|_| {}).unwrap();
    assert_eq!((m.channel(), &m.meta["settings"]["disk_bus"]), (Some("experimental"), &Value::Null));
}
