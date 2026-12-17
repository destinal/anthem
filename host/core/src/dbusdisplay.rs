//! The machine's screen through QEMU's D-Bus display (`-display dbus,p2p=yes`, interface org.qemu.Display1), for
//! machines whose QEMU runs it (gpu=virtio-3d with a QEMU that has it: `qemu::plan`).
//!
//! No bus: each client gets a connection of its own, peer to peer. QEMU is handed one end of a socket pair over
//! its machine protocol (`getfd` with the descriptor attached, then `add_client` with protocol `@dbus-display`), and
//! this side speaks D-Bus on the other end. For a display (a console) the client registers a listener: it passes
//! another socket, and QEMU calls the listener's methods over it.
//!
//! With gl=on QEMU hands the listener the guest's scanout as a dma-buf (`ScanoutDMABUF`: a file descriptor and its
//! layout) and says when it changed (`UpdateDMABUF`): the picture stays in the graphics card's memory and the window
//! draws it from there (the GUI imports it with EGL). Without GL (gpu=virtio) QEMU shares the picture's memory with
//! the listener (`Listener.Unix.Map`: `ScanoutMap`, `UpdateMap`), or sends pixels (`Scanout`, `Update`); they are
//! kept here as `rfb::Screen` keeps its frame.
//!
//! Keys and the pointer go back through the console's Keyboard and Mouse interfaces: keys by QEMU's number for them
//! (the PC scancode, as for VNC's extended key event), the pointer absolute where the guest has an absolute device.
//!
//! The interface (method names and signatures) follows the qemu-display crate's declarations (MIT); nothing of
//! QEMU's own code is used.

use crate::qmp::Endpoint;
use crate::rfb::evdev_to_scancode;
use anyhow::{anyhow, bail, Context, Result};
use std::io::{BufRead, BufReader, Write};
use std::os::fd::{AsFd, AsRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use zbus::zvariant::Fd;

/// ANTHEM_DISPLAY_TRACE=1: what QEMU tells the listener, on standard error (2: every update too)
fn trace(level: u8) -> bool {
    static LEVEL: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    *LEVEL.get_or_init(|| std::env::var("ANTHEM_DISPLAY_TRACE").ok().and_then(|v| v.parse().ok()).unwrap_or(0)) >= level
}

static TRACE_START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

macro_rules! said {
    ($level:expr, $($t:tt)*) => {
        if trace($level) {
            let t = TRACE_START.get_or_init(Instant::now).elapsed().as_secs_f64();
            eprintln!("display {t:9.3}: {}", format!($($t)*));
        }
    };
}

/// The guest's scanout as a dma-buf (one plane), as QEMU gave it. `fd` stays this side's until dropped.
pub struct DmaBuf {
    pub fd: OwnedFd,
    /// the picture: a rectangle of the buffer (x, y, width, height; all of it but where the guest shows part)
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// the buffer: where its first row begins in the dma-buf, its row length in bytes, its size in pixels
    pub offset: u32,
    pub stride: u32,
    pub backing_width: u32,
    pub backing_height: u32,
    /// DRM fourcc of the pixels
    pub fourcc: u32,
    pub modifier: u64,
    /// the first row is the top one (else the picture is upside down: GL's order)
    pub y0_top: bool,
}

impl DmaBuf {
    /// As glread reads it.
    #[cfg(target_os = "linux")]
    pub fn buf(&self, serial: u64) -> crate::glread::Buf {
        crate::glread::Buf {
            fd: self.fd.as_raw_fd(),
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
            offset: self.offset,
            stride: self.stride,
            backing_width: self.backing_width,
            backing_height: self.backing_height,
            fourcc: self.fourcc,
            modifier: self.modifier,
            y0_top: self.y0_top,
            serial,
        }
    }
}

/// Listener.Unix.ScanoutDMABUF2: the scanout with where it begins in the dma-buf and which part of it is shown (a
/// guest's own buffer at an offset in its blob; QEMU sends it this way to a listener that has it, ScanoutDMABUF
/// otherwise, which has no offset).
struct Dmabuf2Listener {
    shared: Arc<Shared>,
}

#[zbus::interface(name = "org.qemu.Display1.Listener.Unix.ScanoutDMABUF2")]
impl Dmabuf2Listener {
    #[zbus(name = "ScanoutDMABUF2")]
    #[allow(clippy::too_many_arguments)]
    fn scanout_dmabuf2(
        &mut self,
        dmabuf: Vec<Fd<'_>>,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        offset: Vec<u32>,
        stride: Vec<u32>,
        num_planes: u32,
        fourcc: u32,
        backing_width: u32,
        backing_height: u32,
        modifier: u64,
        y0_top: bool,
    ) -> zbus::fdo::Result<()> {
        said!(
            1,
            "ScanoutDMABUF2 {width}x{height} at {x},{y} of {backing_width}x{backing_height}, offset {offset:?} stride {stride:?}, {num_planes} plane(s), fourcc {fourcc:#x} modifier {modifier:#x} y0_top {y0_top}"
        );
        if num_planes != 1 || dmabuf.is_empty() || offset.is_empty() || stride.is_empty() {
            return Err(zbus::fdo::Error::NotSupported(format!("{num_planes} planes")));
        }
        let fd = dmabuf[0].as_fd().try_clone_to_owned().map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        self.shared.shown();
        let d = DmaBuf {
            fd,
            x,
            y,
            width,
            height,
            offset: offset[0],
            stride: stride[0],
            backing_width,
            backing_height,
            fourcc,
            modifier,
            y0_top,
        };
        self.shared.dmabuf.replace(Some(d));
        self.shared.changed();
        Ok(())
    }
}

/// The guest's pointer picture, where it gives one (virtio-gpu's cursor: `CursorDefine`).
pub struct Cursor {
    pub width: u32,
    pub height: u32,
    pub hot_x: i32,
    pub hot_y: i32,
    /// 4 bytes a pixel: blue, green, red, alpha (pixman's a8r8g8b8 as bytes, Qt's ARGB32)
    pub data: Vec<u8>,
}

#[derive(Default)]
struct Pixels {
    width: usize,
    height: usize,
    /// blue, green, red, nothing per pixel (Qt's RGB32), as `rfb::Screen` keeps them
    data: Vec<u8>,
}

// The serial identifies the exact resource cached by GL or Qt. Publishing
// or reading the two separately could tag an old resource with a new serial.
struct Slot<T>(Mutex<(u64, Option<Arc<T>>)>);

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self(Mutex::new((0, None)))
    }
}

impl<T> Slot<T> {
    fn replace(&self, value: Option<T>) {
        let mut current = self.0.lock().unwrap();
        *current = (current.0.wrapping_add(1), value.map(Arc::new));
    }

    fn snapshot(&self) -> (u64, Option<Arc<T>>) {
        self.0.lock().unwrap().clone()
    }
}

/// What the listener was last told, shared with the screen.
#[derive(Default)]
struct Shared {
    pixels: Mutex<Pixels>,
    dmabuf: Slot<DmaBuf>,
    /// goes up with every change of the picture
    generation: AtomicU64,
    /// told after every change (from QEMU's thread): the window schedules a repaint
    notify: Mutex<Option<Box<dyn Fn() + Send>>>,
    /// updates over the last second, for the frame rate
    updates: AtomicU64,
    cursor: Slot<Cursor>,
    /// the guest hid its pointer (`MouseSet` with on = 0)
    cursor_hidden: AtomicBool,
    /// when QEMU last said `Disable` with nothing since (see `Listener::disable`)
    disabled: Mutex<Option<Instant>>,
    /// ms a new frame's answer may wait for the window to have drawn it (0: answered at once); see `drawn`
    hold: AtomicU64,
    /// the window has drawn since an answer last waited in vain for it
    painting: AtomicBool,
    /// the answers waiting for that
    waiting: Mutex<Vec<(u64, async_channel::Sender<()>)>>,
}

/// ms an update's answer waits for a window that has been painting (below the 50 ms after which destinal/anthem-qemu
/// stops waiting for a display).
const HOLD_PAINTING: u64 = 40;

/// How long a `Disable` stands before the picture goes: QEMU without destinal/anthem-qemu's dbus release fix says it
/// on every page flip between blobs, an update of the new picture right behind it.
const DISABLE_GRACE: Duration = Duration::from_millis(300);

impl Shared {
    /// An update's answer to QEMU, once the window has drawn it (`Screen::drawn`) or after `hold` ms at most. QEMU
    /// takes the guest's next commands, and answers the fence of the guest's flush (destinal/anthem-qemu), only after
    /// every display has answered or 50 ms: so a guest that reuses its previous buffer then has no display reading it.
    /// A window that paints may take HOLD_PAINTING (two frames of a 60 Hz screen and more: `hold` alone, about one
    /// frame, would run out just before it paints); once it let that pass it counts as not painting until it does.
    /// (Asked for before the window is told of the update, so that one that draws at once is not missed.)
    fn when_drawn(self: &Arc<Self>) -> impl std::future::Future<Output = ()> + Send {
        let mut ms = self.hold.load(Ordering::Relaxed);
        let (tx, rx) = async_channel::bounded(1);
        if ms > 0 {
            if self.painting.load(Ordering::Relaxed) {
                ms = ms.max(HOLD_PAINTING);
            }
            let mut w = self.waiting.lock().unwrap();
            w.retain(|(_, tx)| !tx.is_closed());
            // Publish the generation and register its waiter under one lock.
            // Even a paint already in progress can only answer through its own generation.
            let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
            w.push((generation, tx));
        } else {
            self.generation.fetch_add(1, Ordering::SeqCst);
        }
        self.notify_change();
        let shared = self.clone();
        async move {
            if ms == 0 {
                return;
            }
            let from = Instant::now();
            let drawn = async { rx.recv().await.is_ok() };
            let late = async {
                async_io::Timer::after(Duration::from_millis(ms)).await;
                false
            };
            let drawn = futures_lite::future::or(drawn, late).await;
            if !drawn {
                shared.painting.store(false, Ordering::Relaxed);
            }
            said!(2, "update answered after {:.1} ms, {}", from.elapsed().as_secs_f64() * 1e3, if drawn { "drawn" } else { "not drawn" });
        }
    }

    fn drawn(&self, through: u64) {
        self.painting.store(true, Ordering::Relaxed);
        self.waiting.lock().unwrap().retain(|(generation, tx)| {
            if *generation > through {
                return true;
            }
            let _ = tx.try_send(());
            false
        });
    }

    fn shown(&self) {
        *self.disabled.lock().unwrap() = None;
    }

    /// The picture goes, a `Disable` ago that nothing followed.
    fn blank_if_due(&self) {
        let mut disabled = self.disabled.lock().unwrap();
        if !disabled.is_some_and(|t| t.elapsed() >= DISABLE_GRACE) {
            return;
        }
        *disabled = None;
        self.dmabuf.replace(None);
        *self.pixels.lock().unwrap() = Pixels::default();
        drop(disabled);
        self.changed();
    }

    fn changed(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.notify_change();
    }

    fn notify_change(&self) {
        self.updates.fetch_add(1, Ordering::Relaxed);
        if let Some(n) = self.notify.lock().unwrap().as_ref() {
            n();
        }
    }
}

/// The listener QEMU calls (`/org/qemu/Display1/Listener` on the connection the client handed it).
struct Listener {
    shared: Arc<Shared>,
    /// take dma-bufs (with GL QEMU gives nothing else)
    dmabuf: bool,
}

/// The guest's picture in memory QEMU shares (`ScanoutMap`), mapped here for reading.
struct Mapping {
    at: *mut libc::c_void,
    len: usize,
    offset: usize,
    stride: usize,
}
// (only read, under the listener's lock)
unsafe impl Send for Mapping {}
unsafe impl Sync for Mapping {}
impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.at, self.len) };
    }
}

/// Listener.Unix.Map, for a listener that takes no dma-buf: QEMU reads the picture back into shared memory and
/// says which part changed. (Only for a reader of pixels: the VNC socket the run serves.)
struct MapListener {
    shared: Arc<Shared>,
    map: Option<Mapping>,
}

#[zbus::interface(name = "org.qemu.Display1.Listener.Unix.Map")]
impl MapListener {
    fn scanout_map(&mut self, fd: Fd<'_>, offset: u32, width: u32, height: u32, stride: u32, format: u32) -> zbus::fdo::Result<()> {
        said!(1, "ScanoutMap {width}x{height} stride {stride} format {format:#x} offset {offset}");
        if format != PIXMAN_X8R8G8B8 && format != PIXMAN_A8R8G8B8 {
            return Err(zbus::fdo::Error::NotSupported(format!("pixel format {format:#x}")));
        }
        let len = offset as usize + stride as usize * height as usize;
        let at = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_SHARED, fd.as_fd().as_raw_fd(), 0) };
        if at == libc::MAP_FAILED {
            return Err(zbus::fdo::Error::Failed(std::io::Error::last_os_error().to_string()));
        }
        self.map = Some(Mapping { at, len, offset: offset as usize, stride: stride as usize });
        self.shared.shown();
        {
            let mut p = self.shared.pixels.lock().unwrap();
            p.width = width as usize;
            p.height = height as usize;
            p.data = vec![0; p.width * p.height * 4];
        }
        self.shared.dmabuf.replace(None);
        self.update_map(0, 0, width as i32, height as i32);
        Ok(())
    }

    fn update_map(&mut self, x: i32, y: i32, w: i32, h: i32) {
        said!(2, "UpdateMap {x},{y} {w}x{h}");
        let Some(m) = &self.map else { return };
        if x < 0 || y < 0 || w <= 0 || h <= 0 {
            return;
        }
        let mut pixels = self.shared.pixels.lock().unwrap();
        if x as usize >= pixels.width || y as usize >= pixels.height {
            return;
        }
        let all = unsafe { std::slice::from_raw_parts(m.at as *const u8, m.len) };
        let Some(from) = all.get(m.offset + y as usize * m.stride + x as usize * 4..) else { return };
        copy_rows(&mut pixels, x as usize, y as usize, w as usize, h as usize, m.stride, from);
        drop(pixels);
        self.shared.shown();
        self.shared.changed();
    }
}

// pixman's x8r8g8b8 and a8r8g8b8: the pixel layout QEMU's consoles use
const PIXMAN_X8R8G8B8: u32 = 0x2002_0888;
const PIXMAN_A8R8G8B8: u32 = 0x2002_8888;

fn copy_rows(p: &mut Pixels, x: usize, y: usize, w: usize, h: usize, stride: usize, data: &[u8]) {
    for row in 0..h {
        let (dy, sx) = (y + row, row * stride);
        if dy >= p.height || sx + w * 4 > data.len() || x + w > p.width {
            break;
        }
        let d = (dy * p.width + x) * 4;
        p.data[d..d + w * 4].copy_from_slice(&data[sx..sx + w * 4]);
    }
}

// (&self in all of them: zbus lets calls run side by side then, and the pointer does not wait for an update's answer)
#[zbus::interface(name = "org.qemu.Display1.Listener")]
impl Listener {
    fn scanout(&self, width: u32, height: u32, stride: u32, format: u32, data: serde_bytes::ByteBuf) {
        said!(1, "Scanout {width}x{height} stride {stride} format {format:#x}");
        if format != PIXMAN_X8R8G8B8 && format != PIXMAN_A8R8G8B8 {
            return;
        }
        self.shared.shown();
        {
            let mut p = self.shared.pixels.lock().unwrap();
            p.width = width as usize;
            p.height = height as usize;
            p.data = vec![0; p.width * p.height * 4];
            copy_rows(&mut p, 0, 0, width as usize, height as usize, stride as usize, &data);
        }
        self.shared.dmabuf.replace(None);
        self.shared.changed();
    }

    #[allow(clippy::too_many_arguments)]
    fn update(&self, x: i32, y: i32, w: i32, h: i32, stride: u32, format: u32, data: serde_bytes::ByteBuf) {
        if format != PIXMAN_X8R8G8B8 && format != PIXMAN_A8R8G8B8 || x < 0 || y < 0 || w <= 0 || h <= 0 {
            return;
        }
        copy_rows(&mut self.shared.pixels.lock().unwrap(), x as usize, y as usize, w as usize, h as usize, stride as usize, &data);
        self.shared.shown();
        self.shared.changed();
    }

    #[zbus(name = "ScanoutDMABUF")]
    #[allow(clippy::too_many_arguments)]
    fn scanout_dmabuf(
        &self,
        fd: Fd<'_>,
        width: u32,
        height: u32,
        stride: u32,
        fourcc: u32,
        modifier: u64,
        y0_top: bool,
    ) -> zbus::fdo::Result<()> {
        said!(1, "ScanoutDMABUF {width}x{height} stride {stride} fourcc {fourcc:#x} modifier {modifier:#x} y0_top {y0_top}");
        if !self.dmabuf {
            return Err(zbus::fdo::Error::NotSupported("this listener takes pixels".into()));
        }
        let fd = fd.as_fd().try_clone_to_owned().map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        self.shared.shown();
        let d = DmaBuf {
            fd,
            x: 0,
            y: 0,
            width,
            height,
            offset: 0,
            stride,
            backing_width: width,
            backing_height: height,
            fourcc,
            modifier,
            y0_top,
        };
        self.shared.dmabuf.replace(Some(d));
        self.shared.changed();
        Ok(())
    }

    #[zbus(name = "UpdateDMABUF")]
    async fn update_dmabuf(&self, x: i32, y: i32, w: i32, h: i32) -> zbus::fdo::Result<()> {
        said!(2, "UpdateDMABUF {x},{y} {w}x{h}");
        if !self.dmabuf {
            return Err(zbus::fdo::Error::NotSupported("this listener takes pixels".into()));
        }
        self.shared.shown();
        self.shared.when_drawn().await;
        Ok(())
    }

    /// The display has no picture now. Not taken at once: a QEMU whose D-Bus display lacks destinal/anthem-qemu's
    /// fix says it whenever virtio-gpu lets go of the buffer shown before (each page flip of a guest that scans out
    /// its own buffers), and an update of the picture follows at once; the picture goes when nothing has followed
    /// for DISABLE_GRACE (`Screen`'s thread).
    fn disable(&self) {
        said!(1, "Disable");
        self.shared.disabled.lock().unwrap().get_or_insert_with(Instant::now);
    }

    /// Where the guest's pointer is and whether it shows. Only its showing is kept: this computer's pointer is where
    /// the guest's is (absolute input), or grabbed.
    fn mouse_set(&self, x: i32, y: i32, on: i32) {
        said!(2, "MouseSet {x},{y} {on}");
        if self.shared.cursor_hidden.swap(on == 0, Ordering::SeqCst) != (on == 0) {
            self.shared.changed();
        }
    }

    /// The guest's pointer picture (a guest that draws its pointer into the picture itself gives none).
    fn cursor_define(&self, width: i32, height: i32, hot_x: i32, hot_y: i32, data: Vec<u8>) {
        said!(1, "CursorDefine {width}x{height} hot {hot_x},{hot_y}");
        if width <= 0 || height <= 0 || width > 512 || height > 512 || data.len() < width as usize * height as usize * 4 {
            return;
        }
        let c = Cursor { width: width as u32, height: height as u32, hot_x, hot_y, data };
        self.shared.cursor.replace(Some(c));
        self.shared.changed();
    }

    /// Without GL QEMU shares the picture's memory with a listener that has Unix.Map (no copy over the connection);
    /// with GL it hands dma-bufs whatever this says.
    #[zbus(property)]
    fn interfaces(&self) -> Vec<String> {
        vec!["org.qemu.Display1.Listener.Unix.Map".to_string(), "org.qemu.Display1.Listener.Unix.ScanoutDMABUF2".to_string()]
    }
}

#[zbus::proxy(interface = "org.qemu.Display1.Console", default_service = "org.qemu")]
trait Console {
    fn register_listener(&self, listener: Fd<'_>) -> zbus::Result<()>;
    #[zbus(property)]
    fn head(&self) -> zbus::Result<u32>;
    #[zbus(property, name = "Type")]
    fn kind(&self) -> zbus::Result<String>;
}

#[zbus::proxy(interface = "org.qemu.Display1.Keyboard", default_service = "org.qemu")]
trait Keyboard {
    fn press(&self, keycode: u32) -> zbus::Result<()>;
    fn release(&self, keycode: u32) -> zbus::Result<()>;
}

#[zbus::proxy(interface = "org.qemu.Display1.Mouse", default_service = "org.qemu")]
trait Mouse {
    fn press(&self, button: u32) -> zbus::Result<()>;
    fn release(&self, button: u32) -> zbus::Result<()>;
    fn set_abs_position(&self, x: u32, y: u32) -> zbus::Result<()>;
    fn rel_motion(&self, dx: i32, dy: i32) -> zbus::Result<()>;
    #[zbus(property)]
    fn is_absolute(&self) -> zbus::Result<bool>;
}

// the Mouse interface's buttons
const BUTTON_LEFT: u32 = 0;
const BUTTON_MIDDLE: u32 = 1;
const BUTTON_RIGHT: u32 = 2;
const WHEEL_UP: u32 = 3;
const WHEEL_DOWN: u32 = 4;

/// Hands QEMU (its machine protocol at `qmp`) one end of a new socket pair as a D-Bus display client, and gives
/// back the other end.
pub fn attach(qmp: &Endpoint) -> Result<UnixStream> {
    let Endpoint::Unix(path) = qmp else { bail!("the D-Bus display needs the machine protocol on a Unix socket") };
    let s = UnixStream::connect(path).with_context(|| format!("{} does not answer", path.display()))?;
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut r = BufReader::new(s.try_clone()?);
    let mut line = String::new();
    r.read_line(&mut line)?;
    let mut ask = |msg: &str, fd: Option<RawFd>| -> Result<()> {
        send_with_fd(&s, msg.as_bytes(), fd)?;
        loop {
            line.clear();
            if r.read_line(&mut line)? == 0 {
                bail!("QEMU hung up");
            }
            let v: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
            if v.get("return").is_some() {
                return Ok(());
            }
            if let Some(e) = v.get("error") {
                bail!("{}", e["desc"].as_str().unwrap_or("QEMU refused"));
            }
        }
    };
    ask("{\"execute\":\"qmp_capabilities\"}\n", None)?;
    let (ours, theirs) = UnixStream::pair()?;
    ask("{\"execute\":\"getfd\",\"arguments\":{\"fdname\":\"anthem-display\"}}\n", Some(theirs.as_raw_fd()))?;
    ask("{\"execute\":\"add_client\",\"arguments\":{\"protocol\":\"@dbus-display\",\"fdname\":\"anthem-display\"}}\n", None)
        .context("QEMU took no D-Bus display client (is it started with -display dbus,p2p=yes?)")?;
    Ok(ours)
}

/// One message with a file descriptor along (SCM_RIGHTS), as `getfd` wants it.
fn send_with_fd(s: &UnixStream, data: &[u8], fd: Option<RawFd>) -> Result<()> {
    let Some(fd) = fd else {
        return (&*s).write_all(data).map_err(Into::into);
    };
    unsafe {
        let mut iov = libc::iovec { iov_base: data.as_ptr() as *mut _, iov_len: data.len() };
        let space = libc::CMSG_SPACE(std::mem::size_of::<RawFd>() as u32) as usize;
        let mut cbuf = vec![0u8; space];
        let mut msg: libc::msghdr = std::mem::zeroed();
        msg.msg_iov = &mut iov;
        msg.msg_iovlen = 1;
        msg.msg_control = cbuf.as_mut_ptr() as *mut _;
        msg.msg_controllen = space as _;
        let c = libc::CMSG_FIRSTHDR(&msg);
        (*c).cmsg_level = libc::SOL_SOCKET;
        (*c).cmsg_type = libc::SCM_RIGHTS;
        (*c).cmsg_len = libc::CMSG_LEN(std::mem::size_of::<RawFd>() as u32) as _;
        std::ptr::write_unaligned(libc::CMSG_DATA(c) as *mut RawFd, fd);
        if libc::sendmsg(s.as_raw_fd(), &msg, 0) < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(())
}

/// A display of the machine (`head`: 0 the first) over D-Bus, while it lasts.
///
/// QEMU's peer-to-peer D-Bus display has ONE client connection at a time: each new client's connection (`add_client`)
/// replaces the one before, which QEMU closes. What a client registered stays, though: each listener is a connection
/// of its own, and the picture keeps coming over it. So a display lasts as long as its listener, whatever happens to
/// the client connection; keys and the pointer go over a client connection made again when one is needed. (Taking the
/// client connection's end for the display's end made two clients of one machine - Anthem's window and the run's VNC,
/// or two windows - throw each other out every 0.3 s, and the window black each time: a strobe.)
struct Session {
    /// the listener's connection: frames come over it; QEMU answers a ping on it while the listener is registered
    listener: zbus::blocking::Connection,
    qmp: Endpoint,
    /// the console's object path
    path: zbus::zvariant::OwnedObjectPath,
    input: Mutex<Option<Input>>,
    /// the guest's pointer device is absolute now (QEMU says so per console; it changes as the guest takes a
    /// device up: a tablet is not absolute before the guest's USB has it, so it is asked again, `alive`)
    absolute: AtomicBool,
    /// where the pointer was sent last, for the relative moves of a guest without an absolute device
    last: Mutex<Option<(i32, i32)>>,
}

/// A client connection for keys and the pointer.
struct Input {
    // (kept: dropping it hangs it up)
    _conn: zbus::blocking::Connection,
    keyboard: KeyboardProxyBlocking<'static>,
    mouse: MouseProxyBlocking<'static>,
}

impl Input {
    fn on(conn: zbus::blocking::Connection, path: &zbus::zvariant::OwnedObjectPath) -> Result<Input> {
        let keyboard = KeyboardProxyBlocking::builder(&conn).path(path.clone())?.build()?;
        let mouse = MouseProxyBlocking::builder(&conn).path(path.clone())?.cache_properties(zbus::proxy::CacheProperties::No).build()?;
        Ok(Input { _conn: conn, keyboard, mouse })
    }
}

/// A client connection to QEMU's D-Bus display over its machine protocol at `qmp`.
fn client(qmp: &Endpoint) -> Result<zbus::blocking::Connection> {
    let stream = attach(qmp)?;
    Ok(zbus::blocking::connection::Builder::async_io_unix_stream(stream).p2p().build()?)
}

impl Session {
    fn open(qmp: &Endpoint, head: u32, shared: Arc<Shared>, dmabuf: bool) -> Result<Session> {
        let conn = client(qmp)?;
        // the consoles are objects under /org/qemu/Display1: the graphic one with this head
        let om = zbus::blocking::fdo::ObjectManagerProxy::builder(&conn).destination("org.qemu")?.path("/org/qemu/Display1")?.build()?;
        let mut path = None;
        for (p, _) in om.get_managed_objects()? {
            if !p.as_str().starts_with("/org/qemu/Display1/Console_") {
                continue;
            }
            let c = ConsoleProxyBlocking::builder(&conn).path(p.clone())?.cache_properties(zbus::proxy::CacheProperties::No).build()?;
            if c.kind().unwrap_or_default() == "Graphic" && c.head().ok() == Some(head) {
                path = Some(p.to_owned());
                break;
            }
        }
        let path: zbus::zvariant::OwnedObjectPath = path.ok_or_else(|| anyhow!("QEMU has no graphic display {head}"))?;
        let console = ConsoleProxyBlocking::builder(&conn).path(path.clone())?.build()?;
        let (ours, theirs) = UnixStream::pair()?;
        console.register_listener(Fd::from(&theirs))?;
        drop(theirs);
        let listener = zbus::blocking::connection::Builder::async_io_unix_stream(ours)
            .p2p()
            .serve_at("/org/qemu/Display1/Listener", Listener { shared: shared.clone(), dmabuf })?
            .serve_at("/org/qemu/Display1/Listener", MapListener { shared: shared.clone(), map: None })?
            .serve_at("/org/qemu/Display1/Listener", Dmabuf2Listener { shared })?
            .build()?;
        let input = Input::on(conn, &path)?;
        let absolute = AtomicBool::new(input.mouse.is_absolute().unwrap_or(false));
        said!(1, "pointer absolute: {}", absolute.load(Ordering::SeqCst));
        Ok(Session { listener, qmp: qmp.clone(), path, input: Mutex::new(Some(input)), absolute, last: Mutex::new(None) })
    }

    /// The listener is still QEMU's (it answers a ping over the listener's own connection); the pointer's kind is
    /// taken again where there is a client connection (one another client took over is let go: made again when
    /// keys or the pointer need it).
    fn alive(&self) -> bool {
        let ping = zbus::blocking::fdo::PeerProxy::builder(&self.listener)
            .destination("org.qemu")
            .and_then(|b| b.path("/org/qemu/Display1"))
            .and_then(|b| b.build())
            .and_then(|p| p.ping());
        if let Err(e) = ping {
            said!(1, "the listener is gone: {e}");
            return false;
        }
        let mut input = self.input.lock().unwrap();
        if let Some(i) = input.as_ref() {
            match i.mouse.inner().get_property::<bool>("IsAbsolute") {
                Ok(a) => {
                    if self.absolute.swap(a, Ordering::SeqCst) != a {
                        said!(1, "pointer absolute: {a}");
                    }
                }
                Err(e) => {
                    said!(1, "the client connection is gone ({e}): made again for the next key or move");
                    *input = None;
                }
            }
        }
        true
    }

    /// `f` with a client connection: the one there is, else a new one (QEMU then closes another client's); once
    /// more with a new one when the call fails on it.
    fn with_input<T>(&self, f: impl Fn(&Input) -> zbus::Result<T>) -> Option<T> {
        let mut input = self.input.lock().unwrap();
        for _ in 0..2 {
            if input.is_none() {
                match client(&self.qmp).and_then(|c| Input::on(c, &self.path)) {
                    Ok(i) => {
                        let a = i.mouse.is_absolute().unwrap_or(false);
                        self.absolute.store(a, Ordering::SeqCst);
                        said!(1, "a new client connection for keys and the pointer (pointer absolute: {a})");
                        *input = Some(i);
                    }
                    Err(e) => {
                        said!(1, "no client connection: {e:#}");
                        return None;
                    }
                }
            }
            match f(input.as_ref().unwrap()) {
                Ok(v) => return Some(v),
                Err(zbus::Error::MethodError(..)) | Err(zbus::Error::FDO(_)) => return None,
                Err(e) => {
                    said!(1, "the client connection failed ({e}): made again");
                    *input = None;
                }
            }
        }
        None
    }

    /// The pointer to the display's pixel x, y: absolute where the guest has an absolute device, else moved by the
    /// difference from where it was sent last.
    fn point(&self, x: i32, y: i32) {
        let mut last = self.last.lock().unwrap();
        match pointer_move(self.absolute.load(Ordering::SeqCst), *last, x, y) {
            Move::To(x, y) => {
                let r = self.with_input(|i| i.mouse.set_abs_position(x, y));
                said!(2, "SetAbsPosition {x},{y}: {r:?}");
                if r.is_none() {
                    // (QEMU took the device for not absolute: asked again at once)
                    let a = self.with_input(|i| i.mouse.is_absolute()).unwrap_or(false);
                    self.absolute.store(a, Ordering::SeqCst);
                }
            }
            Move::By(dx, dy) => {
                let r = self.with_input(|i| i.mouse.rel_motion(dx, dy));
                said!(2, "RelMotion {dx},{dy}: {r:?}");
            }
            Move::None => {}
        }
        *last = Some((x.max(0), y.max(0)));
    }
}

/// What the pointer at the display's pixel x, y asks of QEMU's Mouse interface.
#[derive(Debug, PartialEq)]
enum Move {
    /// SetAbsPosition, in the console's pixels
    To(u32, u32),
    /// RelMotion
    By(i32, i32),
    None,
}

/// `absolute`: the guest's pointer device is (QEMU's IsAbsolute, now); `last`: where the pointer was sent before.
fn pointer_move(absolute: bool, last: Option<(i32, i32)>, x: i32, y: i32) -> Move {
    let (x, y) = (x.max(0), y.max(0));
    if absolute {
        return Move::To(x as u32, y as u32);
    }
    match last {
        Some((lx, ly)) if (lx, ly) != (x, y) => Move::By(x - lx, y - ly),
        _ => Move::None,
    }
}

/// The render node QEMU renders a machine's frames with (its gpu_vulkan's card), where the dma-bufs are read back.
pub fn render_node(m: &crate::machine::Machine) -> Option<String> {
    let c = crate::vulkan::for_machine(&crate::settings::text(m.settings(), "gpu_vulkan")).ok()?;
    Some(c.rendernode?.to_string_lossy().to_string())
}

/// A dma-buf to read back (with its serial), and where its pixels go.
#[cfg(target_os = "linux")]
type ReadJob = (Arc<DmaBuf>, u64, std::sync::mpsc::Sender<Option<Vec<u8>>>);

/// Reads dma-bufs back on a thread of its own (an EGL context is the thread's), for those who want pixels.
#[cfg(target_os = "linux")]
struct Readback {
    ask: std::sync::mpsc::Sender<ReadJob>,
}

#[cfg(target_os = "linux")]
impl Readback {
    fn start(render_node: Option<String>) -> Readback {
        let (ask, jobs) = std::sync::mpsc::channel::<ReadJob>();
        std::thread::spawn(move || {
            let mut reader = None;
            let mut said = false;
            for (d, serial, answer) in jobs {
                if reader.is_none() {
                    match crate::glread::Reader::new(render_node.as_deref()) {
                        Ok(r) => reader = Some(r),
                        Err(e) if !said => {
                            said = true;
                            eprintln!("EGL could not start for readback, trying a linear mapping: {e:#}");
                        }
                        Err(_) => {}
                    }
                }
                let b = d.buf(serial);
                let mut px = Vec::new();
                // A linear scanout can still be read when EGL itself is unavailable.
                let result = match reader.as_mut() {
                    Some(r) => r.read(&b, &mut px),
                    None => crate::glread::read_mapped(&b, &mut px),
                };
                let px = match result {
                    Ok(()) => Some(px),
                    Err(e) => {
                        if !said {
                            said = true;
                            eprintln!("the D-Bus display's picture was not read back: {e:#}");
                        }
                        None
                    }
                };
                let _ = answer.send(px);
            }
        });
        Readback { ask }
    }

    fn read(&self, d: Arc<DmaBuf>, serial: u64) -> Option<Vec<u8>> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.ask.send((d, serial, tx)).ok()?;
        rx.recv().ok().flatten()
    }
}

/// The machine's display `head` through D-Bus: it connects while `find` names QEMU's machine protocol for it, and
/// again after the machine went off and came back. The surface is `rfb::Screen`'s, plus the dma-buf.
pub struct Screen {
    shared: Arc<Shared>,
    session: Arc<Mutex<Option<Session>>>,
    connected: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    buttons: Mutex<u8>,
    /// the frame rate the listener sees (updates a second, over the last whole second)
    rate: Arc<AtomicU64>,
    render_node: Option<String>,
    #[cfg(target_os = "linux")]
    readback: Mutex<Option<Readback>>,
}

impl Screen {
    /// `dmabuf`: take the picture as a dma-buf (a window that draws it with the graphics card); else as pixels.
    /// `render_node`: QEMU's (`render_node`), for reading the dma-buf back where pixels are asked for (`copy`).
    pub fn open(find: impl Fn() -> Option<Endpoint> + Send + 'static, head: u32, dmabuf: bool, render_node: Option<String>) -> Screen {
        let shared = Arc::new(Shared::default());
        let session = Arc::new(Mutex::new(None::<Session>));
        let connected = Arc::new(AtomicBool::new(false));
        let closed = Arc::new(AtomicBool::new(false));
        let rate = Arc::new(AtomicU64::new(0));
        let (sh, se, co, cl, ra) = (shared.clone(), session.clone(), connected.clone(), closed.clone(), rate.clone());
        std::thread::spawn(move || {
            let mut tick = Instant::now();
            while !cl.load(Ordering::SeqCst) {
                if tick.elapsed() >= Duration::from_secs(1) {
                    ra.store(sh.updates.swap(0, Ordering::Relaxed), Ordering::Relaxed);
                    tick = Instant::now();
                }
                sh.blank_if_due();
                let up = se.lock().unwrap().as_ref().map(Session::alive);
                match up {
                    Some(true) => {}
                    Some(false) => {
                        *se.lock().unwrap() = None;
                        co.store(false, Ordering::SeqCst);
                        *sh.disabled.lock().unwrap() = None;
                        sh.dmabuf.replace(None);
                        *sh.pixels.lock().unwrap() = Pixels::default();
                        sh.cursor.replace(None);
                        sh.changed();
                    }
                    None => {
                        if let Some(e) = find() {
                            if let Ok(s) = Session::open(&e, head, sh.clone(), dmabuf) {
                                *se.lock().unwrap() = Some(s);
                                co.store(true, Ordering::SeqCst);
                                sh.changed();
                            }
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            *se.lock().unwrap() = None;
        });
        Screen {
            shared,
            session,
            connected,
            closed,
            buttons: Mutex::new(0),
            rate,
            render_node,
            #[cfg(target_os = "linux")]
            readback: Mutex::new(None),
        }
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        *self.shared.notify.lock().unwrap() = None;
        self.drawn(u64::MAX);
    }

    /// An update's answer to QEMU waits until `drawn` is called, `ms` at most (a window: the guest then gets its
    /// previous buffer back only once the window drew this one). 0: answered at once (VNC).
    pub fn hold_answers(&self, ms: u64) {
        self.shared.hold.store(ms, Ordering::Relaxed);
    }

    /// The frames through this generation are drawn (and the graphics card is done reading the ones before): answered.
    pub fn drawn(&self, through: u64) {
        self.shared.drawn(through);
    }

    pub fn generation(&self) -> u64 {
        self.shared.generation.load(Ordering::SeqCst)
    }
    pub fn connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }
    /// changes of the picture in the last second
    pub fn rate(&self) -> u64 {
        self.rate.load(Ordering::Relaxed)
    }
    /// `f` is called (on another thread) after every change of the picture
    pub fn on_change(&self, f: impl Fn() + Send + 'static) {
        *self.shared.notify.lock().unwrap() = Some(Box::new(f));
    }
    pub fn size(&self) -> (usize, usize) {
        if let Some(d) = self.shared.dmabuf.snapshot().1 {
            return (d.width as usize, d.height as usize);
        }
        let p = self.shared.pixels.lock().unwrap();
        (p.width, p.height)
    }
    /// the pixels into `to` (width * height * 4 bytes, blue, green, red, nothing); false without a picture (or `to`
    /// too small). A dma-buf is read back for it with the graphics card.
    pub fn copy(&self, to: &mut [u8]) -> bool {
        #[cfg(target_os = "linux")]
        if let (serial, Some(d)) = self.dmabuf() {
            let need = d.width as usize * d.height as usize * 4;
            if to.len() < need {
                return false;
            }
            let mut r = self.readback.lock().unwrap();
            let px = r.get_or_insert_with(|| Readback::start(self.render_node.clone())).read(d, serial);
            return match px {
                Some(px) if px.len() == need => {
                    to[..need].copy_from_slice(&px);
                    true
                }
                _ => false,
            };
        }
        let p = self.shared.pixels.lock().unwrap();
        if p.data.is_empty() || to.len() < p.data.len() {
            return false;
        }
        to[..p.data.len()].copy_from_slice(&p.data);
        true
    }
    /// the dma-buf now, with the serial it came with (a new serial: import it again)
    pub fn dmabuf(&self) -> (u64, Option<Arc<DmaBuf>>) {
        self.shared.dmabuf.snapshot()
    }

    /// The guest's pointer picture with its serial (a new serial: a new picture), and whether the guest shows it.
    /// None: the guest gave none (it draws its pointer into the picture).
    pub fn cursor(&self) -> (u64, Option<Arc<Cursor>>, bool) {
        let (serial, c) = self.shared.cursor.snapshot();
        (serial, c, !self.shared.cursor_hidden.load(Ordering::SeqCst))
    }

    /// The pointer at the display's pixel x, y with these buttons held (`rfb::LEFT` ...).
    pub fn pointer(&self, x: i32, y: i32, buttons: u8) {
        let g = self.session.lock().unwrap();
        let Some(s) = g.as_ref() else { return };
        s.point(x, y);
        let mut held = self.buttons.lock().unwrap();
        for (bit, b) in [(crate::rfb::LEFT, BUTTON_LEFT), (crate::rfb::MIDDLE, BUTTON_MIDDLE), (crate::rfb::RIGHT, BUTTON_RIGHT)] {
            if buttons & bit != *held & bit {
                let down = buttons & bit != 0;
                let r = s.with_input(|i| if down { i.mouse.press(b) } else { i.mouse.release(b) });
                said!(2, "{} {b} at {x},{y}: {r:?}", if buttons & bit != 0 { "Press" } else { "Release" });
            }
        }
        *held = buttons;
    }
    /// `steps` notches of the wheel (up: more than 0) at x, y
    pub fn wheel(&self, x: i32, y: i32, steps: i32) {
        let g = self.session.lock().unwrap();
        let Some(s) = g.as_ref() else { return };
        s.point(x, y);
        let b = if steps > 0 { WHEEL_UP } else { WHEEL_DOWN };
        for _ in 0..steps.unsigned_abs().min(20) {
            s.with_input(|i| i.mouse.press(b).and_then(|_| i.mouse.release(b)));
        }
    }
    /// A key by QEMU's number for it (the PC scancode, 0xe0 xx as 0x80 | xx); false when there is no display.
    pub fn key_code(&self, code: u32, down: bool) -> bool {
        let g = self.session.lock().unwrap();
        let Some(s) = g.as_ref() else { return false };
        s.with_input(|i| if down { i.keyboard.press(code) } else { i.keyboard.release(code) }).is_some()
    }

    /// A key by Linux's number for it; false when it has no PC scancode or there is no display.
    pub fn key(&self, evdev: u32, down: bool) -> bool {
        let Some(code) = evdev_to_scancode(evdev) else { return false };
        let g = self.session.lock().unwrap();
        let Some(s) = g.as_ref() else { return false };
        s.with_input(|i| if down { i.keyboard.press(code) } else { i.keyboard.release(code) }).is_some()
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A guest whose pointer device is not absolute yet (a machine still starting: its USB tablet is taken up by the
    /// guest later) gets relative moves, and the absolute position once it is; the position is never dropped. (A
    /// window that kept the answer it had when it connected sent only button presses, at wherever the pointer was:
    /// the top left corner of a freshly started guest.)
    #[test]
    fn the_pointer_follows_the_device_kind() {
        assert_eq!(pointer_move(false, None, 960, 540), Move::None);
        assert_eq!(pointer_move(false, Some((960, 540)), 970, 530), Move::By(10, -10));
        assert_eq!(pointer_move(false, Some((970, 530)), 970, 530), Move::None);
        assert_eq!(pointer_move(true, Some((970, 530)), 970, 530), Move::To(970, 530));
        assert_eq!(pointer_move(true, None, -5, 3), Move::To(0, 3));
    }

    #[test]
    fn a_new_scanout_cancels_pending_blanking() {
        let shared = Arc::new(Shared::default());
        let listener = Listener { shared: shared.clone(), dmabuf: true };
        *shared.disabled.lock().unwrap() = Some(Instant::now() - DISABLE_GRACE);
        listener.scanout(1, 1, 4, PIXMAN_X8R8G8B8, vec![1, 2, 3, 4].into());
        shared.blank_if_due();
        assert_eq!(shared.pixels.lock().unwrap().data, [1, 2, 3, 4]);
        *shared.disabled.lock().unwrap() = Some(Instant::now() - DISABLE_GRACE);
        shared.blank_if_due();
        assert!(shared.pixels.lock().unwrap().data.is_empty());
    }

    #[test]
    fn a_paint_cannot_answer_a_later_update() {
        let s = Arc::new(Shared::default());
        s.hold.store(10_000, Ordering::Relaxed);
        let first = s.when_drawn();
        let painting = s.generation.load(Ordering::SeqCst);
        let second = s.when_drawn();
        s.drawn(painting);
        assert_eq!(s.waiting.lock().unwrap().len(), 1);
        assert!(async_io::block_on(futures_lite::future::poll_once(first)).is_some());
        s.drawn(painting + 1);
        assert!(async_io::block_on(futures_lite::future::poll_once(second)).is_some());
    }

    #[test]
    fn cache_serial_stays_with_the_published_resource() {
        let slot = Arc::new(Slot::default());
        let writer = slot.clone();
        let worker = std::thread::spawn(move || {
            for n in 1..=1000 {
                writer.replace(Some(n));
            }
        });
        loop {
            let (serial, value) = slot.snapshot();
            assert_eq!(value.as_deref().copied().unwrap_or(0), serial);
            if serial == 1000 {
                break;
            }
        }
        worker.join().unwrap();
        slot.replace(None);
        assert_eq!(slot.snapshot(), (1001, None));
    }

    /// An update is answered when the window has drawn it, and without a window that paints after the bound: a guest
    /// waiting for its buffer is never held longer. A reader that holds nothing (VNC) answers at once.
    #[test]
    fn an_update_is_answered_once_drawn_or_after_the_bound() {
        let s = Arc::new(Shared::default());
        let took = |s: &Arc<Shared>| {
            let t = Instant::now();
            async_io::block_on(s.when_drawn());
            t.elapsed()
        };
        assert!(took(&s) < Duration::from_millis(50));
        s.hold.store(60, Ordering::Relaxed);
        assert!(took(&s) >= Duration::from_millis(60));
        // drawn before the answer is awaited, as by a window told of the change: not missed
        s.hold.store(10_000, Ordering::Relaxed);
        let answer = s.when_drawn();
        s.drawn(s.generation.load(Ordering::SeqCst));
        let t = Instant::now();
        async_io::block_on(answer);
        assert!(t.elapsed() < Duration::from_secs(5));
        // a window that was painting gets longer, once: then it counts as not painting
        s.hold.store(5, Ordering::Relaxed);
        assert!(took(&s) >= Duration::from_millis(HOLD_PAINTING));
        assert!(!s.painting.load(Ordering::Relaxed));
        // nothing is kept for answers that went out by the bound
        s.hold.store(1, Ordering::Relaxed);
        for _ in 0..20 {
            took(&s);
        }
        assert!(s.waiting.lock().unwrap().len() <= 1);
    }
}
