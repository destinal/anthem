//! `setup`: from an empty work folder to a system disk, a step at a time, each one resumable.

use anthem_core::setup::{self, Licence};
use anyhow::{bail, Result};
use serde_json::Value;
use std::io::{BufRead, IsTerminal, Write};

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

fn replay(file: &std::path::Path) -> Result<i32> {
    let _lock = setup::hold()?.ok_or_else(|| anyhow::anyhow!("a set-up is running already"))?;
    let ms = std::env::var("ANTHEM_SETUP_REPLAY_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(20u64);
    let say = |v: &Value| {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(setup::events_file()) {
            let _ = writeln!(f, "{v}");
        }
    };
    for line in std::fs::read_to_string(file)?.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        say(&v);
        if v["kind"] == "licence" {
            let word = |k: &str| v[k].as_str().unwrap_or("").to_string();
            let l = Licence { what: word("what"), text: String::new(), sha256: word("sha256"), file: word("file").into() };
            if !setup::await_answer(&l) {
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

pub fn run(args: &[String], pairs: &dyn Fn(&[String]) -> Result<Value>) -> Result<i32> {
    let json = has(args, "--json");
    match args.get(1).map(String::as_str) {
        None | Some("--json") => {
            let p = setup::plan();
            if json {
                println!("{}", serde_json::to_string_pretty(&p)?);
            } else {
                print!("{}", setup::plan_text(&p));
            }
            Ok(if p["ready"] == true { 0 } else { 1 })
        }
        Some("use") => {
            let words: Vec<String> = args[2..].iter().filter(|a| a.contains('=')).cloned().collect();
            if words.is_empty() {
                bail!("setup use installer=FILE");
            }
            setup::use_own(&pairs(&words)?)?;
            print!("{}", setup::plan_text(&setup::plan()));
            Ok(0)
        }
        Some("run") => {
            // --job: as the window starts it - everything said goes into the system folder's events file,
            // a licence is answered through that folder (setup::answer)
            let job = has(args, "--job");
            if job {
                setup::job_begins()?;
                // ANTHEM_SETUP_REPLAY=FILE (for trying the window): no step is run; the events recorded in FILE
                // (a set-up's --progress json) are said again, ANTHEM_SETUP_REPLAY_MS apart (20), and a licence
                // among them is really waited on
                if let Some(file) = std::env::var_os("ANTHEM_SETUP_REPLAY") {
                    return replay(std::path::Path::new(&file));
                }
            }
            let events = job || value(args, "--progress") == Some("json");
            let to_file = |v: &Value| {
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(setup::events_file()) {
                    let _ = writeln!(f, "{v}");
                }
            };
            let only = args.get(2).filter(|a| !a.starts_with("--") && !a.contains('=')).map(String::as_str);
            let until = value(args, "--until");
            let kinds = args.iter().find_map(|a| a.strip_prefix("kinds=")).unwrap_or("desktop");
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
                let _ = std::fs::create_dir_all(setup::system_dir());
                let _ = std::fs::write(setup::events_file(), b"");
            }
            let ask: &dyn Fn(&Licence) -> bool = if job {
                &setup::await_answer
            } else if events {
                &ask_on_stdin
            } else {
                &ask_in_terminal
            };
            let ran = setup::run_steps(only, until, kinds, &say, ask, job);
            if job {
                // (its number must not outlive it: a later `setup stop` would signal whoever has it then)
                setup::job_ends();
            }
            {
                // (the window reads the end from the events, as everything else)
                to_file(&serde_json::json!({"kind": "end", "ok": ran.is_ok(), "error": ran.as_ref().err().map(|e| format!("{e:#}"))}));
            }
            ran?;
            if !events {
                print!("{}", setup::plan_text(&setup::plan()));
            }
            Ok(0)
        }
        Some("stop") => {
            setup::stop_job()?;
            Ok(0)
        }
        Some(other) => bail!("setup, setup stop, setup run [STEP] [--until STEP] [kinds=desktop|headless|both] [--progress json], or setup use installer=FILE, not \"{other}\""),
    }
}
