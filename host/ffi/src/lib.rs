//! C interface to anthem-core for the Qt front end: see include/anthem.h.
//!
//! Every function that returns text returns JSON, {"ok": true, ...} or {"ok": false, "error": "..."},
//! to be given back to `anthem_string_free`. The calls block: the window runs them on worker threads.
//! What changes by itself (the screen) is asked for by a generation counter and copied when it moved.

use anthem_core::machine::{Create, DiskFrom, Machine, Tie};
use anthem_core::{laptop, paths, rfb, settings};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

mod files;
mod term;

use anthem_core::versions::{self, Version};

fn out(v: Value) -> *mut c_char {
    CString::new(v.to_string().replace('\0', "")).unwrap_or_default().into_raw()
}

fn answer(r: anyhow::Result<Value>) -> *mut c_char {
    out(match r {
        Ok(mut v) => {
            if !v.is_object() {
                v = json!({ "value": v });
            }
            v["ok"] = json!(true);
            v
        }
        Err(e) => json!({"ok": false, "error": format!("{e:#}")}),
    })
}

/// Runs the work; a panic in it becomes an error instead of taking the window down.
fn guarded(f: impl FnOnce() -> anyhow::Result<Value> + std::panic::UnwindSafe) -> *mut c_char {
    answer(std::panic::catch_unwind(f).unwrap_or_else(|_| Err(anyhow::anyhow!("internal error (a bug in Anthem)"))))
}

unsafe fn text(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        CStr::from_ptr(p).to_string_lossy().to_string()
    }
}

/// The version a call is about: a build's number, or NULL or "" for the usual one.
fn version(word: &str) -> anyhow::Result<Version> {
    Version::named_or_default(Some(word))
}

fn parsed(text: &str) -> anyhow::Result<Value> {
    Ok(if text.trim().is_empty() { json!({}) } else { serde_json::from_str(text)? })
}

/// # Safety
///
/// `s` is NULL or a string returned by this library that has not been freed before.
#[no_mangle]
pub unsafe extern "C" fn anthem_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(CString::from_raw(s));
    }
}

/// {"version", "work", "qemu": {"program", "own"} | {"error"}, "firmware": bool}
#[no_mangle]
pub extern "C" fn anthem_about_json() -> *mut c_char {
    guarded(|| {
        let qemu = match paths::qemu() {
            Ok((p, own)) => json!({"program": p, "own": own}),
            Err(e) => json!({"error": format!("{e:#}")}),
        };
        Ok(json!({"version": anthem_core::VERSION, "work": paths::work(), "qemu": qemu, "firmware": paths::firmware().is_some()}))
    })
}

/// {"machines": [{"id", "name", "kind", "state", "created", "started"}]}
#[no_mangle]
pub extern "C" fn anthem_machines_json() -> *mut c_char {
    guarded(|| Ok(json!({"machines": Machine::list().iter().map(Machine::summary).collect::<Vec<_>>()})))
}

/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_status_json(id: *const c_char) -> *mut c_char {
    let id = text(id);
    guarded(move || Ok(Machine::open(&id)?.status()))
}

/// The settings there are, {"settings": [...]} (settings.rs `describe`); with an id, each with
/// that machine's value.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_settings_json(id: *const c_char) -> *mut c_char {
    let id = text(id);
    guarded(move || {
        let m = if id.is_empty() { None } else { Some(Machine::open(&id)?) };
        Ok(json!({"settings": settings::describe(m.as_ref().map(|m| m.settings()))}))
    })
}

/// changes_json: {"key": value, ...}; "name" renames. {"note"} when the user should know something.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_set_settings_json(id: *const c_char, changes_json: *const c_char) -> *mut c_char {
    let (id, changes) = (text(id), text(changes_json));
    guarded(move || {
        let note = Machine::open(&id)?.set_settings(&parsed(&changes)?)?;
        Ok(json!({ "note": note }))
    })
}

/// One line of what a long call is doing, on the thread that made the call.
#[allow(non_camel_case_types)]
pub type anthem_line_cb = Option<unsafe extern "C" fn(line: *const c_char, user: *mut c_void)>;

/// options_json: {"name", "disk", "stick", "disk_from": "overlay"|"copy"|"link", "kind", "settings": {...}}.
/// {"id", "name"} of the machine made.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs;
/// `line` is NULL or a function that may be called with `user` until the call returns.
#[no_mangle]
pub unsafe extern "C" fn anthem_create_json(options_json: *const c_char, line: anthem_line_cb, user: *mut c_void) -> *mut c_char {
    let options = text(options_json);
    let user = user as usize;
    guarded(move || {
        let o = parsed(&options)?;
        let word = |k: &str| o[k].as_str().unwrap_or("").to_string();
        let disk_from = match o["disk_from"].as_str().unwrap_or("overlay") {
            "overlay" => DiskFrom::Overlay,
            "copy" => DiskFrom::Copy,
            "link" => DiskFrom::Link,
            other => anyhow::bail!("disk_from: overlay, copy or link, not \"{other}\""),
        };
        let c = Create {
            name: word("name"),
            disk: PathBuf::from(word("disk")),
            stick: PathBuf::from(word("stick")),
            disk_from,
            kind: word("kind"),
            settings: if o["settings"].is_object() { o["settings"].clone() } else { json!({}) },
        };
        let say = |l: &str| {
            if let (Some(f), Ok(l)) = (line, CString::new(l)) {
                unsafe { f(l.as_ptr(), user as *mut c_void) };
            }
        };
        let m = Machine::create(&c, &say)?;
        Ok(json!({"id": m.id, "name": m.name()}))
    })
}

static TIE_STARTS: AtomicBool = AtomicBool::new(false);
static TIES: Mutex<Option<HashMap<String, Tie>>> = Mutex::new(None);

/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_start_json(id: *const c_char) -> *mut c_char {
    let id = text(id);
    guarded(move || {
        // tied to this program only where its user asked for it (anthem_tie_starts): a crash or kill
        // of it then switches the machine off (anthem_keep_running unties); else it runs on by itself
        let mut m = Machine::open(&id)?;
        let note = if TIE_STARTS.load(Ordering::SeqCst) {
            let (note, tie) = m.start_tied()?;
            if let Some(tie) = tie {
                TIES.lock().unwrap().get_or_insert_with(HashMap::new).insert(m.id.clone(), tie);
            }
            note
        } else {
            m.start()?
        };
        Ok(json!({ "note": note }))
    })
}

/// Every machine this program started tied goes on running whatever becomes of this program.
#[no_mangle]
pub extern "C" fn anthem_keep_running() {
    for (_, tie) in TIES.lock().unwrap().take().unwrap_or_default() {
        tie.keep();
    }
}

/// Whether machines started from now on are tied to this program (on: its user asked that they
/// be switched off when it quits). Off unties the ones tied so far.
#[no_mangle]
pub extern "C" fn anthem_tie_starts(on: c_int) {
    TIE_STARTS.store(on != 0, Ordering::SeqCst);
    if on == 0 {
        anthem_keep_running();
    }
}

/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_stop_json(id: *const c_char) -> *mut c_char {
    let id = text(id);
    guarded(move || {
        let m = Machine::open(&id)?;
        if m.suspended() && !m.running() {
            anyhow::bail!("it is suspended: resume it, or throw its saved state away (anthem_discard_json)");
        }
        m.stop().map(|_| json!({}))
    })
}

/// Saves the running machine's whole state to its folder and ends its QEMU (suspend.rs); anthem_start_json resumes
/// it. {"said": [lines]}; an error leaves it running as it was.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_suspend_json(id: *const c_char) -> *mut c_char {
    let id = text(id);
    guarded(move || {
        let m = Machine::open(&id)?;
        let mut said = Vec::new();
        anthem_core::suspend::suspend(&m, &mut |s| said.push(s.to_string()))?;
        Ok(json!({ "said": said }))
    })
}

/// A suspended machine's saved state thrown away: it is off.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_discard_json(id: *const c_char) -> *mut c_char {
    let id = text(id);
    guarded(move || anthem_core::suspend::discard(&Machine::open(&id)?).map(|_| json!({})))
}

/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_pause_json(id: *const c_char, on: c_int) -> *mut c_char {
    let id = text(id);
    guarded(move || Machine::open(&id)?.pause(on != 0).map(|_| json!({})))
}

/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_delete_json(id: *const c_char) -> *mut c_char {
    let id = text(id);
    guarded(move || Machine::open(&id)?.delete().map(|_| json!({})))
}

/// The end of a log ("serial", "qemu", "launch"), at most `bytes` of it: {"text"}.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_log_json(id: *const c_char, which: *const c_char, bytes: u64) -> *mut c_char {
    let (id, which) = (text(id), text(which));
    guarded(move || Ok(json!({"text": Machine::open(&id)?.log(&which, bytes)?})))
}

/// One command of QEMU's machine protocol to a running machine: {"value": its answer}.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_qmp_json(id: *const c_char, command: *const c_char, args_json: *const c_char) -> *mut c_char {
    let (id, command, args) = (text(id), text(command), text(args_json));
    guarded(move || {
        let args = if args.trim().is_empty() { Value::Null } else { serde_json::from_str(&args)? };
        Ok(json!({"value": Machine::open(&id)?.qmp(&command, args)?}))
    })
}

/// A laptop's state (laptop.rs), {"laptop": {...}}, or null for a machine without laptop mode: as it was last
/// written down, which is cheap to ask often.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_laptop_json(id: *const c_char) -> *mut c_char {
    let id = text(id);
    guarded(move || Ok(json!({"laptop": laptop::seen(&Machine::open(&id)?)})))
}

/// changes_json: {"charge": 42, "ac": "off", "battery": "in", "lid": "closed", "brightness": 70, "auto": "on",
/// "speed": 10, "press": "sleep"}, any of them. {"laptop": the state after it}.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_laptop_set_json(id: *const c_char, changes_json: *const c_char) -> *mut c_char {
    let (id, changes) = (text(id), text(changes_json));
    guarded(move || Ok(json!({"laptop": laptop::set(&Machine::open(&id)?, &parsed(&changes)?)?})))
}

/// Fingers on the touchpad at one moment: [{"slot": 0, "what": "begin"|"move"|"end", "x": 0.5, "y": 0.5}].
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_laptop_touch_json(id: *const c_char, fingers_json: *const c_char) -> *mut c_char {
    let (id, fingers) = (text(id), text(fingers_json));
    guarded(move || laptop::touch(&Machine::open(&id)?, &parsed(&fingers)?).map(|_| json!({})))
}

// ---- the screen

#[allow(non_camel_case_types)]
pub struct anthem_screen(rfb::Screen);

/// The machine's display number `display` (0: the first), watched from now on; while the machine
/// is off it keeps trying.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_open(id: *const c_char, display: c_int) -> *mut anthem_screen {
    let id = text(id);
    let name = if display <= 0 { "vnc".to_string() } else { format!("vnc-{display}") };
    Box::into_raw(Box::new(anthem_screen(rfb::Screen::open(move || Machine::open(&id).ok()?.endpoints().find(&name)))))
}

/// # Safety
///
/// `s` is NULL or a handle from `anthem_screen_open` that has not been closed before; it must not
/// be used after this call.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_close(s: *mut anthem_screen) {
    if !s.is_null() {
        let s = Box::from_raw(s);
        s.0.close();
    }
}

/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_generation(s: *const anthem_screen) -> u64 {
    (*s).0.generation()
}

/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_connected(s: *const anthem_screen) -> c_int {
    (*s).0.connected() as c_int
}

/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed. `width` and `height` point
/// to writable ints.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_size(s: *const anthem_screen, width: *mut c_int, height: *mut c_int) {
    let (w, h) = (*s).0.size();
    *width = w as c_int;
    *height = h as c_int;
}

/// The picture, 4 bytes a pixel (blue, green, red, nothing); 0 when `cap` is too small.
///
/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed. `to` points to `cap`
/// writable bytes.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_copy(s: *const anthem_screen, to: *mut u8, cap: u64) -> c_int {
    (*s).0.copy(std::slice::from_raw_parts_mut(to, cap as usize)) as c_int
}

/// The pointer at x, y in the picture's pixels; buttons: 1 left, 2 middle, 4 right, added.
///
/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_pointer(s: *const anthem_screen, x: c_int, y: c_int, buttons: c_int) {
    (*s).0.pointer(x, y, buttons as u8);
}

/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_wheel(s: *const anthem_screen, x: c_int, y: c_int, steps: c_int) {
    (*s).0.wheel(x, y, steps);
}

/// A key pressed (down != 0) or let go. evdev: the key's number as Linux names keys (Qt's
/// nativeScanCode less 8 on X11 and Wayland); keysym: the X11 symbol it makes (Qt's
/// nativeVirtualKey), used only where the server takes no scancodes. 1: sent.
///
/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_key(s: *const anthem_screen, evdev: c_int, keysym: c_int, down: c_int) -> c_int {
    (*s).0.key(evdev.max(0) as u32, keysym.max(0) as u32, down != 0) as c_int
}

// ---- this computer, the engine, set-up

/// {"checks": [{"id", "what", "level": "ok"|"info"|"warn"|"stop", "says", "detail"}], "exit"}
#[no_mangle]
pub extern "C" fn anthem_doctor_json() -> *mut c_char {
    guarded(|| Ok(anthem_core::doctor::run()))
}

/// The versions of macOS there are (versions.rs `describe`): {"versions": [{"build", "name", "label", "about", "tested",
/// "state", "released", "begun", "ready", "systems", "running", "default"}]}. In the calls below `macos` is a
/// build's number ("26C62"), or NULL or "" for the one with "default".
#[no_mangle]
pub extern "C" fn anthem_versions_json() -> *mut c_char {
    guarded(|| Ok(json!({"versions": versions::describe()})))
}

/// A version's engine as `anthem engine --json` has it: {"set", "macos", "checkout", "kdk", "sdk", "commit", "can", "missing"}.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_engine_json(macos: *const c_char) -> *mut c_char {
    let macos = text(macos);
    guarded(move || Ok(anthem_core::engine::describe(&version(&macos)?)))
}

/// changes_json: {"macos": BUILD, "checkout": FOLDER, "work": FOLDER, "kdk": FOLDER, "sdk": FOLDER}, any of them. The
/// engine after it: of the version named, else of the one the checkout is for.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_engine_set_json(changes_json: *const c_char) -> *mut c_char {
    let changes = text(changes_json);
    guarded(move || {
        let v = anthem_core::engine::set(&parsed(&changes)?)?;
        Ok(anthem_core::engine::describe(&v))
    })
}

/// A version's set-up, its steps and how far they are (setup.rs `plan`): {"macos", "versions", "system", "free_gb", "needs_gb", "steps": [{"id",
/// "title", "about", "state": "done"|"todo", "minutes", "licence"}], "next", "minutes_left", "ready", "running", "running_macos", "systems"}.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_setup_plan_json(macos: *const c_char) -> *mut c_char {
    let macos = text(macos);
    guarded(move || Ok(anthem_core::setup::plan(&version(&macos)?)))
}

/// what_json: {"installer": FILE} - Apple's installer image the user has already -, {"kdk": FILE} - the Kernel
/// Debug Kit's. The plan after it.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_setup_use_json(macos: *const c_char, what_json: *const c_char) -> *mut c_char {
    let (macos, what) = (text(macos), text(what_json));
    guarded(move || {
        let v = version(&macos)?;
        anthem_core::setup::use_own(&v, &parsed(&what)?)?;
        Ok(anthem_core::setup::plan(&v))
    })
}

/// Starts set-up as a job of its own, which goes on when this program ends: the steps not done yet, or
/// `only` (a step's id) alone. kinds: "desktop", "headless" or "both". Follow it with anthem_setup_events_json.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_setup_start_json(macos: *const c_char, kinds: *const c_char, only: *const c_char) -> *mut c_char {
    let (macos, kinds, only) = (text(macos), text(kinds), text(only));
    guarded(move || {
        let kinds = if kinds.is_empty() { "desktop" } else { kinds.as_str() };
        anthem_core::setup::start_job(&version(&macos)?, kinds, Some(only.as_str()).filter(|o| !o.is_empty()))?;
        Ok(json!({}))
    })
}

/// Ends the version's running job with the step it is at.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_setup_stop_json(macos: *const c_char) -> *mut c_char {
    let macos = text(macos);
    guarded(move || anthem_core::setup::stop_job(&version(&macos)?).map(|_| json!({})))
}

/// The job's events from line `from` on: {"events": [...], "next", "running"}. An event is one of
///   {"kind":"step","id","title","state":"start"|"done"|"failed"|"skipped","n","of"[,"about","minutes","error","log","seconds"]}
///   {"kind":"line","id","text"}  {"kind":"status","id","text"} (a passing line: a download's progress)
///   {"kind":"progress","id","done","total","what"}
///   {"kind":"licence","id","what","file","sha256"} (the job waits for anthem_setup_answer_json)
///   {"kind":"end","ok","error"}
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_setup_events_json(macos: *const c_char, from: u64) -> *mut c_char {
    let macos = text(macos);
    guarded(move || Ok(anthem_core::setup::events(&version(&macos)?, from as usize)))
}

/// The user's answer to the licence the job asks about: agree != 0 only when the user has read the text
/// (the event's file) and typed the agreement themselves.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_setup_answer_json(macos: *const c_char, sha256: *const c_char, agree: c_int) -> *mut c_char {
    let (macos, sha) = (text(macos), text(sha256));
    guarded(move || anthem_core::setup::answer(&version(&macos)?, &sha, agree != 0).map(|_| json!({})))
}
