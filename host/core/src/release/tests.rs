use super::channel::Channel::{Experimental, Stable};
use super::*;

const SUMS: &[u8] = include_bytes!("SHA256SUMS-0.1.3");
const SIG: &[u8] = include_bytes!("SHA256SUMS-0.1.3.sig");

fn image(v: &str) -> String {
    format!("anathema-online-installer-{v}-x86_64.img.zst")
}

/// The published 0.1.3: its signature is good, and one changed byte, another key or a cut signature is refused.
#[test]
fn a_release_is_what_its_signature_says() {
    let key = &Stable.key().unwrap();
    let (version, digest) = verified(SUMS, SIG, key, &image).unwrap();
    assert_eq!((version.as_str(), digest.len()), ("0.1.3", 64));
    assert!(verified(SUMS, SIG, key, &|_| "no-such-file".into()).is_err());
    let mut changed = SUMS.to_vec();
    *changed.last_mut().unwrap() ^= 1;
    let why = verified(&changed, SIG, key, &image).unwrap_err().to_string();
    assert!(why.contains("not Anathema's"), "{why}");
    assert!(verified(SUMS, SIG, "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=", &image).is_err());
    assert!(verified(SUMS, &SIG[..SIG.len() / 2], key, &image).is_err());
}

#[test]
fn the_newest_release_that_is_one() {
    let all = json!([
        {"tag_name": "installer-v0.1.9"}, {"tag_name": "installer-v0.1.10"}, {"tag_name": "v9.0.0"},
        {"tag_name": "installer-v0.2.0", "draft": true}, {"tag_name": "installer-v0.3.0", "prerelease": true}, {"tag_name": "installer-v1.0.0-rc1"},
    ]);
    assert_eq!(Stable.newest(&all).as_deref(), Some("0.1.10"));
    assert_eq!((Stable.newest(&json!([])), Experimental.newest(&json!([]))), (None, None));
}

/// Previews are counted as numbers, come before the release they are previews of, and are nothing to Stable, whether GitHub
/// calls them previews or not. A draft is taken by neither.
#[test]
fn previews_are_for_the_experimental_channel() {
    let release = |v: &str, preview: bool| json!({"tag_name": format!("installer-v{v}"), "prerelease": preview});
    let mut all = vec![release("0.1.5", false), release("0.2.0-preview.9", true), release("0.2.0-preview.10", false), release("0.2.0-rc1", true)];
    let newest = |all: &[Value]| (Stable.newest(&json!(all)), Experimental.newest(&json!(all)));
    assert_eq!(newest(&all), (Some("0.1.5".into()), Some("0.2.0-preview.10".into())));
    all.push(json!({"tag_name": "installer-v0.3.0", "draft": true, "prerelease": true}));
    all.push(release("0.2.0", true));
    assert_eq!(newest(&all), (Some("0.1.5".into()), Some("0.2.0".into())));
    for no in ["0.2", "0.2.0-preview.", "0.2.0-preview.x", "0.2.0-preview.1/..", "0.2.0.1", "0.2.99999", "../0.2.0", ""] {
        assert_eq!((Stable.order(no), Experimental.order(no)), (None, None), "{no}");
    }
}

fn entry(name: &str, mode: u32, data: &[u8]) -> Vec<u8> {
    let mut e = format!("070701{:08x}{mode:08x}{0:08x}{0:08x}{1:08x}{0:08x}{2:08x}{0:08x}{0:08x}{0:08x}{0:08x}{3:08x}{0:08x}", 0, 1, data.len(), name.len() + 1).into_bytes();
    e.extend(name.bytes().chain([0]));
    e.resize(e.len().next_multiple_of(4), 0);
    e.extend(data);
    e.resize(e.len().next_multiple_of(4), 0);
    e
}

fn folder(what: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("anthem-release-{what}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The engine is in the second of two archives, as in the released image; nothing outside its folder is taken, and a
/// name that leads out of the folder is refused.
#[test]
fn the_engine_out_of_the_archives() {
    let end = || entry("TRAILER!!!", 0, b"");
    let two = [entry("init", 0o100755, b"no"), end(), vec![0; 512], entry("opt/anathema/assets", 0o040755, b""), entry("opt/anathema/assets/m27aot", 0o100755, b"12345"), entry("opt/anathema/x", 0o100644, b""), end()].concat();
    let d = folder("two");
    assert_eq!(unpack(&two[..], &d).unwrap(), 2);
    assert_eq!(std::fs::read(d.join("assets/m27aot")).unwrap(), b"12345");
    assert_eq!(std::fs::metadata(d.join("assets/m27aot")).unwrap().permissions().mode() & 0o777, 0o755);
    assert!(!d.join("init").exists());
    std::fs::remove_dir_all(&d).unwrap();

    let d = folder("bad");
    assert!(unpack(&two[..two.len() - 140 - 5][..], &d).is_err() || !d.join("x").exists());
    assert!(unpack(&entry("opt/anathema/../../out", 0o100644, b"x")[..], &d).is_err());
    assert!(!d.join("../../out").exists());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn accounts_that_can_be_made() {
    let a = |user: &str, password: &str| Account { user: user.into(), password: password.into(), ..Default::default() }.check().is_ok();
    assert!(a("ann", "x") && a("a.b-c_1", "x"));
    assert!(!a("", "x") && !a("Ann", "x") && !a("1ann", "x") && !a("ann b", "x") && !a("ann", "") && !a("ann", "a\nb"));
}

/// The owner's rule: nobody may take Anathema's parts for Apple's software, in the wizard or in the terminal.
#[test]
fn the_texts_name_both_sources() {
    let p = plan();
    let (apple, own) = (p["from_apple"].as_str().unwrap(), p["from_anathema"].as_str().unwrap());
    assert!(apple.contains("always downloaded from Apple to this host") && apple.contains("licence") && apple.contains("never contains or distributes"));
    // (the one part of Apple's that comes from elsewhere is named wherever this text is shown)
    assert!(apple.contains("Kernel Debug Kit") && apple.contains("a copy on GitHub that is not Apple's") && apple.contains("fixed checksum"), "{apple}");
    assert!(own.contains("Anathema's own components (installer, translator, drivers, graphics)"));
    let wizard = include_str!("../../../../gui/wizard.h");
    assert!(wizard.contains(r#"plan["from_apple"]"#) && wizard.contains(r#"plan["from_anathema"]"#));
    let terminal = setup::plan_text(&p);
    assert!(terminal.contains(apple) && terminal.contains(own));
    for text in [wizard, &terminal, ABOUT, &p.to_string()] {
        let t = text.to_lowercase();
        assert!(!t.contains("released macos") && !t.contains("macos anathema has released"));
    }
}

/// The command line inside macOS is there only where it was asked for, and what it means is said beside the choice.
#[test]
fn the_helper_is_off_until_it_is_asked_for() {
    let account = |v: Value| Account::from_json(&v).unwrap();
    assert!(!account(json!({"user": "a", "password": "b"})).helper);
    assert!(!account(json!({"user": "a", "password": "b", "helper": "yes"})).helper);
    assert!(account(json!({"user": "a", "password": "b", "helper": true})).helper);
    assert_eq!(machine_settings(true)["adb"], "off");
    assert!(HELPER_ABOUT.contains("without its password") && HELPER_ABOUT.contains("missing"));
    // nocry-adbd as guest/adbd/build.sh makes it: an x86-64 program that says nothing of where it was built
    assert_eq!(HELPER[..8], [0xcf, 0xfa, 0xed, 0xfe, 7, 0, 0, 1]);
    let text = String::from_utf8_lossy(HELPER);
    assert!(!text.contains("/home/") && !text.contains("/Users/"));
    let wizard = include_str!("../../../../gui/wizard.h");
    // building Anathema's parts here is there to be chosen; the released ones are what the window starts with
    assert!(wizard.contains("partsReleased->setChecked(true)"));
    assert!(wizard.contains(r#"plan["helper_about"]"#) && !wizard.contains("helper->setChecked(true)"));
}

/// What a user gets has no way round Apple's servers and Anathema's signature (run with --release).
#[test]
fn test_settings_are_for_tests() {
    // (a name of its own: the environment belongs to all tests of this program; PATH is always set)
    assert_eq!(test_setting("PATH").is_some(), cfg!(any(debug_assertions, anthem_test)));
    let me = include_str!("../release.rs");
    assert_eq!(me.matches("env::var").count(), 1, "every setting of tests goes through test_setting");
}

#[test]
fn a_system_says_whose_parts_it_has() {
    let released = json!({"macos": "26C62", "version": "0.1.3", "made_with": "0.1.3"});
    assert_eq!(label_of(&released, false), "macOS 27.3 (26C62), Anathema 0.1.3");
    let own = json!({"macos": "26C62", "version": "0.1.3", "made_with": "0.1.3+615a3daa2973"});
    assert_eq!(label_of(&own, true), "macOS 27.3 (26C62), Anathema 615a3daa2 built here");
    let own = json!({"macos": "26C62", "version": "0.1.3", "made_with": "0.1.3+615a3daa2973", "built_version": "0.2.0"});
    assert_eq!(label_of(&own, true), "macOS 27.3 (26C62), Anathema 0.2.0 built from 615a3daa2");
    // before the build is through, the release that gave the companion app is not what is being set up
    let begun = json!({"version": "0.1.5", "built_version": "0.2.0", "done": {"get": true}});
    assert_eq!(label_of(&begun, true), "macOS, Anathema 0.2.0");
    assert_eq!(label_of(&json!({"version": "0.1.5"}), true), "macOS 27");
    assert_eq!(label_of(&begun, false), "macOS, Anathema 0.1.5");
}

/// The window says "asks for a licence" of these steps: of none any more whose text was accepted.
#[test]
fn a_licence_is_asked_once_and_by_the_step_that_needs_it() {
    let (macos, sdk) = (Some("Apple's software licence for macOS"), Some("Apple's licence for the macOS SDK"));
    assert_eq!((licence_of("fetch", false, None), licence_of("fetch", true, None)), (macos, None));
    // built here: the parts ask for both, before the long build, and the download after them for none
    assert_eq!((licence_of("parts", false, Some(true)), licence_of("fetch", false, Some(true))), (macos, None));
    assert_eq!((licence_of("parts", true, Some(false)), licence_of("parts", true, Some(true))), (sdk, None));
    assert!(["get", "make", "disk"].iter().all(|s| licence_of(s, false, None).is_none()));
    // and the question carries the step that asks it, which the window waits on
    let me = include_str!("../release.rs");
    assert!(me.contains(r#"agree("parts", &l"#) && me.contains(r#"agree("fetch", &l"#) && me.contains(r#""kind": "licence", "id": id"#));
}

/// The virtual disk is written by the engine's command for USB sticks: a window names what is done here.
#[test]
fn no_stick_is_named_where_there_is_none() {
    assert_eq!(title("disk", "Writing the stick"), "Writing the disk image");
    assert_eq!(title("disk", "Reading the stick back"), "Verifying the disk image");
    assert_eq!(title("disk", "Checking the USB stick"), "Checking the disk image");
    assert_eq!(title("make", "Preparing the drivers"), "Preparing the drivers");
}

/// A download's own estimate goes with its line, so that the time left in all is never less.
#[test]
fn what_is_left_is_said_in_seconds_too() {
    let e = bytes("fetch", 0.7e9, 1.6e9, Some(200.0));
    assert_eq!((&e["text"], &e["left_s"]), (&json!("0.7 of 1.6 GB, about 4 min left"), &json!(200.0)));
    assert_eq!(bytes("fetch", 0.7e9, 1.6e9, None)["left_s"], Value::Null);
}

/// What Anthem looks for in an engine's program is there in the words the engine has it in.
#[test]
fn an_engine_that_can_is_told_to_make_no_second_copy() {
    let dir = folder("options");
    let engine = |more: &str| {
        let f = dir.join("anathema-core");
        std::fs::write(&f, format!("#!/bin/sh\necho 'write-stick [--pci LIST]'\n# {more}\n")).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        options(&dir).unwrap()
    };
    assert_eq!(engine(""), ["--pci"]);
    let has = engine("--image-from is entries or tree");
    assert_eq!(has, ["--pci", "--image-from"]);
    assert_eq!(no_second_copy(has.contains(&"--image-from")), ["--image-from", "entries"]);
    assert!(no_second_copy(false).is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A connection that goes silent ends the download in words, what came before it is passed on whole, and only a server's
/// answer (not a missing connection) makes a half download begin anew.
#[test]
fn a_silent_download_ends_and_keeps_what_is_here() {
    struct Silent(usize);
    impl Read for Silent {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            if self.0 == 0 {
                std::thread::sleep(std::time::Duration::from_secs(60));
            }
            let n = b.len().min(self.0).min(1000);
            b[..n].fill(7);
            self.0 -= n;
            Ok(n)
        }
    }
    let soon = std::time::Duration::from_millis(200);
    let mut got = Vec::new();
    let why = Live::new(Silent(1_000_500), soon).read_to_end(&mut got).unwrap_err();
    assert_eq!((got.len(), why.kind()), (1_000_500, std::io::ErrorKind::TimedOut));
    assert!(why.to_string().contains("What is here is kept"));
    let whole: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
    got.clear();
    Live::new(std::io::Cursor::new(whole.clone()), soon * 100).read_to_end(&mut got).unwrap();
    assert!(got == whole);

    let because = |e: ureq::Error| anyhow::Error::from(e).context("fetching");
    assert!(!answered(&because(ureq::Error::HostNotFound)) && !answered(&because(ureq::Error::ConnectionFailed)));
    assert!(answered(&because(ureq::Error::StatusCode(416))) && answered(&anyhow!("the download can't be continued")));
}

/// The engine shows Apple's licence each time, before the download too: a download that breaks off after the yes is said
/// as that, and doesn't end as "the licence could not be read". (Events as the engine of 0.1.4 sends them.)
#[test]
fn a_broken_download_is_not_taken_for_the_licence() {
    let shown = || Some(json!({"event": "license", "sha256": "00", "text": "..."}));
    let error = |code: &str| Some(json!({"event": "error", "code": code, "text": "why", "hint": "what to do"}));
    let words = |l, e| stopped(l, e).unwrap().unwrap_err().to_string();
    assert_eq!(stopped(shown(), error("license")).unwrap().unwrap(), shown());
    assert!(words(shown(), error("fetch")).contains("broke off"));
    assert_eq!(words(shown(), error("space")), "why (what to do)");
    assert_eq!(words(None, error("failed")), "why (what to do)");
    assert!(stopped(None, None).is_none());
}

/// gpu=auto is only for a system whose AnathemaFB takes a virtio-gpu, and its 3D, with no boot argument.
#[test]
fn a_graphics_driver_that_needs_a_boot_argument_is_not_counted() {
    let dir = std::env::temp_dir().join(format!("anthem-fb-{}", std::process::id()));
    let bin = dir.join("AnathemaFB.kext/Contents/MacOS");
    std::fs::create_dir_all(&bin).unwrap();
    let with = |t: &[u8]| {
        std::fs::write(bin.join("AnathemaFB"), t).unwrap();
        takes_virtio_gpu(&dir)
    };
    assert!(with(b"\xcf\xfa taken by default (no anfb boot-arg)\0 virtio: 3D on by default\0"));
    assert!(!with(b"\xcf\xfa taken by default (no anfb boot-arg)\0"), "2D alone");
    assert!(!with(b"\xcf\xfa start with anfb=1\0"));
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(!takes_virtio_gpu(&dir), "no driver at all");
}
