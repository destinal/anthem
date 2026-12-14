//! `anthem console ID` and `anthem adb ID`: a port of a running machine in the user's own
//! terminal - the kernel's serial console, or a root shell through the guest's adb daemon.
//!
//! The user's terminal is put into raw mode and is the terminal: what the port says is written
//! to it as it comes. Keys are read as events (crossterm: the same on Linux, macOS and Windows)
//! and sent as a terminal sends them; for that, and to answer what a program on the port asks
//! its terminal, the library's terminal (`term::Engine`) follows along at the same size.

use anthem_core::machine::Machine;
use anthem_core::term::{self, Attach, Engine};
use anyhow::{bail, Context, Result};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use std::io::{IsTerminal, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The key that leaves: Ctrl-] (as telnet has it).
const LEAVE: &str = "Ctrl-]";

/// Puts the user's terminal back as it was, however this ends.
struct Raw;

impl Drop for Raw {
    fn drop(&mut self) {
        let mut out = std::io::stdout();
        // out of a full-screen program's screen, colours off, the cursor shown
        let _ = out.write_all(b"\x1b[?1049l\x1b[0m\x1b[?25h\x1b[?1l\x1b>");
        let _ = crossterm::execute!(out, event::DisableBracketedPaste);
        let _ = crossterm::terminal::disable_raw_mode();
        let _ = out.write_all(b"\r\n");
        let _ = out.flush();
    }
}

fn key(code: KeyCode) -> Option<(u32, u32)> {
    Some(match code {
        KeyCode::Enter => (term::KEY_ENTER, 0),
        KeyCode::Tab => (term::KEY_TAB, 0),
        KeyCode::BackTab => (term::KEY_BACKTAB, 0),
        KeyCode::Backspace => (term::KEY_BACKSPACE, 0),
        KeyCode::Esc => (term::KEY_ESCAPE, 0),
        KeyCode::Up => (term::KEY_UP, 0),
        KeyCode::Down => (term::KEY_DOWN, 0),
        KeyCode::Right => (term::KEY_RIGHT, 0),
        KeyCode::Left => (term::KEY_LEFT, 0),
        KeyCode::Home => (term::KEY_HOME, 0),
        KeyCode::End => (term::KEY_END, 0),
        KeyCode::PageUp => (term::KEY_PAGE_UP, 0),
        KeyCode::PageDown => (term::KEY_PAGE_DOWN, 0),
        KeyCode::Insert => (term::KEY_INSERT, 0),
        KeyCode::Delete => (term::KEY_DELETE, 0),
        KeyCode::F(n) if (1..=12).contains(&n) => (term::KEY_F0 + n as u32, 0),
        KeyCode::Char(c) => (0, c as u32),
        _ => return None,
    })
}

/// `which`: `term::CONSOLE` or `term::ADB`.
pub fn run(m: &Machine, which: &str) -> Result<()> {
    let have = term::terminals(m);
    let Some((which, _)) = have.iter().find(|(id, _)| *id == which) else {
        bail!(
            "this machine has no \"{which}\" (it has: {}; adb is its setting adb=on)",
            have.iter().map(|(id, _)| *id).collect::<Vec<_>>().join(", ")
        );
    };
    let name = m.name();
    // "adb": not a port of QEMU's but a shell through the guest's adb daemon
    let through_adb = *which == term::ADB;
    // (said before the port is taken: a script gets its answer and the port stays free)
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        bail!(
            "this needs a terminal to show it in ({})",
            if through_adb {
                "anthem adb ID COMMAND runs one command without one"
            } else {
                "anthem logs ID shows the console's last words without one"
            }
        );
    }
    let attached = if through_adb {
        // (in the shell protocol where the daemon has it: this terminal's size is told, the end is an exit status)
        let s = anthem_core::adb::Connection::to(m).and_then(|c| c.shell())?;
        Attach::Open(s, None)
    } else {
        term::attach(m, which, &format!("anthem console in a terminal (process {})", std::process::id()))
    };
    let port = match attached {
        Attach::Open(s, hold) => (s, hold),
        Attach::Held(who) => bail!("the {which} of \"{name}\" is in use by {who}: QEMU serves one terminal at a time on a port"),
        Attach::Off => bail!("\"{name}\" is not running"),
    };
    let (cols, rows) = crossterm::terminal::size().context("this is not a terminal")?;
    port.0.window(rows, cols);
    if through_adb {
        println!("A root shell on \"{name}\", through adb. {LEAVE} leaves; the machine keeps running.");
    } else {
        println!("The kernel's console of \"{name}\". {LEAVE} leaves; the machine keeps running.");
    }
    crossterm::terminal::enable_raw_mode().context("this is not a terminal")?;
    let raw = Raw;
    let mut out = std::io::stdout();
    let _ = crossterm::execute!(out, event::EnableBracketedPaste);
    // an empty screen, so that the library's terminal and this one show the same; then the port's last words
    let engine = Arc::new(Mutex::new(Engine::new(rows, cols)));
    let before = term::tail(&term::log_file(m, which), 16 * 1024);
    out.write_all(b"\x1b[2J\x1b[H")?;
    out.write_all(&before)?;
    out.flush()?;
    engine.lock().unwrap().replay(&before);

    let gone = Arc::new(AtomicBool::new(false));
    let to_port = Arc::new(Mutex::new(port.0.try_clone_box()?));
    {
        let (engine, gone, to_port) = (engine.clone(), gone.clone(), to_port.clone());
        let mut from = port.0.try_clone_box()?;
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            let mut out = std::io::stdout();
            loop {
                let n = match from.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                if out.write_all(&buf[..n]).and_then(|_| out.flush()).is_err() {
                    break;
                }
                let answers = engine.lock().unwrap().feed(&buf[..n]);
                if !answers.is_empty() && to_port.lock().unwrap().write_all(&answers).is_err() {
                    break;
                }
            }
            gone.store(true, Ordering::SeqCst);
        });
    }
    let send = |bytes: Vec<u8>| -> bool { bytes.is_empty() || to_port.lock().unwrap().write_all(&bytes).is_ok() };
    let mut left = false;
    while !gone.load(Ordering::SeqCst) {
        if !event::poll(Duration::from_millis(100)).unwrap_or(false) {
            continue;
        }
        // (what cannot be read as an event - an answer of this terminal's to the port's question - is passed over)
        let Ok(ev) = event::read() else { continue };
        let ok = match ev {
            Event::Key(k) if k.kind != KeyEventKind::Release => {
                let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
                // Ctrl-] is the byte 0x1d, which a terminal also sends for Ctrl-5
                if ctrl && matches!(k.code, KeyCode::Char(']' | '5')) {
                    left = true;
                    break;
                }
                let mut mods = 0;
                if ctrl {
                    mods |= term::CTRL;
                }
                if k.modifiers.contains(KeyModifiers::ALT) {
                    mods |= term::ALT;
                }
                // (a shifted character comes as that character)
                if k.modifiers.contains(KeyModifiers::SHIFT) && !matches!(k.code, KeyCode::Char(_)) {
                    mods |= term::SHIFT;
                }
                match key(k.code) {
                    Some((key, ch)) => send(engine.lock().unwrap().key(key, ch, mods)),
                    None => true,
                }
            }
            Event::Paste(text) => send(engine.lock().unwrap().paste(&text)),
            Event::Resize(cols, rows) => {
                engine.lock().unwrap().resize(rows, cols);
                to_port.lock().unwrap().window(rows, cols);
                true
            }
            _ => true,
        };
        if !ok {
            break;
        }
    }
    let status = port.0.exit_status().map(|s| format!(" (exit status {s})")).unwrap_or_default();
    port.0.shutdown();
    drop(raw);
    drop(port);
    println!(
        "{}",
        if left && through_adb {
            format!("Left the shell on \"{name}\"; the machine keeps running.")
        } else if left {
            format!("Left the {which} of \"{name}\"; the machine keeps running.")
        } else if through_adb {
            format!("The shell on \"{name}\" ended{status}.")
        } else {
            format!("The {which} of \"{name}\" closed: the machine was switched off.")
        }
    );
    Ok(())
}
