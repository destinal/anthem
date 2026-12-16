//! The machine's screen, live: a small client for the display server of the machine's QEMU (the
//! RFB protocol, as VNC speaks it, on a socket in the run folder: nothing of it is on a network),
//! with the pointer and the keyboard sent back.
//!
//! Keys are sent as the keys they are, not as the characters they make: QEMU's extended key event
//! carries the key's scancode, so the guest's own keyboard layout decides what a key types, as
//! with a real keyboard. A server that does not offer it gets the protocol's plain key events.

use crate::qmp::{Endpoint, Stream};
use anyhow::{bail, Result};
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Frame {
    width: usize,
    height: usize,
    /// 4 bytes a pixel: blue, green, red, nothing (what Qt calls RGB32 on a little-endian machine)
    pixels: Vec<u8>,
}

pub struct Screen {
    frame: Arc<Mutex<Frame>>,
    /// goes up with every change of the picture
    generation: Arc<AtomicU64>,
    connected: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    /// the server takes extended key events (scancodes)
    scancodes: Arc<AtomicBool>,
    out: Arc<Mutex<Option<Box<dyn Stream>>>>,
}

/// The pointer's buttons, as bits (`Screen::pointer`).
pub const LEFT: u8 = 1;
pub const MIDDLE: u8 = 2;
pub const RIGHT: u8 = 4;

/// The pseudo-encoding by which QEMU offers its extended key event.
const EXT_KEY_EVENT: i32 = -258;

/// A key's number as Linux names keys (evdev: KEY_A is 30) to the number QEMU's extended key event
/// wants: the PC keyboard's scancode, with 0x80 set for the keys that send an e0 prefix. The first
/// 88 are the same; the rest are the keys added around the main block.
pub fn evdev_to_scancode(code: u32) -> Option<u32> {
    Some(match code {
        1..=88 => code,
        96 => 0x9c,  // keypad Enter
        97 => 0x9d,  // right Ctrl
        98 => 0xb5,  // keypad /
        99 => 0xb7,  // Print Screen
        100 => 0xb8, // right Alt
        102 => 0xc7, // Home
        103 => 0xc8, // Up
        104 => 0xc9, // Page Up
        105 => 0xcb, // Left
        106 => 0xcd, // Right
        107 => 0xcf, // End
        108 => 0xd0, // Down
        109 => 0xd1, // Page Down
        110 => 0xd2, // Insert
        111 => 0xd3, // Delete
        113 => 0xa0, // Mute
        114 => 0xae, // Volume down
        115 => 0xb0, // Volume up
        119 => 0xc6, // Pause
        125 => 0xdb, // left Meta (macOS: Command)
        126 => 0xdc, // right Meta
        127 => 0xdd, // Menu
        _ => return None,
    })
}

fn read_exact(s: &mut dyn Stream, n: usize) -> std::io::Result<Vec<u8>> {
    let mut b = vec![0u8; n];
    s.read_exact(&mut b)?;
    Ok(b)
}

fn u16be(b: &[u8]) -> usize {
    u16::from_be_bytes([b[0], b[1]]) as usize
}

fn request(s: &mut dyn Write, incremental: bool, w: usize, h: usize) -> std::io::Result<()> {
    let mut m = vec![3u8, incremental as u8, 0, 0, 0, 0];
    m.extend((w as u16).to_be_bytes());
    m.extend((h as u16).to_be_bytes());
    s.write_all(&m)
}

fn session(mut s: Box<dyn Stream>, sc: &Screen) -> Result<()> {
    s.set_timeout(Some(Duration::from_secs(5)))?;
    let version = read_exact(&mut *s, 12)?;
    if &version[..4] != b"RFB " {
        bail!("not a display server");
    }
    s.write_all(b"RFB 003.008\n")?;
    let n = read_exact(&mut *s, 1)?[0] as usize;
    if n == 0 {
        bail!("the display server refused");
    }
    let kinds = read_exact(&mut *s, n)?;
    if !kinds.contains(&1) {
        bail!("the display server wants a password");
    }
    s.write_all(&[1])?;
    if read_exact(&mut *s, 4)? != [0, 0, 0, 0] {
        bail!("the display server refused");
    }
    s.write_all(&[1])?; // shared: other viewers may stay
    let init = read_exact(&mut *s, 24)?;
    let (mut w, mut h) = (u16be(&init[0..]), u16be(&init[2..]));
    let name = u32::from_be_bytes(init[20..24].try_into().unwrap()) as usize;
    read_exact(&mut *s, name.min(4096))?;
    // 32 bits a pixel, little-endian, red << 16 | green << 8 | blue
    s.write_all(&[0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0])?;
    // encodings: raw, "the screen changed its size", and QEMU's extended key event
    let mut encodings = vec![2u8, 0, 0, 3, 0, 0, 0, 0];
    encodings.extend((-223i32).to_be_bytes());
    encodings.extend(EXT_KEY_EVENT.to_be_bytes());
    s.write_all(&encodings)?;
    {
        let mut f = sc.frame.lock().unwrap();
        *f = Frame { width: w, height: h, pixels: vec![0; w * h * 4] };
    }
    request(&mut *s, false, w, h)?;
    *sc.out.lock().unwrap() = Some(s.try_clone_box()?);
    sc.connected.store(true, Ordering::SeqCst);
    s.set_timeout(None)?;
    loop {
        let kind = read_exact(&mut *s, 1)?[0];
        if sc.closed.load(Ordering::SeqCst) {
            return Ok(());
        }
        match kind {
            0 => {
                let head = read_exact(&mut *s, 3)?;
                let mut resized = false;
                for _ in 0..u16be(&head[1..]) {
                    let r = read_exact(&mut *s, 12)?;
                    let (x, y, rw, rh) = (u16be(&r[0..]), u16be(&r[2..]), u16be(&r[4..]), u16be(&r[6..]));
                    let encoding = i32::from_be_bytes(r[8..12].try_into().unwrap());
                    if encoding == -223 {
                        (w, h) = (rw, rh);
                        *sc.frame.lock().unwrap() = Frame { width: w, height: h, pixels: vec![0; w * h * 4] };
                        resized = true;
                        continue;
                    }
                    if encoding == EXT_KEY_EVENT {
                        sc.scancodes.store(true, Ordering::SeqCst);
                        continue;
                    }
                    if encoding != 0 {
                        bail!("the display server sent a picture this program cannot read");
                    }
                    let data = read_exact(&mut *s, rw * rh * 4)?;
                    let mut f = sc.frame.lock().unwrap();
                    if x + rw <= f.width && y + rh <= f.height {
                        let fw = f.width;
                        for row in 0..rh {
                            let at = ((y + row) * fw + x) * 4;
                            f.pixels[at..at + rw * 4].copy_from_slice(&data[row * rw * 4..(row + 1) * rw * 4]);
                        }
                    }
                }
                sc.generation.fetch_add(1, Ordering::SeqCst);
                let mut out = sc.out.lock().unwrap();
                if let Some(o) = out.as_mut() {
                    request(o, !resized, w, h)?;
                }
            }
            1 => {
                let head = read_exact(&mut *s, 5)?;
                read_exact(&mut *s, u16be(&head[3..]) * 6)?;
            }
            2 => {}
            3 => {
                let head = read_exact(&mut *s, 7)?;
                let n = u32::from_be_bytes(head[3..7].try_into().unwrap()) as usize;
                read_exact(&mut *s, n.min(1 << 20))?;
            }
            other => bail!("the display server said something unknown ({other})"),
        }
    }
}

impl Screen {
    /// Watches the screen behind `at` from now on, on a thread of its own; while the machine
    /// is not running it keeps trying.
    pub fn open(find: impl Fn() -> Option<Endpoint> + Send + 'static) -> Screen {
        let sc = Screen {
            frame: Default::default(),
            generation: Default::default(),
            connected: Default::default(),
            closed: Default::default(),
            scancodes: Default::default(),
            out: Default::default(),
        };
        let me = Screen {
            frame: sc.frame.clone(),
            generation: sc.generation.clone(),
            connected: sc.connected.clone(),
            closed: sc.closed.clone(),
            scancodes: sc.scancodes.clone(),
            out: sc.out.clone(),
        };
        std::thread::spawn(move || {
            while !me.closed.load(Ordering::SeqCst) {
                if let Some(Ok(s)) = find().map(|e| e.connect()) {
                    let _ = session(s, &me);
                    me.connected.store(false, Ordering::SeqCst);
                    me.scancodes.store(false, Ordering::SeqCst);
                    *me.out.lock().unwrap() = None;
                    me.generation.fetch_add(1, Ordering::SeqCst);
                }
                std::thread::sleep(Duration::from_millis(400));
            }
        });
        sc
    }

    pub fn connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// (width, height)
    pub fn size(&self) -> (usize, usize) {
        let f = self.frame.lock().unwrap();
        (f.width, f.height)
    }

    /// Copies the picture into `to` (width * height * 4 bytes); false if it does not fit.
    pub fn copy(&self, to: &mut [u8]) -> bool {
        let f = self.frame.lock().unwrap();
        if to.len() < f.pixels.len() {
            return false;
        }
        to[..f.pixels.len()].copy_from_slice(&f.pixels);
        true
    }

    /// The pointer at x, y (in the picture's pixels) with these buttons held (LEFT | MIDDLE | RIGHT).
    pub fn pointer(&self, x: i32, y: i32, buttons: u8) {
        let (w, h) = self.size();
        let x = x.clamp(0, w.saturating_sub(1) as i32) as u16;
        let y = y.clamp(0, h.saturating_sub(1) as i32) as u16;
        let mut m = vec![5u8, buttons & (LEFT | MIDDLE | RIGHT)];
        m.extend(x.to_be_bytes());
        m.extend(y.to_be_bytes());
        if let Some(o) = self.out.lock().unwrap().as_mut() {
            let _ = o.write_all(&m);
        }
    }

    /// A key pressed or let go: `evdev` is the key's number as Linux names keys (what a window
    /// system on Linux reports, less 8), `keysym` the X11 symbol it makes here, for a server
    /// without extended key events. False: nothing was sent (no such key, or no server).
    pub fn key(&self, evdev: u32, keysym: u32, down: bool) -> bool {
        let mut m = Vec::new();
        match evdev_to_scancode(evdev).filter(|_| self.scancodes.load(Ordering::SeqCst)) {
            Some(code) => {
                m.extend([255u8, 0]);
                m.extend((down as u16).to_be_bytes());
                m.extend(keysym.to_be_bytes());
                m.extend(code.to_be_bytes());
            }
            None if keysym != 0 => {
                m.extend([4u8, down as u8, 0, 0]);
                m.extend(keysym.to_be_bytes());
            }
            None => return false,
        }
        match self.out.lock().unwrap().as_mut() {
            Some(o) => o.write_all(&m).is_ok(),
            None => false,
        }
    }

    /// The mouse wheel turned at x, y: `steps` notches, up if above zero. In this protocol a
    /// notch is a press and release of button 4 or 5.
    pub fn wheel(&self, x: i32, y: i32, steps: i32) {
        let (w, h) = self.size();
        let x = (x.clamp(0, w.saturating_sub(1) as i32) as u16).to_be_bytes();
        let y = (y.clamp(0, h.saturating_sub(1) as i32) as u16).to_be_bytes();
        let mut m = Vec::new();
        for _ in 0..steps.unsigned_abs().min(16) {
            for mask in [if steps > 0 { 8u8 } else { 16 }, 0] {
                m.extend([5u8, mask]);
                m.extend(x);
                m.extend(y);
            }
        }
        if let Some(o) = self.out.lock().unwrap().as_mut() {
            let _ = o.write_all(&m);
        }
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        if let Some(o) = self.out.lock().unwrap().as_ref() {
            o.shutdown();
        }
    }
}

/// One picture of the screen behind `find` as it is now: (width, height, 4 bytes a pixel: blue, green, red,
/// nothing). For a display QEMU cannot screendump: with gpu=virtio-3d the frames are GL textures, which a QEMU
/// without screendump of GL scanouts (destinal/anthem-qemu 7ebf2acc) reads back for VNC only ("no surface").
pub fn grab(find: impl Fn() -> Option<Endpoint> + Send + 'static, timeout: Duration) -> Result<(usize, usize, Vec<u8>)> {
    let sc = Screen::open(find);
    let until = Instant::now() + timeout;
    while !(sc.connected() && sc.generation() > 0) {
        if Instant::now() > until {
            sc.close();
            bail!("the display's VNC socket gave no picture within {} seconds (is the machine running?)", timeout.as_secs());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    // (a first picture can come in more than one update, a change of size first)
    std::thread::sleep(Duration::from_millis(300));
    let (w, h) = sc.size();
    let mut pixels = vec![0; w * h * 4];
    let copied = sc.copy(&mut pixels);
    sc.close();
    if !copied {
        bail!("the display changed its size while it was read: try again");
    }
    Ok((w, h, pixels))
}

/// A picture from `grab` as a PPM file (what QEMU's screendump writes).
pub fn ppm(w: usize, h: usize, pixels: &[u8]) -> Vec<u8> {
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    out.reserve(w * h * 3);
    for p in pixels.chunks_exact(4).take(w * h) {
        out.extend([p[2], p[1], p[0]]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_as_qemu_numbers_them() {
        assert_eq!(evdev_to_scancode(30), Some(30)); // A
        assert_eq!(evdev_to_scancode(28), Some(28)); // Enter
        assert_eq!(evdev_to_scancode(103), Some(0xc8)); // Up
        assert_eq!(evdev_to_scancode(125), Some(0xdb)); // left Meta
        assert_eq!(evdev_to_scancode(0), None);
        assert_eq!(evdev_to_scancode(240), None);
    }

    #[test]
    fn a_picture_as_ppm() {
        // two pixels: red, then blue (stored blue, green, red, nothing)
        assert_eq!(ppm(2, 1, &[0, 0, 255, 0, 255, 0, 0, 0]), b"P6\n2 1\n255\n\xff\0\0\0\0\xff".to_vec());
    }
}
