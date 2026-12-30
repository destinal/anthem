//! `setup`: from an empty work folder to a system disk, a step at a time, each one resumable (release.rs).

use anthem_core::release::{self, channel, Account};
use anthem_core::setup::{self, Licence};
use anthem_core::{paths, vdisk};
use anthem_core::versions::Version;
use anyhow::{bail, Result};
use serde_json::Value;
use std::io::{BufRead, IsTerminal, Write};

/// What a set-up is told once and keeps.
const CHOICES: [&str; 11] = ["disk_size=", "user=", "full_name=", "autologin=", "helper=", "parts=", "checkout=", "sdk=", "source=", "commit=", "drivers="];

fn has(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).map(String::as_str)
}

/// The licence in a terminal: shown in the pager, then the user types AGREE or does not.
fn ask_in_terminal(l: &Licence) -> bool {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        eprintln!("{} has to be read and accepted by you, in a terminal. It is in {}", l.what, l.file.display());
        return false;
    }
    let pager = std::env::var("PAGER").unwrap_or_else(|_| "less".into());
    let shown = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("{pager} \"$1\""))
        .arg("sh")
        .arg(&l.file)
        .status()
        .is_ok_and(|s| s.success());
    if !shown {
        println!("{}", l.text);
    }
    println!("\nThat was {} ({}).", l.what, l.file.display());
    print!("Type AGREE to accept it and go on, anything else to stop: ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).is_ok() && line.trim() == "AGREE"
}

/// The licence for a program that shows it itself (the window): the "licence" event has been
/// printed; the answer is a line on standard input, "AGREE <sha256>" - what the user typed, and
/// of which text.
fn ask_on_stdin(l: &Licence) -> bool {
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).is_ok() && line.trim() == format!("AGREE {}", l.sha256)
}

/// The account of the new system: a line of JSON on standard input (as a program starts it), or asked for here.
fn account(args: &[String], from_program: bool) -> Result<Account> {
    let mut line = String::new();
    if from_program {
        std::io::stdin().lock().read_line(&mut line)?;
        return Account::from_json(&serde_json::from_str(&line)?);
    }
    let given = |k: &str| args.iter().find_map(|a| a.strip_prefix(k)).map(str::to_string);
    if !std::io::stdin().is_terminal() {
        bail!("the new system needs an account: run this in a terminal, or give it as JSON with --progress json");
    }
    let mut ask = |what: &str, hidden: bool| -> Result<String> {
        print!("{what}: ");
        std::io::stdout().flush()?;
        let mut old: libc::termios = unsafe { std::mem::zeroed() };
        let hide = hidden && unsafe { libc::tcgetattr(0, &mut old) } == 0;
        if hide {
            let mut t = old;
            t.c_lflag &= !libc::ECHO;
            unsafe { libc::tcsetattr(0, libc::TCSANOW, &t) };
        }
        line.clear();
        let read = std::io::stdin().lock().read_line(&mut line);
        if hide {
            unsafe { libc::tcsetattr(0, libc::TCSANOW, &old) };
            println!();
        }
        read?;
        Ok(line.trim_end_matches(['\n', '\r']).to_string())
    };
    println!("macOS is put together on this computer. Your account in it:");
    let user = given("user=").map_or_else(|| ask("Account name", false), Ok)?;
    let password = ask("Password", true)?;
    if password != ask("The password again", true)? {
        bail!("the two passwords are not the same");
    }
    let on = |k: &str| match given(k).as_deref() {
        None | Some("off") => Ok(false),
        Some("on") => Ok(true),
        Some(other) => bail!("{k} is on or off, not \"{other}\""),
    };
    let a = Account { full_name: given("full_name=").unwrap_or_default(), user, password, autologin: on("autologin=")?, helper: on("helper=")?, disk: vdisk::chosen(&given("disk_size=").unwrap_or_default(), vdisk::MIN)? };
    a.check()?;
    if let Some(w) = vdisk::overcommits(&paths::machines(), a.disk) {
        eprintln!("Warning: {w}.");
    }
    Ok(a)
}

fn replay(macos: &Version, file: &std::path::Path) -> Result<i32> {
    let _lock = setup::hold(macos)?.ok_or_else(|| anyhow::anyhow!("a set-up is running already"))?;
    let ms = std::env::var("ANTHEM_SETUP_REPLAY_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(20u64);
    let say = |v: &Value| {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(setup::events_file(macos)) {
            let _ = writeln!(f, "{v}");
        }
    };
    for line in std::fs::read_to_string(file)?.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        say(&v);
        if v["kind"] == "licence" {
            let word = |k: &str| v[k].as_str().unwrap_or("").to_string();
            let l = Licence { what: word("what"), text: String::new(), sha256: word("sha256"), file: word("file").into() };
            if !setup::await_answer(macos, &l) {
                say(&serde_json::json!({"kind": "step", "id": v["id"], "title": l.what, "state": "failed", "n": 0, "of": 0, "seconds": 0,
                                        "error": format!("{} was not accepted: nothing was downloaded", l.what)}));
                say(&serde_json::json!({"kind": "end", "ok": false, "error": format!("{} was not accepted", l.what)}));
                return Ok(1);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
    say(&serde_json::json!({"kind": "end", "ok": true, "error": null}));
    Ok(0)
}

fn channel_text(d: &Value) -> String {
    let mut s = String::new();
    for c in d["channels"].as_array().into_iter().flatten() {
        let word = |k: &str| c[k].as_str().unwrap_or("");
        let mark = if c["id"] == d["chosen"] { "*" } else { " " };
        let is = match (c["installed"] == true, c["release"].as_str()) {
            (true, Some(v)) => format!(": Anathema {v} is set up"),
            (false, Some(v)) => format!(": Anathema {v} was downloaded"),
            _ => String::new(),
        };
        s.push_str(&format!("{mark} {:<13} {}{is}\n", word("id"), word("about")));
        for k in ["warning", "why_not"] {
            if let Some(t) = c[k].as_str() {
                s.push_str(&format!("                {t}\n"));
            }
        }
    }
    s
}

pub fn run(args: &[String]) -> Result<i32> {
    let json = has(args, "--json");
    let word = |k: &str| args.iter().find_map(|a| a.strip_prefix(k));
    if args.get(1).is_some_and(|a| a == "channel") {
        if let Some(c) = args.get(2).filter(|a| *a != "--json") {
            channel::choose(channel::Channel::named(c)?)?;
        }
        let d = channel::describe();
        if json {
            println!("{}", serde_json::to_string_pretty(&d)?);
        } else {
            print!("{}", channel_text(&d));
        }
        return Ok(0);
    }
    if let Some(c) = word("channel=") {
        let c = channel::Channel::named(c)?;
        if let Some(w) = c.warning().filter(|_| c != channel::chosen()) {
            eprintln!("Warning: {w}");
        }
        channel::choose(c)?;
    }
    // (a job is told its version; from here on the choice can't change under this process)
    let named = word("macos=").and_then(channel::Channel::of_build);
    channel::fix(named.unwrap_or_else(channel::chosen));
    let macos = &release::version();
    // (what earlier versions of Anthem set up, each from a checkout: finished ones are used, none is made or gone on with)
    if let Some(b) = args.iter().find_map(|a| a.strip_prefix("macos=")).filter(|b| !release::is(b)) {
        let v = Version::named(b)?;
        if setup::systems(&v).as_array().is_some_and(|s| !s.is_empty()) {
            println!("{} was set up by an earlier Anthem and can still be used: anthem create NAME system=desktop macos={b}", v.label());
            return Ok(0);
        }
        bail!("Anthem sets up the newest macOS that Anathema supports, not {} by itself: anthem setup run", v.label());
    }
    match args.iter().filter(|a| !a.starts_with("macos=") && !a.starts_with("channel=")).nth(1).map(String::as_str) {
        None | Some("--json") => {
            let p = release::plan();
            if json {
                println!("{}", serde_json::to_string_pretty(&p)?);
            } else {
                print!("{}", setup::plan_text(&p));
            }
            Ok(if p["ready"] == true { 0 } else { 1 })
        }
        Some("run") => {
            // --job: as the window starts it - everything said goes into the system folder's events file,
            // a licence is answered through that folder (setup::answer)
            let job = has(args, "--job");
            // (before anything of it is written down)
            let asked: Vec<&str> = args.iter().filter(|a| CHOICES.iter().any(|c| a.starts_with(c))).map(String::as_str).collect();
            release::refuse_changes(&asked)?;
            if job {
                setup::job_begins(macos)?;
                // ANTHEM_SETUP_REPLAY=FILE (for trying the window): no step is run; the events recorded in FILE
                // (a set-up's --progress json) are said again, ANTHEM_SETUP_REPLAY_MS apart (20), and a licence
                // among them is really waited on
                if let Some(file) = std::env::var_os("ANTHEM_SETUP_REPLAY") {
                    return replay(macos, std::path::Path::new(&file));
                }
            }
            let events = job || value(args, "--progress") == Some("json");
            let to_file = |v: &Value| {
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(setup::events_file(macos)) {
                    let _ = writeln!(f, "{v}");
                }
            };
            // (the step named: the word after "run" that is neither an option nor an option's value)
            let given = |a: &&String| value(args, "--progress") == Some(a.as_str());
            let only = args.iter().filter(|a| !a.starts_with("--") && !a.contains('=') && !given(a)).nth(2).map(String::as_str);
            let tty = std::io::stdout().is_terminal();
            let passing = std::cell::Cell::new(false);
            let say = |v: &Value| {
                // (into the events file whoever started the run: a window that is open follows a run from a terminal too)
                to_file(v);
                if job {
                    return;
                }
                if events {
                    println!("{v}");
                    return;
                }
                let text = v["text"].as_str().unwrap_or("");
                // (a passing line is drawn over by the next thing printed)
                let clear = if passing.replace(false) { "\r\x1b[K" } else { "" };
                match v["kind"].as_str().unwrap_or("") {
                    "step" => match v["state"].as_str().unwrap_or("") {
                        "start" => println!("{clear}== [{}/{}] {} (about {} min)\n   {}", v["n"], v["of"], v["title"].as_str().unwrap_or(""), v["minutes"], v["about"].as_str().unwrap_or("")),
                        "done" => println!("{clear}   done in {} s", v["seconds"]),
                        "failed" => println!("{clear}   FAILED after {} s (log: {})", v["seconds"], v["log"].as_str().unwrap_or("")),
                        _ => {}
                    },
                    "line" => println!("{clear}   {text}"),
                    "status" | "progress" if tty => {
                        let shown = if v["kind"] == "progress" { format!("{}/{} {}", v["done"], v["total"], v["what"].as_str().unwrap_or("")) } else { text.to_string() };
                        print!("{clear}   {}", shown.chars().take(110).collect::<String>());
                        let _ = std::io::stdout().flush();
                        passing.set(true);
                    }
                    _ => {}
                }
            };
            if !job {
                setup::events_begin(macos)?;
            }
            let ask: &dyn Fn(&Licence) -> bool = if job {
                &|l: &Licence| setup::await_answer(macos, l)
            } else if events {
                &ask_on_stdin
            } else {
                &ask_in_terminal
            };
            // (asked for by name in a terminal; the window has said it before it started the job)
            release::parts::set_source(word("source="), word("commit="), word("drivers="))?;
            release::parts::choose_words(word("parts="), word("checkout="), word("sdk="))?;
            let ran = release::run(has(args, "--anyway"), only, &|| account(args, events), &say, ask, job);
            if job {
                // (its number must not outlive it: a later `setup stop` would signal whoever has it then)
                setup::job_ends(macos);
            }
            {
                // (the window reads the end from the events, as everything else)
                to_file(&serde_json::json!({"kind": "end", "ok": ran.is_ok(), "error": ran.as_ref().err().map(|e| format!("{e:#}"))}));
            }
            ran?;
            if !events {
                print!("{}", setup::plan_text(&release::plan()));
            }
            Ok(0)
        }
        Some("stop") => {
            setup::stop_job(macos)?;
            Ok(0)
        }
        Some(other) => bail!("setup, setup channel [stable|experimental], setup stop, or setup run [STEP] [channel=stable|experimental] [--progress json] [user=NAME] [full_name=NAME] [autologin=on] [helper=on] [parts=released|build] [checkout=DIR] [sdk=DIR] [source=URL] [commit=HASH] [drivers=URL], not \"{other}\""),
    }
}
