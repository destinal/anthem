//! C interface to anthem-core for the Qt front end: see include/anthem.h.
//!
//! Every function that returns text returns JSON, {"ok": true, ...} or {"ok": false, "error": "..."},
//! to be given back to `anthem_string_free`. The calls block: the window runs them on worker threads.
//! What changes by itself (the screen) is asked for by a generation counter and copied when it moved.

use anthem_core::machine::{Create, DiskFrom, Machine, Tie};
use anthem_core::hostdev::Host;
use anthem_core::{identity, laptop, passthrough, paths, rfb, settings};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

mod files;
mod term;

use anthem_core::versions;

fn out(v: Value) -> *mut c_char {
    CString::new(v.to_string().replace('\0', "")).unwrap_or_default().into_raw()
}

fn answer(r: anyhow::Result<Value>) -> *mut c_char {
    out(match r {
        Ok(mut v) => {
            if !v.is_object() {
                v = json!({ "value": v });
            }
            // (a device that is refused, or needs a warning accepted, says false itself)
            if v["ok"] != false {
                v["ok"] = json!(true);
            }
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
        Ok(json!({"settings": m.as_ref().map_or_else(|| settings::describe(None), |m| settings::describe_for(&m.meta["system"], m.settings()))}))
    })
}

/// The settings of a machine still to be made from `source`, a disk image or "installer", with the defaults it would get:
/// {"settings": [...], "defaults": {..}, "gpu_auto": {"card", "why"}, "gpu_std"} (release.rs `new_machine`).
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_new_settings_json(source: *const c_char) -> *mut c_char {
    let source = text(source);
    guarded(move || Ok(anthem_core::release::new_machine(&source)))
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

/// options_json: {"name", "disk", "stick" (empty: it starts from its disk), "disk_from": "overlay"|"copy"|"link"|"installer"
/// (a new, empty disk and Anathema's installer in a USB port), "kind", "disk_size": "200G" or left out (the image's own size;
/// never less), "settings": {...}}.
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
            "installer" => DiskFrom::Installer,
            other => anyhow::bail!("disk_from: overlay, copy, link or installer, not \"{other}\""),
        };
        let c = Create {
            name: word("name"),
            disk: PathBuf::from(word("disk")),
            stick: PathBuf::from(word("stick")),
            disk_from,
            kind: word("kind"),
            disk_size: Some(word("disk_size")).filter(|s| !s.is_empty()).map(|s| anthem_core::vdisk::parse(&s)).transpose()?,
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

// ---- the machine identity (identity.rs)

/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_identity_json(id: *const c_char) -> *mut c_char {
    let id = text(id);
    guarded(move || identity::info(&Machine::open(&id)?))
}

/// New random values, by the generator of Anathema 0.2.0. Nothing is written.
#[no_mangle]
pub extern "C" fn anthem_identity_random_json() -> *mut c_char {
    guarded(|| Ok(identity::random()?.json()))
}

/// `values`: {"model", "board_id", "serial", "mlb", "rom", "uuid"}, or NULL or "": the identity is taken out.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_identity_set_json(id: *const c_char, values_json: *const c_char) -> *mut c_char {
    let (id, values) = (text(id), text(values_json));
    guarded(move || {
        let mut m = Machine::open(&id)?;
        if values.is_empty() {
            identity::remove(&mut m)?;
            return Ok(json!({"fields": {}}));
        }
        identity::set(&mut m, &parsed(&values)?)
    })
}

// ---- the screen

/// A machine's display, by whichever way its QEMU shows it: the D-Bus display (screen=native: the picture as a
/// dma-buf, drawn by the window with the graphics card) or VNC (pixels). Both clients wait for their machine; each
/// one takes the display only when the machine's run offers its way (display-qmp.sock for D-Bus).
#[allow(non_camel_case_types)]
pub struct anthem_screen {
    vnc: rfb::Screen,
    #[cfg(unix)]
    native: anthem_core::dbusdisplay::Screen,
}

impl anthem_screen {
    #[cfg(unix)]
    fn native_up(&self) -> bool {
        self.native.connected()
    }
    #[cfg(not(unix))]
    fn native_up(&self) -> bool {
        false
    }
}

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
    let vid = id.clone();
    // (a machine on the D-Bus display has VNC sockets too, served by its run for other clients: not this window's)
    let vnc = rfb::Screen::open(move || {
        let e = Machine::open(&vid).ok()?.endpoints();
        if e.find("display-qmp").is_some() {
            return None;
        }
        e.find(&name)
    });
    #[cfg(unix)]
    let native = {
        let node = Machine::open(&id).ok().and_then(|m| anthem_core::dbusdisplay::render_node(&m));
        let s = anthem_core::dbusdisplay::Screen::open(
            move || Machine::open(&id).ok()?.endpoints().find("display-qmp"),
            display.max(0) as u32,
            true,
            node,
        );
        // (a window: the guest gets its previous buffer back once it drew this frame, or after a host frame)
        s.hold_answers(16);
        s
    };
    Box::into_raw(Box::new(anthem_screen {
        vnc,
        #[cfg(unix)]
        native,
    }))
}

/// # Safety
///
/// `s` is NULL or a handle from `anthem_screen_open` that has not been closed before; it must not
/// be used after this call.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_close(s: *mut anthem_screen) {
    if !s.is_null() {
        let s = Box::from_raw(s);
        s.vnc.close();
        #[cfg(unix)]
        s.native.close();
    }
}

/// Goes up with every change of the picture (by either way).
///
/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_generation(s: *const anthem_screen) -> u64 {
    #[cfg(unix)]
    return (*s).vnc.generation().wrapping_add((*s).native.generation());
    #[cfg(not(unix))]
    (*s).vnc.generation()
}

/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_connected(s: *const anthem_screen) -> c_int {
    ((*s).vnc.connected() || (*s).native_up()) as c_int
}

/// 1: the display is the D-Bus one, and its picture a dma-buf (anthem_screen_dmabuf); 0: pixels (anthem_screen_copy),
/// VNC's or the D-Bus display's without GL.
///
/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_native(s: *const anthem_screen) -> c_int {
    #[cfg(unix)]
    return ((*s).native_up() && (*s).native.dmabuf().1.is_some()) as c_int;
    #[cfg(not(unix))]
    0
}

/// The guest's own pointer picture (QEMU's D-Bus display, a guest that has a hardware cursor): returns its serial,
/// 0 when there is none (the guest draws its pointer into the picture, or VNC). Fills the size, hot spot and
/// whether the guest shows it, and copies the picture (width * height * 4 bytes: blue, green, red, alpha) into `to`
/// when `cap` is enough (`to` may be NULL to ask the size first).
///
/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed; the int pointers are writable; `to` is NULL
/// or has `cap` writable bytes.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn anthem_screen_cursor(
    s: *const anthem_screen,
    width: *mut c_int,
    height: *mut c_int,
    hot_x: *mut c_int,
    hot_y: *mut c_int,
    visible: *mut c_int,
    to: *mut u8,
    cap: u64,
) -> u64 {
    #[cfg(unix)]
    {
        if !(*s).native_up() {
            return 0;
        }
        let (serial, c, shown) = (*s).native.cursor();
        let Some(c) = c else { return 0 };
        *width = c.width as c_int;
        *height = c.height as c_int;
        *hot_x = c.hot_x;
        *hot_y = c.hot_y;
        *visible = shown as c_int;
        let need = c.width as usize * c.height as usize * 4;
        if !to.is_null() && cap as usize >= need {
            std::ptr::copy_nonoverlapping(c.data.as_ptr(), to, need);
        }
        serial
    }
    #[cfg(not(unix))]
    {
        let _ = (s, width, height, hot_x, hot_y, visible, to, cap);
        0
    }
}

/// The picture's dma-buf (one plane), as QEMU's D-Bus display gave it.
#[repr(C)]
pub struct anthem_dmabuf {
    /// a new descriptor for the caller (closed by it), or -1
    pub fd: c_int,
    /// the picture: this rectangle of the buffer
    pub width: u32,
    pub height: u32,
    pub x: u32,
    pub y: u32,
    /// the buffer: its first row's place in the dma-buf, its row length in bytes, its size in pixels
    pub offset: u32,
    pub stride: u32,
    pub backing_width: u32,
    pub backing_height: u32,
    /// DRM fourcc
    pub fourcc: u32,
    pub modifier: u64,
    /// 1: the first row is the top one; 0: upside down (GL's order)
    pub y0_top: c_int,
    /// goes up with every new buffer: a caller that has this serial's buffer imported keeps it
    pub serial: u64,
}

/// The dma-buf now. Returns 1 and fills `out` (with a new descriptor) when there is one whose serial differs from
/// `have`; 0 when there is none or it is the one with serial `have` (nothing is filled then).
///
/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed; `out` points to a writable anthem_dmabuf.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_dmabuf(s: *const anthem_screen, have: u64, out: *mut anthem_dmabuf) -> c_int {
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let (serial, d) = (*s).native.dmabuf();
        let Some(d) = d else { return 0 };
        if serial == have {
            return 0;
        }
        let fd = libc::dup(d.fd.as_raw_fd());
        if fd < 0 {
            return 0;
        }
        *out = anthem_dmabuf {
            fd,
            width: d.width,
            height: d.height,
            x: d.x,
            y: d.y,
            offset: d.offset,
            stride: d.stride,
            backing_width: d.backing_width,
            backing_height: d.backing_height,
            fourcc: d.fourcc,
            modifier: d.modifier,
            y0_top: d.y0_top as c_int,
            serial,
        };
        1
    }
    #[cfg(not(unix))]
    {
        let _ = (s, have, out);
        0
    }
}

/// `notify(context)` is called (from another thread) after every change of the D-Bus display's picture, so the
/// window can repaint at once instead of looking every so often. NULL: no more calls.
///
/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed; `notify` stays callable with `context` until
/// it is replaced or the screen closed.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_notify(s: *const anthem_screen, notify: Option<extern "C" fn(*mut c_void)>, context: *mut c_void) {
    #[cfg(unix)]
    {
        let ctx = context as usize;
        match notify {
            Some(f) => (*s).native.on_change(move || f(ctx as *mut c_void)),
            None => (*s).native.on_change(|| {}),
        }
    }
    #[cfg(not(unix))]
    let _ = (s, notify, context);
}

/// The window finished drawing through the generation sampled before reading the picture.
/// Updates that arrived while painting still need a draw of their own.
///
/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_drawn(s: *const anthem_screen, generation: u64) {
    #[cfg(unix)]
    // Undo the VNC contribution to anthem_screen_generation. A later VNC
    // change can only make this bound more conservative.
    (*s).native.drawn(generation.saturating_sub((*s).vnc.generation()));
    #[cfg(not(unix))]
    let _ = (s, generation);
}

/// Changes of the picture the D-Bus display made in the last second (its frame rate); 0 on VNC.
///
/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_rate(s: *const anthem_screen) -> c_int {
    #[cfg(unix)]
    return (*s).native.rate() as c_int;
    #[cfg(not(unix))]
    {
        let _ = s;
        0
    }
}

/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed. `width` and `height` point
/// to writable ints.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_size(s: *const anthem_screen, width: *mut c_int, height: *mut c_int) {
    #[cfg(unix)]
    let (w, h) = if (*s).native_up() { (*s).native.size() } else { (*s).vnc.size() };
    #[cfg(not(unix))]
    let (w, h) = (*s).vnc.size();
    *width = w as c_int;
    *height = h as c_int;
}

/// The picture, 4 bytes a pixel (blue, green, red, nothing); 0 when `cap` is too small, or the picture is a dma-buf.
///
/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed. `to` points to `cap`
/// writable bytes.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_copy(s: *const anthem_screen, to: *mut u8, cap: u64) -> c_int {
    let to = std::slice::from_raw_parts_mut(to, cap as usize);
    #[cfg(unix)]
    if (*s).native_up() {
        return (*s).native.copy(to) as c_int;
    }
    (*s).vnc.copy(to) as c_int
}

/// The pointer at x, y in the picture's pixels; buttons: 1 left, 2 middle, 4 right, added.
///
/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_pointer(s: *const anthem_screen, x: c_int, y: c_int, buttons: c_int) {
    #[cfg(unix)]
    if (*s).native_up() {
        return (*s).native.pointer(x, y, buttons as u8);
    }
    (*s).vnc.pointer(x, y, buttons as u8);
}

/// # Safety
///
/// `s` is a handle from `anthem_screen_open` that has not been closed.
#[no_mangle]
pub unsafe extern "C" fn anthem_screen_wheel(s: *const anthem_screen, x: c_int, y: c_int, steps: c_int) {
    #[cfg(unix)]
    if (*s).native_up() {
        return (*s).native.wheel(x, y, steps);
    }
    (*s).vnc.wheel(x, y, steps);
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
    #[cfg(unix)]
    if (*s).native_up() {
        return (*s).native.key(evdev.max(0) as u32, down != 0) as c_int;
    }
    (*s).vnc.key(evdev.max(0) as u32, keysym.max(0) as u32, down != 0) as c_int
}

// ---- this computer, the engine, set-up

/// {"checks": [{"id", "what", "level": "ok"|"info"|"warn"|"stop", "says", "detail"}], "exit"}
#[no_mangle]
pub extern "C" fn anthem_doctor_json() -> *mut c_char {
    guarded(|| Ok(anthem_core::doctor::run()))
}

/// The versions of macOS there are (versions.rs `describe`): {"versions": [{"build", "name", "label", "about", "tested",
/// "state", "released", "begun", "ready", "systems", "running", "default"}]}.
#[no_mangle]
pub extern "C" fn anthem_versions_json() -> *mut c_char {
    guarded(|| Ok(json!({"versions": versions::describe()})))
}

/// The set-up, its steps and how far they are (release.rs `plan`): {"macos", "versions", "system", "free_gb", "needs_gb", "steps": [{"id",
/// "title", "about", "state": "done"|"todo", "minutes", "licence"}], "next", "minutes_left", "ready", "running", "systems",
/// "left_behind": what to say of an earlier Anthem's unfinished set-up, or null}.
#[no_mangle]
pub extern "C" fn anthem_setup_plan_json() -> *mut c_char {
    guarded(|| Ok(anthem_core::release::plan()))
}

/// Starts the set-up as a job of its own, which goes on when this program ends: the steps not done yet. Follow it with
/// anthem_setup_events_json.
/// account_json: {"user", "full_name", "password", "autologin", "helper", "disk_size": "200G" or left out (the default; the plan's
/// "virtual_disk" has the bounds)}: the new system's account, not kept anywhere here;
/// empty or NULL: only the installer is fetched, for a machine to be installed by hand.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_setup_release_json(account_json: *const c_char) -> *mut c_char {
    let account = text(account_json);
    guarded(move || {
        let account = if account.is_empty() { None } else { Some(anthem_core::release::Account::from_json(&parsed(&account)?)?) };
        anthem_core::release::start_job(account.as_ref())?;
        Ok(json!({}))
    })
}

/// What a new machine on this host can have: {"vcpus": {"min", "max", "default", "warn_above"}, "ram_gb": the same,
/// "virtual_disk": {"min_gb", "default_gb", "max_gb", "free_gb", ..}, "host", "warnings": [sentences about `wanted`]}.
/// wanted_json: {"cpus": 8, "memory": "16G", "disk_size": "200G"}, each may be left out; NULL or "": the defaults.
///
/// # Safety
///
/// The argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_resources_json(wanted_json: *const c_char) -> *mut c_char {
    let wanted = text(wanted_json);
    guarded(move || {
        let wanted: Value = if wanted.is_empty() { json!({}) } else { serde_json::from_str(&wanted)? };
        anthem_core::resources::offer(&wanted)
    })
}

/// A machine's virtual disk: {"file", "size_gb", "size", "allocated", "guest_pending", "in_guest": what the user has to run in a guest
/// without Anthem's helper}. size: NULL or "" only asks; "200G" increases it (the machine powered off; it is never reduced), and
/// "note" says what happens next.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_disk_json(id: *const c_char, size: *const c_char) -> *mut c_char {
    let (id, size) = (text(id), text(size));
    guarded(move || {
        let m = Machine::open(&id)?;
        let note = if size.is_empty() { None } else { Some(anthem_core::vdisk::grow(&m, anthem_core::vdisk::parse(&size)?)?) };
        let mut v = anthem_core::vdisk::status(&m);
        v["note"] = json!(note);
        Ok(v)
    })
}

/// The release channel that set-up is of (release/channel.rs). NULL or "" only asks; "stable" or "experimental" chooses, which
/// is refused while a set-up runs or where "available" is false. Answers, as the plan's "channel" does, {"chosen", "channels":
/// [{"id", "name", "about", "warning", "release": the version downloaded or null, "installed", "folder", "available", "why_not"}]}.
/// Each channel has a system disk of its own; choosing deletes nothing.
///
/// # Safety
///
/// The argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_setup_channel_json(channel: *const c_char) -> *mut c_char {
    let wanted = text(channel);
    guarded(move || {
        use anthem_core::release::channel;
        if !wanted.is_empty() {
            channel::choose(channel::Channel::named(&wanted)?)?;
        }
        Ok(channel::describe())
    })
}

/// Where Anathema's own parts come from: {"build": true, "checkout": "/folder" or left out
/// (Anathema's repository)} chooses, NULL or "" only asks. Answers {"build", "chosen", "checkout", "from", "missing":
/// [programs that building needs and this computer lacks]}. {"open": true} takes the choice back. {"look": true} asks GitHub
/// (some kilobytes) whether what is published can be built here: {"offered": "ready" | "not-yet" | "unreachable"}.
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_setup_parts_json(choice_json: *const c_char) -> *mut c_char {
    let choice = text(choice_json);
    guarded(move || {
        use anthem_core::release::parts;
        let state = || json!({"build": parts::building(), "chosen": parts::chosen(), "checkout": parts::checkout(), "from": parts::from(), "missing": parts::missing()});
        if !choice.is_empty() {
            let c = parsed(&choice)?;
            let word = |k: &str| c[k].as_str().filter(|w| !w.is_empty()).map(std::path::PathBuf::from);
            if c["look"] == true {
                return Ok(json!({"offered": parts::offered()}));
            }
            if c["open"] == true {
                parts::unchoose()?;
                return Ok(state());
            }
            let build = c["build"] == true;
            // (an SDK is named in a terminal only: a window's choice leaves it as it is)
            let sdk = word("sdk").or_else(parts::sdk);
            parts::choose(build, word("checkout").filter(|_| build).as_deref(), sdk.filter(|_| build).as_deref())?;
        }
        Ok(state())
    })
}

/// The machine of a list that can do without one (NULL or "").
fn maybe(id: &str) -> anyhow::Result<Option<Machine>> {
    (!id.is_empty()).then(|| Machine::open(id)).transpose()
}

/// The host's PCI devices, and which of them the machine has (anthem.h).
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_host_pci_json(id: *const c_char) -> *mut c_char {
    let id = text(id);
    guarded(move || Ok(passthrough::host_pci(&Host::default(), maybe(&id)?.as_ref())))
}

/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_pci_attach_json(id: *const c_char, options_json: *const c_char) -> *mut c_char {
    let (id, options) = (text(id), text(options_json));
    guarded(move || passthrough::attach_pci(&Host::default(), &mut Machine::open(&id)?, &parsed(&options)?))
}

/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_pci_detach_json(id: *const c_char, key: *const c_char) -> *mut c_char {
    let (id, key) = (text(id), text(key));
    guarded(move || passthrough::detach_pci(&mut Machine::open(&id)?, &key))
}

/// The host's USB devices, and which of them the machine has (anthem.h).
///
/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_host_usb_json(id: *const c_char) -> *mut c_char {
    let id = text(id);
    guarded(move || Ok(passthrough::host_usb(&Host::default(), maybe(&id)?.as_ref())))
}

/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_usb_attach_json(id: *const c_char, options_json: *const c_char) -> *mut c_char {
    let (id, options) = (text(id), text(options_json));
    guarded(move || passthrough::attach_usb(&Host::default(), &mut Machine::open(&id)?, &parsed(&options)?))
}

/// # Safety
///
/// Each string argument is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_usb_detach_json(id: *const c_char, key: *const c_char) -> *mut c_char {
    let (id, key) = (text(id), text(key));
    guarded(move || passthrough::detach_usb(&mut Machine::open(&id)?, &key))
}

/// Ends the running job with the step it is at.
#[no_mangle]
pub extern "C" fn anthem_setup_stop_json() -> *mut c_char {
    guarded(|| anthem_core::setup::stop_job(&anthem_core::release::version()).map(|_| json!({})))
}

/// The job's events from line `from` on: {"events": [...], "next", "running"}. An event is one of
///   {"kind":"step","id","title","state":"start"|"done"|"failed"|"skipped","n","of"[,"about","minutes","error","log","seconds"]}
///   {"kind":"line","id","text"}  {"kind":"status","id","text"} (a passing line: a download's progress)
///   {"kind":"progress","id","done","total","what"}
///   {"kind":"licence","id","what","file","sha256"} (the job waits for anthem_setup_answer_json)
///   {"kind":"end","ok","error"}
#[no_mangle]
pub extern "C" fn anthem_setup_events_json(from: u64) -> *mut c_char {
    guarded(move || Ok(anthem_core::setup::events(&anthem_core::release::version(), from as usize)))
}

/// The user's answer to the licence the job asks about: agree != 0 only when the user has read the text
/// (the event's file) and typed the agreement themselves.
///
/// # Safety
///
/// `sha256` is NULL or a NUL-terminated string that stays valid while the call runs.
#[no_mangle]
pub unsafe extern "C" fn anthem_setup_answer_json(sha256: *const c_char, agree: c_int) -> *mut c_char {
    let sha = text(sha256);
    guarded(move || anthem_core::setup::answer(&anthem_core::release::version(), &sha, agree != 0).map(|_| json!({})))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(v: Value) -> Value {
        let p = answer(Ok(v));
        // SAFETY: a string of this library, freed once.
        unsafe {
            let v = serde_json::from_str(&text(p)).unwrap();
            anthem_string_free(p);
            v
        }
    }

    #[test]
    fn a_refused_device_is_not_reported_as_attached() {
        assert_eq!(said(json!({"ok": false, "error": "no", "refused": [{"code": "disk", "text": "no"}]}))["ok"], false);
        assert_eq!(said(json!({}))["ok"], true);
        assert_eq!(said(json!({"attached": []}))["ok"], true);
    }
}
