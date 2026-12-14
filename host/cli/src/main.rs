//! `anthem`: every machine from the command line, and the process a started machine is (`run`).

use anthem_core::machine::{Create, DiskFrom, Machine};
use anthem_core::{paths, qemu, runner, settings};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::path::PathBuf;

const USAGE: &str = "\
usage: anthem <command>
  version                            this program's version (also --version, -V)
  list [--json]                      the machines, each with its state: off, running, paused, panicked
  where [--tools]                    the folder the machines are kept in; --tools: also the QEMU, firmware and
                                     helper programs this program would use, and whether that QEMU is Anthem's own
  settings [ID] [--json]             every setting a machine has: what it is for, its values and its default;
                                     with ID: that machine's values. --json: the same for a program (the window's
                                     settings pages are made from it)
  create NAME disk=IMAGE stick=IMAGE [disk_from=overlay|copy|link] [kind=desktop|headless] [KEY=VALUE ...]
                                     a machine from a system disk and the stick it starts from (an Anathema build's
                                     target disk and stick.img). disk_from: overlay (the default) - the machine's
                                     disk is a new file that keeps only what differs from IMAGE, which is never
                                     written to and has to stay where it is; copy - a copy of its own (a reflink
                                     where the file system has them); link - IMAGE itself, in its place, written to.
                                     kind: what the image starts into, for the list. KEY=VALUE: settings, as for set
  set ID KEY=VALUE ...               change settings (anthem settings lists them); KEY= or KEY=default takes one
                                     back to its default; name=NEW renames. A running machine has them from its
                                     next start
  status ID                          what it is and what it is doing, as JSON: state, settings, ports, the run's
                                     sockets and logs, the first line of a kernel panic
  start ID | stop ID                 switch a machine on (it keeps running in the background; returns when its
                                     QEMU answers) or off (QEMU is told to quit: as pulling the plug)
  pause ID | resume ID               hold the guest still, or let it go on (also after on_panic=pause)
  delete ID --yes                    the machine's folder, with its disk (an overlay's or a link's image stays)
  logs ID [serial|qemu|launch] [--bytes N]
                                     the end of a log: serial - the kernel's console (the default); qemu - what
                                     QEMU said; launch - what the last start said
  qemu-args ID                       the QEMU command line its settings make, one argument per line; nothing is started
  qmp ID COMMAND [JSON]              one command of QEMU's machine protocol to a running machine, its answer as
                                     JSON (anthem qmp dev query-status; anthem qmp dev human-monitor-command
                                     '{\"command-line\":\"info pci\"}')
  screenshot ID FILE.ppm [--display N]
                                     a picture of a display (QEMU's screendump: PPM), the first unless N says another
  run ID                             what a started machine is: starts its QEMU and stays until it ends. `start`
                                     runs this detached; by hand it shows what QEMU is started with

Work folder: $ANTHEM_WORK, else ~/anthem-work if it is there, else ~/.local/share/anthem.
QEMU: $ANTHEM_QEMU, else <work>/qemu/build (build.sh), else the system's (no modern VirtIO devices then).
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

fn show(v: &Value) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
}

fn machine(args: &[String]) -> Result<Machine> {
    Machine::open(args.get(1).ok_or_else(|| anyhow!("which machine? (anthem list)"))?)
}

fn create(args: &[String]) -> Result<()> {
    let name = args.get(1).filter(|n| !n.contains('=')).ok_or_else(|| anyhow!("create NAME disk=IMAGE stick=IMAGE ..."))?;
    let mut opts = pairs(&args[2..])?;
    let o = opts.as_object_mut().unwrap();
    let mut take = |k: &str| o.remove(k).map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()));
    let disk = take("disk").ok_or_else(|| anyhow!("create needs disk=IMAGE: the system disk (an Anathema build's target disk)"))?;
    let stick =
        take("stick").ok_or_else(|| anyhow!("create needs stick=IMAGE: what the machine starts from (an Anathema build's stick.img)"))?;
    let disk_from = match take("disk_from").as_deref() {
        None | Some("overlay") => DiskFrom::Overlay,
        Some("copy") => DiskFrom::Copy,
        Some("link") => DiskFrom::Link,
        Some(other) => bail!("disk_from: overlay, copy or link, not \"{other}\""),
    };
    let kind = take("kind").unwrap_or_default();
    if !["", "desktop", "headless"].contains(&kind.as_str()) {
        bail!("kind: desktop or headless, not \"{kind}\"");
    }
    let c = Create { name: name.clone(), disk: PathBuf::from(disk), stick: PathBuf::from(stick), disk_from, kind, settings: opts };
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
                        println!(
                            "{:<24} {:<9} {}{kind}",
                            m["id"].as_str().unwrap_or(""),
                            m["state"].as_str().unwrap_or(""),
                            m["name"].as_str().unwrap_or("")
                        );
                    }
                }
            }
            "settings" => {
                let m = args.get(1).filter(|a| !a.starts_with("--")).map(|id| Machine::open(id)).transpose()?;
                if has(&args, "--json") {
                    show(&settings::describe(m.as_ref().map(|m| m.settings())));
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
            "stop" => machine(&args)?.stop()?,
            "pause" => machine(&args)?.pause(true)?,
            "resume" => machine(&args)?.pause(false)?,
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
                if let Some(n) = value(&args, "--display") {
                    let n: u64 = n.parse().map_err(|_| anyhow!("--display N: a number from 0"))?;
                    if settings::text(m.settings(), "gpu") != "virtio" {
                        bail!("--display: this machine has one display (gpu=std)");
                    }
                    a["device"] = json!("vgpu");
                    a["head"] = json!(n);
                }
                m.qmp("screendump", a)?;
                println!("{}", file.display());
            }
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
