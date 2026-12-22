//! Two versions of macOS side by side, and a work folder from before there was a choice. In a program of
//! its own, with one test at a time: the work folder is named by the environment. Every file is made up.

use anthem_core::machine::{Create, DiskFrom, Machine};
use anthem_core::setup::{self, Licence};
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
        // the list of work folders that gave out ports (ports.rs): this test's own, not this computer's
        std::env::set_var("ANTHEM_STATE", at.join("state"));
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
    // (nothing there yet: one that is tested, and whose Anathema can do all of set-up)
    let v = versions::default().known.unwrap();
    assert!(v.tested && v.unfinished.is_empty(), "{v:?}");
    w.old();
    let before = tree(&w.at);
    let first = Version::of(versions::FIRST);
    assert_eq!(versions::default(), first);
    let p = setup::plan(&first);
    assert_eq!((&p["ready"], p["system"].as_str()), (&json!(true), w.at.join("work/system").to_str()), "{p}");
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
    let p = setup::plan(&last);
    assert_eq!((&p["ready"], &p["next"]), (&json!(false), &json!("engine")), "{p}");
    assert_eq!(p["system"], json!(w.at.join("work/macos/26C62/system")));
    assert!(p["steps"].to_string().contains("Kernel Debug Kit 26C60"), "{p}");
    for s in p["steps"].as_array().unwrap() {
        assert!(!["title", "about", "licence"].iter().any(|k| s[k].as_str().is_some_and(|t| t.contains('{'))), "{s}");
    }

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
    assert_eq!(setup::plan(&last)["steps"].as_array().unwrap().iter().filter(|s| s["state"] == "done").count(), 2, "engine, sdk");
    w.file("kits/k_26C60/kdk_files/System/Library/Kernels/kernel", "kernel");
    engine::set(&json!({"kdk": w.at.join("kits"), "macos": "26C62"})).unwrap();
    assert!(!engine::describe(&last)["missing"].to_string().contains("Kernel Debug Kit"));
    assert!(engine::set(&json!({"kdk": w.at.join("kits")})).is_err(), "the usual version is the beta still");

    // the programs of one checkout are not another's: naming another for the same build asks for them anew
    for p in ["release/anathema-media", "release/anathema-kextld", "aot/release/m27aot"] {
        w.file(&format!("work/macos/26C62/engine/target/{p}"), "");
    }
    w.file("work/macos/26C62/engine/target/anthem-checkout", &format!("{}\n", checkout.display()));
    let programs = || setup::plan(&last)["steps"][1]["state"].clone();
    assert_eq!(programs(), "done");
    engine::set(&json!({"checkout": w.checkout("final-too", Some(FINAL))})).unwrap();
    assert_eq!(programs(), "todo");
    engine::set(&json!({ "checkout": checkout })).unwrap();
    assert_eq!(programs(), "done");

    // an Anathema that cannot do it all says so before a step is run or a licence is asked for
    let ask = |_: &Licence| -> bool { panic!("nothing is to be asked") };
    let e = setup::run_steps(&last, true, None, None, "desktop", &|_| {}, &ask, false).unwrap_err();
    assert!(format!("{e:#}").contains("92-vm-images.sh") && format!("{e:#}").contains("adbd"), "{e:#}");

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
    assert_eq!(setup::plan(&first)["ready"], true);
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
            Create { name: name.into(), disk, stick: stick.clone(), disk_from: DiskFrom::Copy, kind: String::new(), settings: json!({}) };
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
fn files_brought_along_are_checked() {
    let w = Work::new("own");
    let last = Version::of("26C62");
    let small = w.file("small.dmg", "x");
    assert!(setup::use_own(&last, &json!({"installer": small})).is_err());
    assert!(setup::use_own(&last, &json!({"kdk": small})).is_err());
    let sized = |name: &str, bytes: u64| {
        let f = std::fs::File::create(w.at.join(name)).unwrap();
        f.set_len(bytes).unwrap();
        w.at.join(name)
    };
    let size = |b: &str| versions::KNOWN.iter().find(|k| k.build == b).unwrap().installer_bytes;
    let e = setup::use_own(&last, &json!({"installer": sized("beta.dmg", size("26C5056a"))})).unwrap_err();
    assert!(e.to_string().contains("of macOS 27.3 beta (26C5056a), not of macOS 27.3 (26C62)"), "{e}");
    setup::use_own(&last, &json!({"installer": sized("final.dmg", size("26C62"))})).unwrap();
    let state = |v: &Version| setup::plan(v)["steps"].as_array().unwrap().iter().find(|s| s["id"] == "installer").unwrap()["state"].clone();
    assert_eq!((state(&last), state(&Version::of(versions::FIRST))), (json!("done"), json!("todo")));
}
