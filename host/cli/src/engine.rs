//! `doctor`, `versions`, `engine` and `stick`: this computer's checks, the versions of macOS there
//! are, the Anathema checkout that builds each one's sticks, and a machine's stick built anew for its settings.

use anthem_core::machine::Machine;
use anthem_core::versions::{self, Version};
use anthem_core::{doctor, engine};
use anyhow::{anyhow, bail, Result};
use serde_json::Value;

fn has(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn show(v: &Value) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
}

/// The checks; the exit status is the worst of them (0 fine, 1 a warning, 2 a stop).
pub fn doctor(args: &[String]) -> Result<i32> {
    let v = doctor::run();
    if has(args, "--json") {
        show(&v);
    } else {
        print!("{}", doctor::text_of(&v));
    }
    Ok(v["exit"].as_i64().unwrap_or(0) as i32)
}

/// The versions there are, and how far each is here.
pub fn versions(args: &[String]) -> Result<i32> {
    if args.get(1).is_some_and(|a| a == "default") {
        let v = versions::set_default(args.get(2).ok_or_else(|| anyhow!("versions default BUILD (anthem versions lists them)"))?)?;
        println!("{} is meant where none is named", v.label());
        return Ok(0);
    }
    let all = versions::describe();
    if has(args, "--json") {
        show(&all);
        return Ok(0);
    }
    for v in all.as_array().into_iter().flatten() {
        let word = |k: &str| v[k].as_str().unwrap_or("");
        let here = if v["running"] == true {
            "being set up"
        } else if v["ready"] == true {
            "set up"
        } else if v["begun"] == true {
            "set-up begun"
        } else {
            "not set up"
        };
        let usual = if v["default"] == true { "; meant where none is named" } else { "" };
        println!("{:<10} {:<16} {}, {here}{usual}\n           {}", word("build"), word("name"), word("state"), word("about"));
        if v["unfinished"].is_string() && v["ready"] == false {
            println!("           {}", word("unfinished"));
        }
        let kdk = if v["build"] == "release" { String::new() } else { format!("Kernel Debug Kit {}; ", word("kdk")) };
        println!("           {kdk}its folder: {}", word("folder"));
    }
    Ok(0)
}

fn engine_text(d: &Value) -> String {
    let mut s = format!("{}, {}\n", d["macos"]["label"].as_str().unwrap_or(""), d["macos"]["state"].as_str().unwrap_or(""));
    if d["set"] == true {
        let word = |k: &str| d[k].as_str().unwrap_or("not set").to_string();
        let changed = match d["changed"].as_u64().unwrap_or(0) {
            0 => String::new(),
            n => format!(", {n} files changed"),
        };
        s.push_str(&format!("Anathema checkout: {} ({} at {}{changed})\n", word("checkout"), word("branch"), word("commit")));
        s.push_str(&format!("Kernel Debug Kit:  {} in {}\n", d["macos"]["kdk"].as_str().unwrap_or(""), word("kdk")));
        s.push_str(&format!("SDK:               {}\n", word("sdk")));
        let can: Vec<&str> = d["can"].as_object().into_iter().flatten().filter(|(_, v)| **v == true).map(|(k, _)| k.as_str()).collect();
        s.push_str(&format!("It can build:      {}\n", if can.is_empty() { "nothing".to_string() } else { can.join(", ") }));
    }
    for m in d["missing"].as_array().into_iter().flatten() {
        s.push_str(&format!("Missing: {}\n", m.as_str().unwrap_or("")));
    }
    if d["set"] == true && d["missing"].as_array().is_some_and(Vec::is_empty) {
        s.push_str("Ready to build sticks (anthem stick ID build)\n");
    }
    s
}

pub fn engine(args: &[String], pairs: &dyn Fn(&[String]) -> Result<Value>) -> Result<i32> {
    let words: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let v = match words.get(1).map(|w| w.as_str()) {
        None => Version::named_or_default(None)?,
        Some(w) if w.starts_with("macos=") => Version::named(&w["macos=".len()..])?,
        Some("set") => {
            let set: Vec<String> = words[2..].iter().map(|w| w.to_string()).collect();
            if set.is_empty() {
                bail!("engine set checkout=FOLDER [work=FOLDER] [kdk=FOLDER] [sdk=FOLDER] [macos=BUILD]");
            }
            engine::set(&pairs(&set)?)?
        }
        Some(other) => bail!("engine [macos=BUILD], or engine set KEY=FOLDER ..., not \"{other}\""),
    };
    let d = engine::describe(&v);
    if has(args, "--json") {
        show(&d);
    } else {
        print!("{}", engine_text(&d));
    }
    Ok(if d["missing"].as_array().is_some_and(Vec::is_empty) { 0 } else { 1 })
}

pub fn stick(args: &[String]) -> Result<i32> {
    let mut m = Machine::open(args.get(1).ok_or_else(|| anyhow!("which machine? (anthem list)"))?)?;
    match args.get(2).map(String::as_str) {
        None | Some("--json") => {
            let mut v = serde_json::json!({"file": m.stick(), "boot_uuid": engine::boot_uuid(&m.stick()).ok(), "built": m.meta["stick"], "macos": m.macos().json()});
            let want: serde_json::Map<String, Value> =
                engine::stick_switches(m.settings()).into_iter().map(|(k, s)| (k.to_string(), Value::String(s))).collect();
            // (a stick built before a setting changed that it depends on: said, so that it is built anew)
            let other = v["macos"]["stick"].is_string() && v["macos"]["stick"] != v["macos"]["stick_wanted"];
            v["stale"] = Value::Bool(
                other || (m.meta["stick"]["switches"].is_object() && m.meta["stick"]["switches"] != Value::Object(want.clone())),
            );
            v["switches_for_settings"] = Value::Object(want);
            show(&v);
        }
        Some("build") => {
            engine::build_stick(&mut m, &|line| println!("{line}"))?;
        }
        Some(other) => bail!("stick ID, or stick ID build, not \"{other}\""),
    }
    Ok(0)
}
