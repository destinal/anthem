//! The machine's VNC sockets for a machine on QEMU's D-Bus display (screen=native), served by its run.
//!
//! QEMU's VNC cannot share a display that has GL (QEMU refuses `-vnc` beside `-display dbus,gl=on`), and with GL
//! its D-Bus display hands every client the picture as a dma-buf. So the run serves the sockets QEMU would have
//! (vnc.sock, vnc-1.sock ...) itself, for whoever wants pixels: a VNC viewer, `anthem screenshot`, a remote user
//! through a tunnel. It becomes a D-Bus display client only while a viewer is connected, and reads the dma-buf back
//! with the graphics card (glread.rs) only for a frame a viewer asked for and that changed: Anthem's own window,
//! which draws the dma-buf as it is, pays nothing for it.
//!
//! RFB 3.8 (also 3.7 and 3.3), no password (the sockets are the user's own files, as QEMU's were), raw encoding,
//! DesktopSize, the Cursor pseudo-encoding (the guest's pointer picture where it has a hardware cursor: that pointer is
//! no part of the picture, the viewer draws it), and QEMU's extended key event, which takes keys by their PC scancode
//! (Anthem's own client uses it); other clients' keys are taken by their X11 keysym on a US layout.

use crate::dbusdisplay::Screen;
use crate::qmp::{Endpoint, Listener, Stream};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const DESKTOP_SIZE: i32 = -223;
const EXT_KEY_EVENT: i32 = -258;
const CURSOR: i32 = -239;
/// rows compared together for what changed since the frame a viewer was sent last
const BAND: usize = 16;

/// The D-Bus display client of one head, while viewers are connected, and the frame read back last.
struct Head {
    find: Arc<dyn Fn() -> Option<Endpoint> + Send + Sync>,
    head: u32,
    render_node: Option<String>,
    inner: Mutex<HeadInner>,
}

#[derive(Default)]
struct HeadInner {
    viewers: usize,
    screen: Option<Arc<Screen>>,
    /// (generation, width, height, pixels) of the last frame read back: viewers asking for the same one share it
    last: Option<(u64, usize, usize, Arc<Vec<u8>>)>,
}

impl Head {
    fn join(&self) -> Arc<Screen> {
        let mut i = self.inner.lock().unwrap();
        i.viewers += 1;
        if i.screen.is_none() {
            let f = self.find.clone();
            i.screen = Some(Arc::new(Screen::open(move || f(), self.head, true, self.render_node.clone())));
        }
        i.screen.clone().unwrap()
    }

    fn leave(&self) {
        let mut i = self.inner.lock().unwrap();
        i.viewers = i.viewers.saturating_sub(1);
        if i.viewers == 0 {
            // (the last viewer went: QEMU is left with Anthem's window as its only listener)
            if let Some(s) = i.screen.take() {
                s.close();
            }
            i.last = None;
        }
    }

    /// the frame of this generation, read back once for all viewers
    fn frame(&self, s: &Screen, generation: u64) -> Option<(usize, usize, Arc<Vec<u8>>)> {
        if let Some((g, w, h, px)) = &self.inner.lock().unwrap().last {
            if *g == generation {
                return Some((*w, *h, px.clone()));
            }
        }
        let (w, h) = s.size();
        if w == 0 || h == 0 {
            return None;
        }
        let mut px = vec![0u8; w * h * 4];
        if !s.copy(&mut px) {
            return None;
        }
        let px = Arc::new(px);
        self.inner.lock().unwrap().last = Some((generation, w, h, px.clone()));
        Some((w, h, px))
    }
}

/// Serves `listener` (head `head`'s VNC socket) until `stop`, with the D-Bus display `find` names.
pub fn serve(
    listener: Listener,
    find: impl Fn() -> Option<Endpoint> + Send + Sync + 'static,
    head: u32,
    render_node: Option<String>,
    stop: Arc<AtomicBool>,
) {
    let head = Arc::new(Head { find: Arc::new(find), head, render_node, inner: Mutex::new(HeadInner::default()) });
    std::thread::spawn(move || {
        while !stop.load(Ordering::SeqCst) {
            let Ok(s) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            };
            let (h, st) = (head.clone(), stop.clone());
            std::thread::spawn(move || {
                let screen = h.join();
                let _ = viewer(s, &h, screen, &st);
                h.leave();
            });
        }
    });
}

/// How the viewer wants its pixels (SetPixelFormat): true colour only.
#[derive(Clone, Copy, PartialEq)]
struct Format {
    bytes: usize,
    big: bool,
    max: [u32; 3],
    shift: [u32; 3],
}

/// what the server offers: 32 bits a pixel, little-endian, red << 16 | green << 8 | blue (the frames' own layout)
const NATIVE: Format = Format { bytes: 4, big: false, max: [255, 255, 255], shift: [16, 8, 0] };

fn format_bytes() -> [u8; 16] {
    [32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0]
}

/// What the viewer has asked for, shared between the thread that reads its messages and the one that sends frames.
#[derive(Default)]
struct Asked {
    /// a FramebufferUpdateRequest is waiting: Some(incremental)
    update: Option<bool>,
    format: Option<Format>,
    desktop_size: bool,
    ext_key: bool,
    /// the viewer draws the pointer it is sent (Cursor pseudo-encoding)
    cursor: bool,
    /// QEMU's extended key event is to be announced (once, after SetEncodings asked for it)
    announce_ext_key: bool,
    gone: bool,
}

fn viewer(mut s: Box<dyn Stream>, head: &Head, screen: Arc<Screen>, stop: &AtomicBool) -> std::io::Result<()> {
    s.set_timeout(Some(Duration::from_secs(30)))?;
    s.write_all(b"RFB 003.008\n")?;
    let mut version = [0u8; 12];
    s.read_exact(&mut version)?;
    let minor = std::str::from_utf8(&version[8..11]).ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(3);
    if minor < 7 {
        s.write_all(&1u32.to_be_bytes())?;
    } else {
        s.write_all(&[1, 1])?;
        let mut kind = [0u8];
        s.read_exact(&mut kind)?;
        if kind != [1] {
            return Err(std::io::Error::other("viewer declined the offered security type"));
        }
        if minor >= 8 {
            s.write_all(&0u32.to_be_bytes())?;
        }
    }
    let mut shared = [0u8];
    s.read_exact(&mut shared)?;
    // the picture's size as the display has it (a moment for it to come, when the machine has just started)
    let until = Instant::now() + Duration::from_secs(5);
    let (mut w, mut h) = screen.size();
    while (w == 0 || h == 0) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(100));
        (w, h) = screen.size();
    }
    if w == 0 || h == 0 {
        (w, h) = (640, 480);
    }
    let name = b"anthem";
    let mut init = Vec::new();
    init.extend((w as u16).to_be_bytes());
    init.extend((h as u16).to_be_bytes());
    init.extend(format_bytes());
    init.extend((name.len() as u32).to_be_bytes());
    init.extend(name);
    s.write_all(&init)?;
    s.set_timeout(None)?;

    let asked = Arc::new((Mutex::new(Asked::default()), Condvar::new()));
    let reader = {
        let (asked, mut r, screen) = (asked.clone(), s.try_clone_box()?, screen.clone());
        std::thread::spawn(move || {
            let _ = messages(&mut *r, &screen, &asked);
            asked.0.lock().unwrap().gone = true;
            asked.1.notify_all();
        })
    };
    let result = frames(&mut *s, head, &screen, &asked, (w, h), stop);
    s.shutdown();
    let _ = reader.join();
    result
}

/// The viewer's messages, until it hangs up.
fn messages(r: &mut dyn Stream, screen: &Screen, asked: &(Mutex<Asked>, Condvar)) -> std::io::Result<()> {
    let mut held = 0u8;
    let mut b = [0u8; 20];
    loop {
        r.read_exact(&mut b[..1])?;
        match b[0] {
            0 => {
                r.read_exact(&mut b[..19])?;
                let f = &b[3..19];
                let fmt = Format {
                    bytes: (f[0] / 8).max(1) as usize,
                    big: f[2] != 0,
                    max: [
                        u16::from_be_bytes([f[4], f[5]]) as u32,
                        u16::from_be_bytes([f[6], f[7]]) as u32,
                        u16::from_be_bytes([f[8], f[9]]) as u32,
                    ],
                    shift: [f[10] as u32, f[11] as u32, f[12] as u32],
                };
                if f[3] == 0 || ![8, 16, 32].contains(&f[0]) || fmt.shift.iter().any(|&n| n >= u32::from(f[0])) {
                    return Err(std::io::Error::other("a palette or odd pixel size is not served"));
                }
                asked.0.lock().unwrap().format = Some(fmt);
            }
            2 => {
                r.read_exact(&mut b[..3])?;
                let n = u16::from_be_bytes([b[1], b[2]]) as usize;
                let mut e = vec![0u8; n * 4];
                r.read_exact(&mut e)?;
                let codes: Vec<i32> = e.chunks(4).map(|c| i32::from_be_bytes(c.try_into().unwrap())).collect();
                let mut a = asked.0.lock().unwrap();
                a.desktop_size = codes.contains(&DESKTOP_SIZE);
                a.cursor = codes.contains(&CURSOR);
                if codes.contains(&EXT_KEY_EVENT) && !a.ext_key {
                    a.ext_key = true;
                    a.announce_ext_key = true;
                }
            }
            3 => {
                r.read_exact(&mut b[..9])?;
                let mut a = asked.0.lock().unwrap();
                // (a full one asked while an incremental one waits: full)
                a.update = Some(a.update.unwrap_or(true) && b[0] != 0);
                asked.1.notify_all();
            }
            4 => {
                r.read_exact(&mut b[..7])?;
                let sym = u32::from_be_bytes(b[3..7].try_into().unwrap());
                if let Some(code) = keysym_to_evdev(sym).and_then(crate::rfb::evdev_to_scancode) {
                    screen.key_code(code, b[0] != 0);
                }
            }
            5 => {
                r.read_exact(&mut b[..5])?;
                let mask = b[0];
                let (x, y) = (u16::from_be_bytes([b[1], b[2]]) as i32, u16::from_be_bytes([b[3], b[4]]) as i32);
                screen.pointer(x, y, mask & 7);
                // a wheel notch is a press of button 4 (up) or 5 (down)
                for (bit, steps) in [(8u8, 1), (16, -1)] {
                    if mask & bit != 0 && held & bit == 0 {
                        screen.wheel(x, y, steps);
                    }
                }
                held = mask;
            }
            6 => {
                r.read_exact(&mut b[..7])?;
                let n = u32::from_be_bytes(b[3..7].try_into().unwrap()) as u64;
                std::io::copy(&mut r.take(n), &mut std::io::sink())?;
            }
            255 => {
                r.read_exact(&mut b[..1])?;
                match b[0] {
                    0 => {
                        r.read_exact(&mut b[..10])?;
                        let code = u32::from_be_bytes(b[6..10].try_into().unwrap());
                        screen.key_code(code, u16::from_be_bytes([b[0], b[1]]) != 0);
                    }
                    1 => {
                        // QEMU's audio messages: not served, but read whole
                        r.read_exact(&mut b[..2])?;
                        if u16::from_be_bytes([b[0], b[1]]) == 2 {
                            r.read_exact(&mut b[..6])?;
                        }
                    }
                    _ => return Err(std::io::Error::other("an unknown QEMU message")),
                }
            }
            _ => return Err(std::io::Error::other("an unknown message")),
        }
    }
}

/// Frames as the viewer asks for them, a changed one at most every 16 ms.
fn frames(
    s: &mut dyn Stream,
    head: &Head,
    screen: &Screen,
    asked: &(Mutex<Asked>, Condvar),
    mut size: (usize, usize),
    stop: &AtomicBool,
) -> std::io::Result<()> {
    let mut sent_generation = None;
    // (the pointer picture sent: its serial and whether it showed)
    let mut sent_cursor = (0u64, false);
    let mut shown: Vec<u8> = Vec::new();
    loop {
        let (incremental, fmt, desktop_size, announce, cursor) = {
            let mut a = asked.0.lock().unwrap();
            loop {
                if a.gone || stop.load(Ordering::SeqCst) {
                    return Ok(());
                }
                // (a full update at once; an incremental one when the picture changed or the key event is news)
                let ready = match a.update {
                    Some(false) => true,
                    Some(true) => {
                        a.announce_ext_key
                            || Some(screen.generation()) != sent_generation
                            || (a.cursor && cursor_now(screen) != sent_cursor)
                    }
                    None => false,
                };
                if ready {
                    break;
                }
                a = asked.1.wait_timeout(a, Duration::from_millis(16)).unwrap().0;
            }
            let inc = a.update.take().unwrap();
            let announce = std::mem::take(&mut a.announce_ext_key);
            (inc, a.format.unwrap_or(NATIVE), a.desktop_size, announce, a.cursor)
        };
        let generation = screen.generation();
        let mut rects: Vec<(usize, usize, usize, usize, i32)> = Vec::new();
        let frame = head.frame(screen, generation);
        let mut resized = false;
        if let Some((w, h, _)) = &frame {
            if (*w, *h) != size {
                if !desktop_size {
                    return Err(std::io::Error::other("the picture's size changed and the viewer cannot follow"));
                }
                size = (*w, *h);
                resized = true;
                shown.clear();
            }
        }
        if announce {
            rects.push((0, 0, 0, 0, EXT_KEY_EVENT));
        }
        // the guest's pointer picture, when it is news (or hidden: an empty one)
        let mut pointer = None;
        if cursor && (cursor_now(screen) != sent_cursor || !incremental) {
            let (serial, c, shows) = screen.cursor();
            if serial != 0 {
                sent_cursor = (serial, shows);
                match c.filter(|_| shows) {
                    Some(c) => {
                        rects.push((c.hot_x.max(0) as usize, c.hot_y.max(0) as usize, c.width as usize, c.height as usize, CURSOR));
                        pointer = Some(c);
                    }
                    None => rects.push((0, 0, 0, 0, CURSOR)),
                }
            }
        }
        let (w, h) = size;
        let px = frame.as_ref().map(|f| f.2.clone());
        if resized {
            // DesktopSize must end this update. Send new pixels on the
            // next request even if it is incremental and the guest is idle.
            rects.push((0, 0, w, h, DESKTOP_SIZE));
        } else if let Some(px) = &px {
            let full = !incremental || shown.len() != px.len();
            let mut y = 0;
            while y < h {
                let rows = BAND.min(h - y);
                let range = y * w * 4..(y + rows) * w * 4;
                if full || shown[range.clone()] != px[range] {
                    // (bands that changed next to each other go as one rectangle)
                    match rects.last_mut() {
                        Some(r) if r.4 == 0 && r.1 + r.3 == y => r.3 += rows,
                        _ => rects.push((0, y, w, rows, 0)),
                    }
                }
                y += rows;
            }
            if full {
                shown = px.to_vec();
            } else {
                shown.copy_from_slice(px);
            }
        } else if !incremental || (!shown.is_empty() && screen.size() == (0, 0)) {
            // A disabled display goes black even for incremental requests.
            // Forget the previous picture in case the same one returns.
            shown.clear();
            rects.push((0, 0, w, h, 0));
        }
        sent_generation = (!resized).then_some(generation);
        if rects.is_empty() {
            // (the generation went up with nothing new to see: answered when there is something)
            asked.0.lock().unwrap().update.get_or_insert(true);
            continue;
        }
        let mut out = Vec::with_capacity(16 + rects.iter().map(|r| r.2 * r.3 * fmt.bytes + 12).sum::<usize>());
        out.extend([0u8, 0]);
        out.extend((rects.len() as u16).to_be_bytes());
        for (x, y, rw, rh, enc) in rects {
            out.extend((x as u16).to_be_bytes());
            out.extend((y as u16).to_be_bytes());
            out.extend((rw as u16).to_be_bytes());
            out.extend((rh as u16).to_be_bytes());
            out.extend(enc.to_be_bytes());
            if enc == CURSOR {
                if let Some(c) = &pointer {
                    put_cursor(&mut out, c, fmt);
                }
                continue;
            }
            if enc != 0 {
                continue;
            }
            for row in y..y + rh {
                match &px {
                    Some(px) => put_row(&mut out, &px[(row * w + x) * 4..(row * w + x + rw) * 4], fmt),
                    None => out.resize(out.len() + rw * fmt.bytes, 0),
                }
            }
        }
        s.write_all(&out)?;
    }
}

/// The pointer picture now: its serial and whether it shows (0: the guest gave none).
fn cursor_now(screen: &Screen) -> (u64, bool) {
    let (serial, _, shows) = screen.cursor();
    // Serial zero never produces a cursor rectangle. Treat it as hidden
    // or an incremental request would stay ready and spin until CursorDefine.
    (serial, serial != 0 && shows)
}

/// A Cursor pseudo-encoding's data: the pixels in the viewer's format, then a mask of the opaque ones (a bit a pixel,
/// rows of whole bytes, the first pixel the highest bit).
fn put_cursor(out: &mut Vec<u8>, c: &crate::dbusdisplay::Cursor, fmt: Format) {
    let (w, h) = (c.width as usize, c.height as usize);
    for row in 0..h {
        put_row(out, &c.data[row * w * 4..(row + 1) * w * 4], fmt);
    }
    for row in 0..h {
        let mut bits = vec![0u8; w.div_ceil(8)];
        for x in 0..w {
            if c.data[(row * w + x) * 4 + 3] >= 128 {
                bits[x / 8] |= 0x80 >> (x % 8);
            }
        }
        out.extend(bits);
    }
}

/// One row of blue, green, red, nothing pixels in the viewer's format.
fn put_row(out: &mut Vec<u8>, row: &[u8], f: Format) {
    if f == NATIVE {
        out.extend_from_slice(row);
        return;
    }
    for p in row.chunks_exact(4) {
        let c = [p[2] as u32, p[1] as u32, p[0] as u32];
        let v = (0..3).fold(0u32, |v, i| v | ((c[i] * f.max[i] + 127) / 255) << f.shift[i]);
        match (f.bytes, f.big) {
            (4, false) => out.extend(v.to_le_bytes()),
            (4, true) => out.extend(v.to_be_bytes()),
            (2, false) => out.extend((v as u16).to_le_bytes()),
            (2, true) => out.extend((v as u16).to_be_bytes()),
            _ => out.push(v as u8),
        }
    }
}

/// The key (Linux's number) that makes an X11 keysym on a US keyboard; Shift is the viewer's own key event.
fn keysym_to_evdev(sym: u32) -> Option<u32> {
    const ROWS: [(&str, &str, u32); 4] = [
        ("1234567890-=", "!@#$%^&*()_+", 2),
        ("qwertyuiop[]", "QWERTYUIOP{}", 16),
        ("asdfghjkl;'`", "ASDFGHJKL:\"~", 30),
        ("zxcvbnm,./", "ZXCVBNM<>?", 44),
    ];
    if (0x20..0x7f).contains(&sym) {
        let c = sym as u8 as char;
        if c == ' ' {
            return Some(57);
        }
        if c == '\\' || c == '|' {
            return Some(43);
        }
        for (plain, shifted, first) in ROWS {
            if let Some(i) = plain.find(c).or_else(|| shifted.find(c)) {
                return Some(first + i as u32);
            }
        }
        return None;
    }
    Some(match sym {
        0xff08 => 14,                           // BackSpace
        0xff09 => 15,                           // Tab
        0xff0d => 28,                           // Return
        0xff1b => 1,                            // Escape
        0xffff => 111,                          // Delete
        0xff50 => 102,                          // Home
        0xff51 => 105,                          // Left
        0xff52 => 103,                          // Up
        0xff53 => 106,                          // Right
        0xff54 => 108,                          // Down
        0xff55 => 104,                          // Prior
        0xff56 => 109,                          // Next
        0xff57 => 107,                          // End
        0xff63 => 110,                          // Insert
        0xff8d => 96,                           // KP_Enter
        0xffbe..=0xffc7 => 59 + (sym - 0xffbe), // F1..F10
        0xffc8 => 87,                           // F11
        0xffc9 => 88,                           // F12
        0xffe1 => 42,                           // Shift_L
        0xffe2 => 54,                           // Shift_R
        0xffe3 => 29,                           // Control_L
        0xffe4 => 97,                           // Control_R
        0xffe5 => 58,                           // Caps_Lock
        0xffe7 | 0xffeb => 125,                 // Meta_L, Super_L: the guest's Command key
        0xffe8 | 0xffec => 126,                 // Meta_R, Super_R
        0xffe9 => 56,                           // Alt_L
        0xffea | 0xfe03 => 100,                 // Alt_R, ISO_Level3_Shift
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_cursor_yet_is_not_an_update() {
        let screen = Screen::open(|| None, 0, true, None);
        assert_eq!(cursor_now(&screen), (0, false));
    }

    #[test]
    fn resize_then_pixels_on_an_idle_screen() {
        use std::os::unix::net::UnixStream;
        let screen = Screen::open(|| None, 0, true, None);
        let head = Head {
            find: Arc::new(|| None),
            head: 0,
            render_node: None,
            inner: Mutex::new(HeadInner { last: Some((0, 2, 1, Arc::new(vec![7; 8]))), ..Default::default() }),
        };
        let asked = (Mutex::new(Asked { desktop_size: true, update: Some(false), ..Default::default() }), Condvar::new());
        let (mut client, mut server) = UnixStream::pair().unwrap();
        client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let stop = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| frames(&mut server, &head, &screen, &asked, (1, 1), &stop));
            let mut size = [0; 16];
            let first = client.read_exact(&mut size);
            asked.0.lock().unwrap().update = Some(true);
            asked.1.notify_all();
            let mut frame = [0; 24];
            let next = client.read_exact(&mut frame);
            asked.0.lock().unwrap().gone = true;
            asked.1.notify_all();
            worker.join().unwrap().unwrap();
            first.unwrap();
            next.unwrap();
            assert_eq!(size[3], 1);
            assert_eq!(size[12..], DESKTOP_SIZE.to_be_bytes());
            assert_eq!(frame[12..16], [0; 4]);
            assert_eq!(frame[16..], [7; 8]);
        });
    }

    #[test]
    fn keys_by_symbol() {
        assert_eq!(keysym_to_evdev('a' as u32), Some(30));
        assert_eq!(keysym_to_evdev('A' as u32), Some(30));
        assert_eq!(keysym_to_evdev('!' as u32), Some(2));
        assert_eq!(keysym_to_evdev('0' as u32), Some(11));
        assert_eq!(keysym_to_evdev('/' as u32), Some(53));
        assert_eq!(keysym_to_evdev('"' as u32), Some(40));
        assert_eq!(keysym_to_evdev('`' as u32), Some(41));
        assert_eq!(keysym_to_evdev(0xffc9), Some(88));
        assert_eq!(keysym_to_evdev(0xffbe), Some(59));
        assert_eq!(keysym_to_evdev(0x1234), None);
    }

    /// The pointer picture as RFB's Cursor pseudo-encoding: pixels, then the mask of opaque ones.
    #[test]
    fn a_pointer_picture() {
        // 9 x 2: opaque where x is even, the second row all transparent
        let mut data = Vec::new();
        for y in 0..2 {
            for x in 0..9u8 {
                data.extend([x, 1, 2, if y == 0 && x % 2 == 0 { 255 } else { 0 }]);
            }
        }
        let c = crate::dbusdisplay::Cursor { width: 9, height: 2, hot_x: 1, hot_y: 1, data };
        let mut out = Vec::new();
        put_cursor(&mut out, &c, NATIVE);
        assert_eq!(out.len(), 9 * 2 * 4 + 2 * 2);
        assert_eq!(&out[..4], &[0, 1, 2, 255]);
        assert_eq!(&out[72..], &[0b1010_1010, 0b1000_0000, 0, 0]);
    }

    #[test]
    fn pixels_in_another_format() {
        let mut out = Vec::new();
        // blue 0x10, green 0x20, red 0xff as red-green-blue 5-6-5, little-endian
        put_row(&mut out, &[0x10, 0x20, 0xff, 0], Format { bytes: 2, big: false, max: [31, 63, 31], shift: [11, 5, 0] });
        let v = u16::from_le_bytes([out[0], out[1]]);
        assert_eq!((v >> 11, (v >> 5) & 63, v & 31), (31, 8, 2));
        out.clear();
        put_row(&mut out, &[1, 2, 3, 0], NATIVE);
        assert_eq!(out, [1, 2, 3, 0]);
    }
}
