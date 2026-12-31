//! Talking to the emulators: where their sockets are, and QEMU's machine protocol on them.
//!
//! On Unix an emulator's sockets are files in the machine's run directory. Windows has no such
//! thing that both QEMU and this program can use, so there they are ports on 127.0.0.1, written
//! down in the run directory's endpoints.json.

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum Endpoint {
    Unix(PathBuf),
    Tcp(u16),
}

pub trait Stream: Read + Write + Send {
    fn try_clone_box(&self) -> std::io::Result<Box<dyn Stream>>;
    fn set_timeout(&self, t: Option<Duration>) -> std::io::Result<()>;
    fn shutdown(&self);
    /// Tells the far end the size of the terminal its output is shown on, where it can be told
    /// (adb's shell protocol); nothing elsewhere (a serial line).
    fn window(&self, _rows: u16, _cols: u16) {}
    /// How the program at the far end ended, where that is told (adb's shell protocol), once it did.
    fn exit_status(&self) -> Option<i32> {
        None
    }
    /// Sends the bytes with an open file along (SCM_RIGHTS), where the stream can.
    #[cfg(unix)]
    fn send_file(&self, _bytes: &[u8], _file: std::os::fd::BorrowedFd) -> std::io::Result<()> {
        Err(std::io::Error::other("no open file can be sent over this connection"))
    }
}

impl Stream for TcpStream {
    fn try_clone_box(&self) -> std::io::Result<Box<dyn Stream>> {
        Ok(Box::new(self.try_clone()?))
    }
    fn set_timeout(&self, t: Option<Duration>) -> std::io::Result<()> {
        self.set_read_timeout(t)?;
        self.set_write_timeout(t)
    }
    fn shutdown(&self) {
        let _ = TcpStream::shutdown(self, std::net::Shutdown::Both);
    }
}

#[cfg(unix)]
impl Stream for std::os::unix::net::UnixStream {
    fn try_clone_box(&self) -> std::io::Result<Box<dyn Stream>> {
        Ok(Box::new(self.try_clone()?))
    }
    fn set_timeout(&self, t: Option<Duration>) -> std::io::Result<()> {
        self.set_read_timeout(t)?;
        self.set_write_timeout(t)
    }
    fn shutdown(&self) {
        let _ = std::os::unix::net::UnixStream::shutdown(self, std::net::Shutdown::Both);
    }
    fn send_file(&self, bytes: &[u8], file: std::os::fd::BorrowedFd) -> std::io::Result<()> {
        use std::os::fd::AsRawFd;
        // (aligned as cmsghdr wants it; room for one descriptor)
        let mut control = [0u64; 8];
        let mut iov = libc::iovec { iov_base: bytes.as_ptr() as *mut _, iov_len: bytes.len() };
        // SAFETY: every pointer in msg is to a local that outlives the call, and CMSG_* stay within control's 64 bytes.
        let sent = unsafe {
            let mut msg: libc::msghdr = std::mem::zeroed();
            msg.msg_iov = &mut iov;
            msg.msg_iovlen = 1;
            msg.msg_control = control.as_mut_ptr().cast();
            msg.msg_controllen = libc::CMSG_SPACE(4) as _;
            let c = libc::CMSG_FIRSTHDR(&msg);
            (*c).cmsg_level = libc::SOL_SOCKET;
            (*c).cmsg_type = libc::SCM_RIGHTS;
            (*c).cmsg_len = libc::CMSG_LEN(4) as _;
            std::ptr::write_unaligned(libc::CMSG_DATA(c).cast::<libc::c_int>(), file.as_raw_fd());
            libc::sendmsg(self.as_raw_fd(), &msg, 0)
        };
        match sent {
            n if n < 0 => Err(std::io::Error::last_os_error()),
            n if n as usize == bytes.len() => Ok(()),
            _ => Err(std::io::Error::other("sent in part only")),
        }
    }
}

pub enum Listener {
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixListener),
    Tcp(TcpListener),
}

impl Listener {
    pub fn accept(&self) -> std::io::Result<Box<dyn Stream>> {
        match self {
            #[cfg(unix)]
            Listener::Unix(l) => Ok(Box::new(l.accept()?.0)),
            Listener::Tcp(l) => {
                let s = l.accept()?.0;
                let _ = s.set_nodelay(true);
                Ok(Box::new(s))
            }
        }
    }
}

impl Endpoint {
    pub fn connect(&self) -> std::io::Result<Box<dyn Stream>> {
        match self {
            #[cfg(unix)]
            Endpoint::Unix(p) => Ok(Box::new(std::os::unix::net::UnixStream::connect(p)?)),
            #[cfg(not(unix))]
            Endpoint::Unix(_) => Err(std::io::Error::other("no Unix sockets here")),
            Endpoint::Tcp(port) => {
                let s = TcpStream::connect_timeout(&([127, 0, 0, 1], *port).into(), Duration::from_secs(2))?;
                let _ = s.set_nodelay(true);
                Ok(Box::new(s))
            }
        }
    }

    pub fn listen(&self) -> std::io::Result<Listener> {
        match self {
            #[cfg(unix)]
            Endpoint::Unix(p) => {
                let _ = std::fs::remove_file(p);
                Ok(Listener::Unix(std::os::unix::net::UnixListener::bind(p)?))
            }
            #[cfg(not(unix))]
            Endpoint::Unix(_) => Err(std::io::Error::other("no Unix sockets here")),
            Endpoint::Tcp(port) => Ok(Listener::Tcp(TcpListener::bind(("127.0.0.1", *port))?)),
        }
    }

    /// As QEMU wants it for a character device or monitor it serves ("unix:x.sock,server=on,wait=off").
    /// Unix sockets are named relative to the run directory, where the emulators are started:
    /// socket paths must stay short.
    pub fn qemu_server(&self) -> String {
        format!("{},server=on,wait=off", self.qemu_client())
    }

    pub fn qemu_client(&self) -> String {
        match self {
            Endpoint::Unix(p) => format!("unix:{}", p.file_name().unwrap_or_default().to_string_lossy()),
            // (nodelay: a serial port's bytes go out as they are written. Without it Windows holds
            // every write after the first back until the other end has acknowledged that one - up
            // to tens of milliseconds, on Klipper's line to a chip, where a deadline is 25.)
            Endpoint::Tcp(port) => format!("tcp:127.0.0.1:{port},nodelay=on"),
        }
    }

    /// As a character device of QEMU's that connects to it, and again by itself after
    /// `reconnect_ms` when the other end went away ("-chardev ...", then "-serial chardev:ID").
    pub fn qemu_chardev(&self, id: &str, reconnect_ms: u64) -> String {
        match self {
            Endpoint::Unix(p) => {
                format!("socket,id={id},path={},reconnect-ms={reconnect_ms}", p.file_name().unwrap_or_default().to_string_lossy())
            }
            Endpoint::Tcp(port) => format!("socket,id={id},host=127.0.0.1,port={port},nodelay=on,reconnect-ms={reconnect_ms}"),
        }
    }

    /// As a character device of QEMU's that serves it to one client at a time ("-chardev ...").
    pub fn qemu_chardev_server(&self, id: &str) -> String {
        match self {
            Endpoint::Unix(p) => format!("socket,id={id},path={},server=on,wait=off", p.file_name().unwrap_or_default().to_string_lossy()),
            Endpoint::Tcp(port) => format!("socket,id={id},host=127.0.0.1,port={port},nodelay=on,server=on,wait=off"),
        }
    }

    /// As a character device of QEMU's that serves it to one client at a time and writes down
    /// in `log` (a file in the run directory) everything sent to it, with a client or without:
    /// a serial port one can attach a terminal to ("-chardev ...", then "-serial chardev:ID").
    pub fn qemu_logged_server(&self, id: &str, log: &str) -> String {
        match self {
            Endpoint::Unix(p) => {
                format!("socket,id={id},path={},server=on,wait=off,logfile={log}", p.file_name().unwrap_or_default().to_string_lossy())
            }
            Endpoint::Tcp(port) => format!("socket,id={id},host=127.0.0.1,port={port},nodelay=on,server=on,wait=off,logfile={log}"),
        }
    }

    pub fn exists(&self) -> bool {
        match self {
            Endpoint::Unix(p) => p.exists(),
            Endpoint::Tcp(_) => true,
        }
    }
}

/// The sockets of one started machine.
pub struct Endpoints {
    run: PathBuf,
    ports: serde_json::Map<String, Value>,
}

impl Endpoints {
    /// For a start: on Windows, free ports are chosen as names are asked for and `save` writes them down.
    pub fn new(run: &Path) -> Endpoints {
        Endpoints { run: run.to_path_buf(), ports: Default::default() }
    }

    /// The run folder the endpoints are in.
    pub fn run_dir(&self) -> &Path {
        &self.run
    }

    /// Of a machine that was started.
    pub fn load(run: &Path) -> Endpoints {
        let ports = std::fs::read(run.join("endpoints.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        Endpoints { run: run.to_path_buf(), ports: ports.and_then(|v| v.as_object().cloned()).unwrap_or_default() }
    }

    pub fn get(&mut self, name: &str) -> Endpoint {
        if cfg!(unix) {
            return Endpoint::Unix(self.run.join(format!("{name}.sock")));
        }
        if let Some(p) = self.ports.get(name).and_then(Value::as_u64) {
            return Endpoint::Tcp(p as u16);
        }
        let port = free_port(if name == "vnc" { 5900 } else { 0 });
        self.ports.insert(name.to_string(), json!(port));
        Endpoint::Tcp(port)
    }

    /// Only what exists: None for a socket that was never made.
    pub fn find(&self, name: &str) -> Option<Endpoint> {
        if cfg!(unix) {
            let p = self.run.join(format!("{name}.sock"));
            return p.exists().then_some(Endpoint::Unix(p));
        }
        self.ports.get(name).and_then(Value::as_u64).map(|p| Endpoint::Tcp(p as u16))
    }

    /// Every monitor-protocol socket of the machine's QEMU.
    pub fn all_qmp(&self) -> Vec<Endpoint> {
        if cfg!(unix) {
            return crate::glob::matching(&self.run, "*qmp.sock").into_iter().map(Endpoint::Unix).collect();
        }
        self.ports.iter().filter(|(k, _)| k.ends_with("qmp")).filter_map(|(_, v)| v.as_u64()).map(|p| Endpoint::Tcp(p as u16)).collect()
    }

    pub fn save(&self) -> Result<()> {
        std::fs::write(self.run.join("endpoints.json"), serde_json::to_vec_pretty(&Value::Object(self.ports.clone()))?)?;
        Ok(())
    }
}

/// A port nobody listens on; from `first` upwards, or any when 0.
fn free_port(first: u16) -> u16 {
    if first == 0 {
        return TcpListener::bind(("127.0.0.1", 0)).and_then(|l| l.local_addr()).map(|a| a.port()).unwrap_or(0);
    }
    (first..first + 200).find(|p| TcpListener::bind(("127.0.0.1", *p)).is_ok()).unwrap_or(first)
}

/// A conversation with one emulator.
pub struct Qmp {
    r: BufReader<Box<dyn Stream>>,
    w: Box<dyn Stream>,
    timeout: Duration,
    guest_off: bool,
}

impl Qmp {
    pub fn connect(e: &Endpoint, timeout: Duration) -> Result<Qmp> {
        let s = e.connect().context("the emulator does not answer")?;
        s.set_timeout(Some(timeout))?;
        let w = s.try_clone_box()?;
        let mut q = Qmp { r: BufReader::new(s), w, timeout, guest_off: false };
        let mut hello = String::new();
        q.r.read_line(&mut hello)?;
        q.cmd("qmp_capabilities", Value::Null)?;
        Ok(q)
    }

    /// Until the emulator says something by itself (an event: read; only the guest's shutdown is kept), `limit` at most.
    pub fn wait(&mut self, limit: Duration) -> Result<()> {
        self.w.set_timeout(Some(limit))?;
        let said = self.r.fill_buf().map(<[u8]>::len);
        self.w.set_timeout(Some(self.timeout))?;
        match said {
            Ok(0) => bail!("the emulator hung up"),
            Ok(_) => {
                let mut line = String::new();
                self.r.read_line(&mut line)?;
                if let Ok(v) = serde_json::from_str(&line) {
                    self.note(&v);
                }
                Ok(())
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    /// The command's "return"; an error of the emulator's as Err.
    pub fn cmd(&mut self, execute: &str, arguments: Value) -> Result<Value> {
        let mut msg = json!({ "execute": execute });
        if !arguments.is_null() {
            msg["arguments"] = arguments;
        }
        self.w.write_all(format!("{msg}\n").as_bytes())?;
        self.w.flush()?;
        self.answer()
    }

    /// Gives QEMU an open file; the name it can open it by ("/dev/fdset/3"). QEMU forgets it when this conversation
    /// ends, unless something of it has the file open by then.
    #[cfg(unix)]
    pub fn give_file(&mut self, file: std::os::fd::BorrowedFd) -> Result<String> {
        self.w.send_file(b"{\"execute\": \"add-fd\"}\n", file)?;
        let set = self.answer()?;
        Ok(format!("/dev/fdset/{}", set["fdset-id"].as_u64().ok_or_else(|| anyhow!("the emulator did not take the file"))?))
    }

    fn note(&mut self, said: &Value) {
        let data = &said["data"];
        self.guest_off |= said["event"] == "SHUTDOWN" && data["guest"] == true && data["reason"] == "guest-shutdown";
    }

    /// The guest has shut itself down (QEMU's SHUTDOWN event, as far as it has been read).
    pub fn guest_shut_down(&self) -> bool {
        self.guest_off
    }

    /// Reads what an emulator that has ended left unread; its last events are in there.
    pub fn drain(&mut self) {
        // (ends with the hang-up; bounded in case another process still holds the socket)
        for _ in 0..1000 {
            if self.wait(Duration::from_millis(50)).is_err() {
                break;
            }
        }
    }

    fn answer(&mut self) -> Result<Value> {
        loop {
            let mut line = String::new();
            if self.r.read_line(&mut line)? == 0 {
                bail!("the emulator hung up");
            }
            let Ok(r) = serde_json::from_str::<Value>(&line) else { continue };
            self.note(&r);
            if let Some(v) = r.get("return") {
                return Ok(v.clone());
            }
            if let Some(e) = r.get("error") {
                return Err(anyhow!("{}", e["desc"].as_str().unwrap_or("the emulator refused")));
            }
        }
    }
}

/// One question to an emulator.
pub fn ask(e: &Endpoint, execute: &str, arguments: Value) -> Result<Value> {
    Qmp::connect(e, Duration::from_secs(3))?.cmd(execute, arguments)
}
