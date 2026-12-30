//! `anthem`: every machine from the command line, and the process a started machine is (`run`).

mod console;
mod devices;
mod engine;
mod files;
mod laptop;
mod setup;
mod wait;

use anthem_core::machine::{Create, DiskFrom, Machine};
use anthem_core::versions::{self, Version};
use anthem_core::{paths, qemu, resources, runner, settings, term, vdisk};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::path::PathBuf;

const USAGE: &str = "\
usage: anthem <command>
  version                            this program's version (also --version, -V)
  list [--json]                      the machines, each with its state: off, running, paused, suspended, panicked
  doctor [--json]                    checks this computer before a first machine: KVM and whether you may use it, the
                                     processor, memory, disk space, QEMU and whether it is Anthem's own, firmware,
                                     and what only some settings need (virtiofsd, /dev/udmabuf, /dev/vhost-vsock, an
                                     IOMMU). Nothing is changed. Exits 0 if ready, 1 on a warning, 2 on a problem
                                     that stops machines
  defaults [KEY=VALUE]               what every machine has unless its own settings say otherwise; so far
                                     priority=N: the nice value of QEMU's threads (-20..19, 0 normal; default: 0)
  host-setup [--dry-run] [--yes] [--size WxH]
                                     what gpu=virtio-3d's zero copy needs of this computer (udmabuf, its limits,
                                     /dev/udmabuf), checked, and the fixes run with sudo after showing them (frames
                                     up to WxH, default 3840x2160). --dry-run: shows them only
  install-qemu [--dry-run]           for gpu_priority=high: puts virglrenderer's render server and a launcher that
                                     gives it CAP_SYS_NICE (nothing else) in /opt/anthem/qemu, root-owned, with sudo;
                                     again after each build of virglrenderer. --dry-run: says the commands only
  where [--tools]                    the folder the machines are kept in; --tools: also the QEMU, firmware and
                                     helper programs this program would use, and whether that QEMU is Anthem's own
  settings [ID] [--json]             every setting a machine has: what it is for, its values and its default;
                                     with ID: that machine's values. --json: the same for a program (the window's
                                     settings pages are made from it)
  versions [--json]                  the versions of macOS there are to choose from, by their build: what each is,
                                     whether one was seen working, and how far it is set up here. macos=BUILD in
                                     the commands below names one (macos=26C62); without it the one marked so
  versions default BUILD             marks that one
  create NAME system=desktop|headless [macos=BUILD] [KEY=VALUE ...]
                                     a machine from a system disk that setup made: its disk keeps only what it
                                     changes (an overlay), its stick is a copy. macos: of which version
  create NAME disk=IMAGE stick=IMAGE [disk_from=overlay|copy|link] [kind=desktop|headless] [KEY=VALUE ...]
                                     a machine from a system disk and the stick it starts from (an Anathema build's
                                     target disk and stick.img; stick=none: the disk starts by itself). disk_from: overlay (the default) - the machine's
                                     disk is a new file that keeps only what differs from IMAGE, which is never
                                     written to and has to stay where it is; copy - a copy of its own (a reflink
                                     where the file system has them); link - IMAGE itself, in its place, written to.
                                     kind: what the image starts into, for the list. KEY=VALUE: settings, as for set.
                                     disk_size=200G (or 1T): a virtual disk larger than the image, dynamically allocated
  resources [cpus=8] [memory=16G] [disk_size=200G]
                                     vCPUs, RAM and virtual disk size of a new machine on this host: minimum, maximum,
                                     default, and the warnings for the values given
  disk ID [size=200G]                the machine's virtual disk: its size and what is allocated on the host. size=:
                                     increases it while the machine is powered off (it can't be reduced). The guest
                                     extends its APFS container at the next start, over adb; without adb the command to
                                     run in the guest is printed
  set ID KEY=VALUE ...               change settings (anthem settings lists them); KEY= or KEY=default takes one
                                     back to its default; name=NEW renames. A running machine has them from its
                                     next start
  status ID                          what it is and what it is doing, as JSON: state, settings, ports, the run's
                                     sockets and logs, the first line of a kernel panic, how its adb line is (adb.link)
  start ID | stop ID [--discard]     switch a machine on (it keeps running in the background; returns when its
                                     QEMU answers; a suspended one is resumed) or off (QEMU is told to quit: as
                                     pulling the plug). A suspended machine is stopped with --discard: its saved
                                     state is thrown away
  pause ID [on|off]                  the light pause: QEMU holds the guest still (on, the default), or lets it go
                                     on (off; also after on_panic=pause). Its window stays and answers, nothing is
                                     written, but its QEMU keeps the guest's memory. For minutes; for longer, suspend
  suspend ID                         saves the guest's whole state (memory, processors, devices, the screen) to its
                                     folder and ends its QEMU: no processor and no memory taken until resume. What
                                     the guest wrote to a stick or disk that is thrown away at a stop is kept for the
                                     resume too. Takes some seconds per GiB of memory and as much disk space at
                                     most. Not with gpu=virtio-3d, a share or a USB network adapter (QEMU cannot
                                     save those): set them off first, for its next start
  resume ID                          a suspended machine back where it was, its window too (as start does); a paused
                                     one goes on. Refused when its disks were written to since the suspend
  delete ID --yes                    the machine's folder, with its disk (an overlay's or a link's image stays)
  logs ID [serial|qemu|launch] [--bytes N]
                                     the end of a log: serial - the kernel's console (the default); qemu - what
                                     QEMU said; launch - what the last start said
  qemu-args ID                       the QEMU command line its settings make, one argument per line; nothing is started
  qmp ID COMMAND [JSON]              one command of QEMU's machine protocol to a running machine, its answer as
                                     JSON (anthem qmp dev query-status; anthem qmp dev human-monitor-command
                                     '{\"command-line\":\"info pci\"}')
  pci [ID] [--json]                  the host's PCI devices: IOMMU group, driver, what speaks against passthrough
  pci attach ID ADDRESS [--accept CODE,...]   from the next power-on, with its whole IOMMU group; needs the
                                     administrator's password at each power-on. pci detach ID ADDRESS
  usb [ID] [--json]                  the host's USB devices
  usb attach ID PORT|VENDOR:PRODUCT [--at-power-on] [--any-port] [--accept CODE,...]   to the running machine now
                                     (--at-power-on: at each power-on too). usb detach ID PORT|VENDOR:PRODUCT
  laptop ID [--json]                 a machine with laptop=on: its battery, power adapter, lid, screen brightness and
                                     touchpad, as they are now (off: as it starts)
  laptop ID KEY=VALUE ... [BUTTON]   changes them while it runs; kept for its next start, as what it is left with is.
                                     charge=0..100, ac=on|off (the adapter plugged in), battery=in|out, lid=open|closed,
                                     brightness=0..100. auto=on|off: the charge moves by itself while the machine runs,
                                     speed=1..100: so many times as fast as real. On the touchpad, in percent of it:
                                     move=RIGHT,DOWN (one finger), scroll=RIGHT,DOWN (two). BUTTON: sleep, power,
                                     brightness-up, brightness-down, tap, tap2 (a right click). macOS does not answer
                                     everything yet: README, \"A laptop\"
  tweak ID [--json]                  a test machine's tweaks as they are: the stick it starts from and its boot args,
                                     whether the guest logs in by itself (asked over adb while it runs)
  tweak ID TWEAK ... [--password-stdin]
                                     bootargs+=WORD (a word of the same name is replaced), bootargs-=WORD (or NAME:
                                     every word of it): the boot args on the stick it starts from, with the machine
                                     off (mtools). stick=fresh: its writable copy made again (stick_writable=on).
                                     autologin=on|off [user=NAME]: in the guest over adb, the machine running; on
                                     needs the account's password the first time (--password-stdin); takes effect
                                     at the guest's next start
  screenshot ID FILE.ppm [--display N]
                                     a picture of a display (QEMU's screendump: PPM; gpu=virtio-3d with a QEMU
                                     whose screendump has no GL: read over its VNC socket), the first unless N
                                     says another
  adb ID [COMMAND ...]               a root shell in the running machine's guest, through its adb daemon, in this
                                     terminal (Ctrl-] leaves). With COMMAND: runs it there - its output on standard
                                     output, its errors on standard error, its exit status this program's. No adb
                                     program is needed, and your own works beside this (adb connect 127.0.0.1:PORT;
                                     status says the port). NO AUTHENTICATION: whoever reaches that port is root there
  push ID [-n] LOCAL... REMOTE       files and folders of this computer to the running machine (push) or from it
  pull ID [-n] REMOTE... LOCAL       (pull), as cp has it: into the last path where that is a folder, else that is
                                     the place and name of the one thing copied. Folders go with all in them; a file
                                     that is there is replaced (-n: left as it is). Paths on the machine start with /
  ls ID [PATH] [--json]              the names in a folder of the running machine (/ unless PATH says another): mode,
                                     size, time (UTC), name, where a link leads; --json: the same for a program
  console ID                         the kernel's serial console in this terminal: what it said so far, then what it
                                     says, and your keys to it (Ctrl-] leaves; the machine keeps running). QEMU
                                     serves it to one terminal at a time
  wait ID adb|off|panic [--timeout S]
                                     stays until the machine is that far, 300 seconds unless S says another: adb - a
                                     command runs in the guest through adb; off - it is switched off; panic - its
                                     kernel panicked. One line says how it ended. Exit status 0: reached; 1: not
                                     within the time; 2: it cannot come any more (the machine went off or panicked
                                     while adb was waited for, went off while a panic was); 3: an error
  setup [--json]                     the steps from nothing to a system disk machines are made from, and how far they
                                     are: Anathema's published installer fetched and its signature checked, macOS
                                     downloaded from Apple (after you have read and accepted Apple's licence
                                     yourself), put together here, and the disk made. The Kernel Debug Kit, one part of
                                     Apple's, comes from a copy on GitHub that is not Apple's, and is checked against a
                                     fixed checksum. It says how much disk space it needs
  setup run [STEP] [user=NAME] [full_name=NAME] [autologin=on] [helper=on] [disk_size=128G] [--progress json] [--anyway]
                                     runs the steps that are not done, in order; STEP: that one alone. The account of
                                     the new system is asked for where it is not given, its password always. A run that
                                     was stopped goes on where it was. --progress json: a line of JSON for everything
                                     that happens, for a program; a licence is then answered on standard input with the
                                     line: AGREE <sha256 of its text>. --anyway: also where the disk has too little room.
                                     disk_size: the virtual disk of the machines made from it (128G; 64G at least),
                                     dynamically allocated. A machine can have a larger one: create, disk.
                                     helper=on (off where nothing is said): Anthem can work inside this macOS without
                                     its password: adb, push and pull, shared folders that open by themselves, the
                                     right time after a pause. Any program and any user of this computer can then do
                                     anything in it. It can't be changed later: a macOS with other choices needs a
                                     work folder of its own (ANTHEM_WORK=FOLDER anthem setup run ...)
  setup run parts=released|build [checkout=DIR] [sdk=DIR] [source=URL] [commit=HASH] [drivers=URL]
                                     Anathema's own parts (translator, drivers, graphics): the released ones, or built
                                     on this computer from its source code: the commit this Anthem was tried with (from
                                     github.com/destinal/anathema), another repository or commit (source=, commit=,
                                     drivers=: kept; one given empty goes back), or DIR, which is only read. Takes 1 to 2
                                     hours longer and 12 GB more disk space; missing programs are named first. sdk=: a macOS SDK you
                                     have, in place of a download. The choice is kept
  setup channel [stable|experimental] [--json]
                                     the release channels, and what is set up of each; with a name it is chosen from
                                     now on. experimental: previews of Anathema's next version, less tested, with a
                                     system disk of their own beside the stable one. setup run channel=... does both
  setup stop                         ends a set-up the window started, with the step it is at
  engine [macos=BUILD] [--json]      the Anathema checkout that builds a version's sticks: where it is, what it can
                                     build, what is missing. Exits 0 when it is ready
  engine set checkout=FOLDER [work=FOLDER] [kdk=FOLDER] [sdk=FOLDER] [macos=BUILD]
                                     checkout: an Anathema repository with the Linux pipeline; it becomes the engine
                                     of the version it is for (its builds.conf says). work: a folder its
                                     pipeline has worked in, from which the Kernel Debug Kit and the SDK's kernel
                                     headers are taken; or name them with kdk= and sdk=. The checkout and those
                                     folders are read, never written to
  stick ID                           the machine's stick: the volume it starts, when Anthem built it and for which
                                     settings, and whether the settings have changed since (stale). macos: the
                                     builds of macOS the disk and the stick are of
  stick ID build                     builds the stick anew for the machine's settings (gpu=virtio: AnathemaFB;
                                     wifi=ax200: the Wi-Fi driver, with Intel's firmware fetched from linux-firmware)
                                     with the engine, and puts it in the machine; the one before is kept as
                                     stick.prev.img. The machine has to be off. Under a minute once built before.
                                     It is made from the version of the system on the disk, or the one the setting
                                     macos names; a pair that differs is said before it is built
  run ID                             what a started machine is: starts its QEMU and stays until it ends. `start`
                                     runs this detached; by hand it shows what QEMU is started with

Work folder: $ANTHEM_WORK, else ~/anthem-work if it is there, else ~/.local/share/anthem.
QEMU: $ANTHEM_QEMU, else <work>/qemu/build (build.sh), else the system's (no modern VirtIO devices then).
adb, push, pull, ls and wait go through the guest's adb console; with ANTHEM_ADB_VIA=network, through the guest's
network instead (a machine with network=user).
Exit status: 0 done; 1 an error (said on standard error); 2 not a command.
";

fn has(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).map(String::as_str)
}

/// KEY=VALUE words as a JSON object: whole numbers as numbers, the rest as text.
fn pairs(words: &[String]) -> Result<Value> {
    let mut o = serde_json::Map::new();
    for w in words {
        let Some((k, v)) = w.split_once('=') else { bail!("\"{w}\" is not KEY=VALUE") };
        o.insert(k.to_string(), v.parse::<i64>().map(|n| json!(n)).unwrap_or_else(|_| json!(v)));
    }
    Ok(Value::Object(o))
}

/// `anthem tweak ID` as text.
fn tweak_text(v: &Value) {
    let copy = v["stick_writable"] == true;
    let made = !v["writable_copy"].is_null();
    println!(
        "stick      {}{}",
        v["stick"].as_str().unwrap_or(""),
        match (copy, made) {
            (true, true) => format!(" (writable copy, a {})", v["writable_copy"]["how"].as_str().unwrap_or("copy")),
            (true, false) => " (stick_writable=on: the writable copy is made from it at the next start or tweak)".to_string(),
            _ => " (what the guest writes to it is thrown away at every stop)".to_string(),
        }
    );
    match v["boot_args"].as_str() {
        Some(a) => println!("boot args  {a}"),
        None => println!("boot args  ? {}", v["boot_args"]["error"].as_str().unwrap_or("")),
    }
    let a = &v["autologin"];
    match a["error"].as_str() {
        Some(e) => println!("autologin  ? {e}"),
        None if a["on"] == true => println!("autologin  on, as {}", a["user"].as_str().unwrap_or("")),
        None => println!("autologin  off{}", if a["user"].is_string() { " (autoLoginUser set, no /etc/kcpassword)" } else { "" }),
    }
}

fn show(v: &Value) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
}

fn machine(args: &[String]) -> Result<Machine> {
    Machine::open(args.get(1).ok_or_else(|| anyhow!("which machine? (anthem list)"))?)
}

/// The system disk of a kind that set-up made, with its stick: of the version named, else of the usual one,
/// else of any that has it.
fn of_setup(kind: &str, macos: Option<&str>) -> Result<(PathBuf, PathBuf)> {
    let mut among = vec![Version::named_or_default(macos)?];
    if macos.is_none() {
        among.extend(versions::list().into_iter().rev());
    }
    let found = among.iter().find_map(|v| {
        let all = anthem_core::setup::systems(v);
        let s = all.as_array()?.iter().find(|s| s["kind"] == kind)?;
        Some((v, (PathBuf::from(s["disk"].as_str()?), PathBuf::from(s["stick"].as_str()?))))
    });
    let (v, image) = found.ok_or_else(|| {
        let build = &among[0].build;
        anyhow!(
            "there is no system disk \"{kind}\"{} here. anthem setup run makes one of the newest macOS that Anathema supports",
            if anthem_core::release::is(build) { String::new() } else { format!(" of {}", among[0].label()) }
        )
    })?;
    println!("{}", v.label());
    Ok(image)
}

fn create(args: &[String]) -> Result<()> {
    let name = args.get(1).filter(|n| !n.contains('=')).ok_or_else(|| anyhow!("create NAME disk=IMAGE stick=IMAGE ..."))?;
    let mut opts = pairs(&args[2..])?;
    let o = opts.as_object_mut().unwrap();
    let mut take = |k: &str| o.remove(k).map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()));
    // system=KIND: a system disk and its stick that set-up made
    let system = take("system");
    let made = match &system {
        // (the empty disk and the installer in a USB port: Machine::create)
        Some(k) if k == "installer" => Some((PathBuf::new(), PathBuf::new())),
        Some(kind) => Some(of_setup(kind, take("macos").as_deref())?),
        None => None,
    };
    let (disk, stick) = match made {
        Some((d, s)) => (d.to_string_lossy().to_string(), s.to_string_lossy().to_string()),
        None => (
            take("disk").ok_or_else(|| {
                anyhow!("create needs system=desktop (a system that setup made), system=installer (an empty disk and Anathema's installer), or disk=IMAGE and stick=IMAGE of your own")
            })?,
            // (none: the disk has a boot loader of its own, as one that Anathema's installer made)
            take("stick")
                .map(|s| if s == "none" { String::new() } else { s })
                .ok_or_else(|| anyhow!("create needs stick=IMAGE: what the machine starts from (an Anathema build's stick.img), or stick=none where the disk starts by itself"))?,
        ),
    };
    let disk_from = match take("disk_from").as_deref() {
        None if system.as_deref() == Some("installer") => DiskFrom::Installer,
        None | Some("overlay") => DiskFrom::Overlay,
        Some("copy") => DiskFrom::Copy,
        Some("link") => DiskFrom::Link,
        Some(other) => bail!("disk_from: overlay, copy or link, not \"{other}\""),
    };
    let disk_size = take("disk_size");
    let kind = take("kind").or(system.map(|s| if s == "installer" { "desktop".into() } else { s })).unwrap_or_default();
    if !["", "desktop", "headless"].contains(&kind.as_str()) {
        bail!("kind: desktop or headless, not \"{kind}\"");
    }
    let disk_size = disk_size.map(|s| vdisk::parse(&s)).transpose()?;
    let c = Create { name: name.clone(), disk: PathBuf::from(disk), stick: PathBuf::from(stick), disk_from, kind, disk_size, settings: opts };
    let m = Machine::create(&c, &|line| println!("{line}"))?;
    println!("Made \"{}\" (id {}): anthem start {}", m.name(), m.id, m.id);
    Ok(())
}

fn tools() {
    match paths::qemu() {
        Ok((p, own)) => println!(
            "QEMU: {}{}",
            p.display(),
            if own { " (Anthem's own)" } else { " (the system's: no modern VirtIO devices with macOS; build.sh builds Anthem's)" }
        ),
        Err(e) => println!("QEMU: {e}"),
    }
    match paths::firmware() {
        Some((c, v)) => println!("UEFI firmware: {} (variables from {})", c.display(), v.display()),
        None => println!("UEFI firmware: not found (Debian: ovmf; Arch: edk2-ovmf)"),
    }
    for (name, what) in [("virtiofsd", "shared folders"), ("qemu-img", "making disks")] {
        match paths::helper(name) {
            Some(p) => println!("{name}: {}", p.display()),
            None => println!("{name}: not found ({what})"),
        }
    }
    println!("This program: {}", paths::cli().display());
}

fn main() {
    // (output into a pipe whose reader has gone, `anthem ... | head`: end quietly, as other tools do)
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    paths::i_am_the_cli();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("help");
    let done = (|| -> Result<i32> {
        match cmd {
            "help" | "--help" | "-h" => print!("{USAGE}"),
            "version" | "--version" | "-V" => println!("anthem {}", anthem_core::VERSION),
            "where" => {
                println!("{}", paths::work().display());
                if has(&args, "--tools") {
                    tools();
                }
            }
            "list" => {
                let all: Vec<Value> = Machine::list().iter().map(Machine::summary).collect();
                if has(&args, "--json") {
                    show(&json!(all));
                } else if all.is_empty() {
                    println!("No machines yet (anthem create NAME disk=IMAGE stick=IMAGE).");
                } else {
                    for m in all {
                        let kind = m["kind"].as_str().filter(|k| !k.is_empty()).map(|k| format!(", {k}")).unwrap_or_default();
                        // (its disk's; with the stick's where that is another)
                        let macos = match (m["macos"]["disk"].as_str(), m["macos"]["stick"].as_str()) {
                            (Some(d), Some(s)) if d != s => format!("{d}, stick {s}"),
                            (Some(d), _) => d.to_string(),
                            (None, _) => "unknown build".to_string(),
                        };
                        println!(
                            "{:<24} {:<9} {}{kind}, macOS {macos}",
                            m["id"].as_str().unwrap_or(""),
                            m["state"].as_str().unwrap_or(""),
                            m["name"].as_str().unwrap_or("")
                        );
                    }
                }
            }
            "defaults" => {
                for w in &args[1..] {
                    let (k, v) = w.split_once('=').ok_or_else(|| anyhow!("defaults KEY=VALUE, not \"{w}\""))?;
                    anthem_core::priority::check_global_key(k)?;
                    anthem_core::priority::set_global(v)?;
                }
                show(&anthem_core::priority::show_defaults());
            }
            "settings" => {
                let m = args.get(1).filter(|a| !a.starts_with("--")).map(|id| Machine::open(id)).transpose()?;
                if has(&args, "--json") {
                    show(&m.as_ref().map_or_else(|| settings::describe(None), |m| settings::describe_for(&m.meta["system"], m.settings())));
                } else if let Some(m) = m {
                    for s in settings::CATALOGUE {
                        let changed = m.settings().get(s.key).is_some_and(|v| !v.is_null());
                        println!("{}={}{}", s.key, settings::text(m.settings(), s.key), if changed { "" } else { "   (default)" });
                    }
                } else {
                    print!("{}", settings::help_text());
                }
            }
            "create" => create(&args)?,
            "set" => {
                let mut m = machine(&args)?;
                if args.len() < 3 {
                    bail!("set ID KEY=VALUE ... (anthem settings lists them)");
                }
                if let Some(note) = m.set_settings(&pairs(&args[2..])?)? {
                    println!("{note}");
                }
                if args[2..].iter().any(|a| a.starts_with("cpus=") || a.starts_with("memory=")) {
                    for w in resources::Host::here().warnings(m.settings()) {
                        eprintln!("Warning: {w}.");
                    }
                }
            }
            // cpus= memory= disk_size=
            "resources" => show(&resources::offer(&pairs(&args[1..])?)?),
            "disk" => {
                let m = machine(&args)?;
                match args.get(2).map(|a| a.strip_prefix("size=").unwrap_or(a)) {
                    None => show(&vdisk::status(&m)),
                    Some(size) => println!("{}", vdisk::grow(&m, vdisk::parse(size)?)?),
                }
            }
            "status" => show(&machine(&args)?.status()),
            "start" => {
                let mut m = machine(&args)?;
                if m.running() {
                    println!("\"{}\" is running already.", m.name());
                } else if let Some(note) = m.start()? {
                    println!("{note}");
                }
            }
            "stop" => {
                let m = machine(&args)?;
                if m.suspended() && !m.running() {
                    if !has(&args, "--discard") {
                        bail!(
                            "\"{}\" is suspended: anthem resume {} brings it back; anthem stop {} --discard throws its saved state away (as pulling the plug)",
                            m.name(),
                            m.id,
                            m.id
                        );
                    }
                    anthem_core::suspend::discard(&m)?;
                    println!("The saved state of \"{}\" is thrown away: it is off.", m.name());
                } else {
                    m.stop()?;
                }
            }
            "pause" => {
                let on = match args.get(2).map(String::as_str) {
                    None | Some("on") => true,
                    Some("off") => false,
                    Some(other) => bail!("pause ID on|off, not \"{other}\""),
                };
                let m = machine(&args)?;
                if m.suspended() && !m.running() {
                    bail!("\"{}\" is suspended, not paused: anthem resume {} brings it back", m.name(), m.id);
                }
                m.pause(on)?;
            }
            "suspend" => {
                let m = machine(&args)?;
                anthem_core::suspend::suspend(&m, &mut |s| println!("{s}"))?;
            }
            "resume" => {
                let mut m = machine(&args)?;
                if m.suspended() && !m.running() {
                    if let Some(note) = m.start()? {
                        println!("{note}");
                    }
                } else if m.running() {
                    m.pause(false)?;
                } else {
                    bail!("\"{}\" is switched off, not suspended: anthem start {}", m.name(), m.id);
                }
            }
            "delete" => {
                let m = machine(&args)?;
                if !has(&args, "--yes") {
                    bail!("delete removes the machine's folder {} with its disk: say --yes", m.dir.display());
                }
                m.delete()?;
            }
            "logs" => {
                let m = machine(&args)?;
                let which = args.get(2).filter(|a| !a.starts_with("--")).map(String::as_str).unwrap_or("serial");
                let bytes = value(&args, "--bytes").and_then(|b| b.parse().ok()).unwrap_or(16 * 1024);
                print!("{}", m.log(which, bytes)?);
            }
            "qemu-args" => {
                let m = machine(&args)?;
                let mut ends = anthem_core::qmp::Endpoints::new(&m.run_dir());
                let plan = qemu::plan(&m, &mut ends)?;
                println!("{}", plan.program.display());
                for a in plan.args {
                    println!("{a}");
                }
                if let Some((p, a)) = plan.virtiofsd {
                    println!("\n(first) {} {}", p.display(), a.join(" "));
                }
                for (k, v) in plan.env {
                    println!("\n(environment) {k}={v}");
                }
            }
            "laptop" => laptop::run(&args)?,
            "pci" | "usb" => devices::run(&args)?,
            "tweak" => {
                let mut m = machine(&args)?;
                let words: Vec<String> = args[2.min(args.len())..].iter().filter(|a| !a.starts_with("--")).cloned().collect();
                if words.is_empty() {
                    let v = anthem_core::tweak::show(&m)?;
                    if has(&args, "--json") {
                        show(&v);
                    } else {
                        tweak_text(&v);
                    }
                } else {
                    let mut asked = anthem_core::tweak::Asked::parse(&words)?;
                    if has(&args, "--password-stdin") {
                        let mut pw = String::new();
                        std::io::stdin().read_line(&mut pw)?;
                        asked.password = Some(pw.trim_end_matches(['\n', '\r']).to_string());
                    }
                    let v = anthem_core::tweak::run(&mut m, &asked, &mut |s| println!("{s}"))?;
                    if has(&args, "--json") {
                        show(&v);
                    }
                }
            }
            "qmp" => {
                let m = machine(&args)?;
                let command = args.get(2).ok_or_else(|| anyhow!("qmp ID COMMAND [JSON]"))?;
                let a = args.get(3).map(|j| serde_json::from_str(j)).transpose().map_err(|e| anyhow!("the arguments are not JSON: {e}"))?;
                show(&m.qmp(command, a.unwrap_or(Value::Null))?);
            }
            "screenshot" => {
                let m = machine(&args)?;
                let file = args.get(2).filter(|a| !a.starts_with("--")).ok_or_else(|| anyhow!("screenshot ID FILE.ppm [--display N]"))?;
                let file = std::path::absolute(file)?;
                let mut a = json!({"filename": file});
                let gpu = anthem_core::graphics::card(&m);
                let mut head = 0;
                if let Some(n) = value(&args, "--display") {
                    head = n.parse().map_err(|_| anyhow!("--display N: a number from 0"))?;
                    if gpu != "virtio" && gpu != "virtio-3d" {
                        bail!("--display: this machine has one display (gpu=std)");
                    }
                    a["device"] = json!("vgpu");
                    a["head"] = json!(head);
                }
                match m.qmp("screendump", a) {
                    Ok(_) => {}
                    // a QEMU without screendump of GL scanouts (destinal/anthem-qemu 7ebf2acc) has no picture of a
                    // gpu=virtio-3d display: egl-headless reads it back for VNC alone, so it comes from VNC then
                    Err(e) if gpu == "virtio-3d" && e.to_string().contains("no surface") => {
                        let (id, name) = (m.id.clone(), if head == 0 { "vnc".to_string() } else { format!("vnc-{head}") });
                        let find = move || Machine::open(&id).ok()?.endpoints().find(&name);
                        let (w, h, pixels) = anthem_core::rfb::grab(find, std::time::Duration::from_secs(10))?;
                        std::fs::write(&file, anthem_core::rfb::ppm(w, h, &pixels))?;
                    }
                    Err(e) => return Err(e),
                }
                println!("{}", file.display());
            }
            "adb" if args.len() > 2 => {
                use std::io::Write;
                let c = anthem_core::adb::Connection::to(&machine(&args)?)?;
                // output and errors as they come, each to its own; the command's exit status is this program's
                let status = c.exec(&args[2..].join(" "), &mut |err, b| {
                    let _ = if err {
                        std::io::stderr().write_all(b)
                    } else {
                        std::io::stdout().write_all(b).and_then(|_| std::io::stdout().flush())
                    };
                })?;
                match status {
                    Some(s) => return Ok(s),
                    // (a daemon that tells the status, and none came: the connection went under the command)
                    None if c.shell_v2() => bail!("the command's end was not seen: {}", c.ended()),
                    None => {}
                }
            }
            "adb" => console::run(&machine(&args)?, term::ADB)?,
            "console" => console::run(&machine(&args)?, term::CONSOLE)?,
            "ls" => {
                let path = args.get(2).filter(|a| !a.starts_with("--")).map(String::as_str).unwrap_or("/");
                files::ls(&machine(&args)?, path, has(&args, "--json"))?
            }
            "push" => files::push(&machine(&args)?, &args[2.min(args.len())..])?,
            "pull" => files::pull(&machine(&args)?, &args[2.min(args.len())..])?,
            "wait" => return Ok(wait::run(&args)),
            "setup" => return setup::run(&args),
            "doctor" => return engine::doctor(&args),
            "versions" => return engine::versions(&args),
            "engine" => return engine::engine(&args, &pairs),
            "stick" => return engine::stick(&args),
            #[cfg(target_os = "linux")]
            "host-setup" => {
                let (w, h) = if has(&args, "--size") {
                    value(&args, "--size")
                        .and_then(settings::resolution)
                        .ok_or_else(|| anyhow!("--size needs a resolution such as 3840x2160"))?
                } else {
                    (3840, 2160)
                };
                anthem_core::zerocopy::host_setup(w, h, has(&args, "--dry-run"), has(&args, "--yes"))?
            }
            "install-qemu" => anthem_core::gpuprio::install(has(&args, "--dry-run"))?,
            "run" => runner::run(&machine(&args)?)?,
            _ => {
                eprint!("anthem: there is no command \"{cmd}\"\n\n{USAGE}");
                return Ok(2);
            }
        }
        Ok(0)
    })();
    match done {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("anthem: {e:#}");
            std::process::exit(1);
        }
    }
}
