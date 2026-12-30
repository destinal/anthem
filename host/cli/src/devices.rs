//! `anthem pci` and `anthem usb`: the host's devices, and passing them through to a machine.

use crate::{has, show, value};
use anthem_core::hostdev::Host;
use anthem_core::machine::Machine;
use anthem_core::passthrough;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

fn word<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

fn reasons(v: &Value) {
    for (what, start) in [("refused", "not possible"), ("warnings", "warning")] {
        for r in v[what].as_array().into_iter().flatten() {
            println!("      {start} [{}]: {}", word(r, "code"), word(r, "text"));
        }
    }
}

fn pci_text(v: &Value) {
    for d in v["devices"].as_array().into_iter().flatten() {
        let group = d["group"].as_u64().map(|g| g.to_string()).unwrap_or_else(|| "-".into());
        let mark = if d["attached"] == true { "*" } else { " " };
        println!("{mark} {}  {}  (IOMMU group {group}, driver {})", word(d, "address"), word(d, "name"), d["driver"].as_str().unwrap_or("none"));
        let with: Vec<&str> = d["group_with"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if !with.is_empty() {
            println!("      attached together with {}", with.join(", "));
        }
        reasons(d);
    }
    for d in v["missing"].as_array().into_iter().flatten() {
        println!("! {}  {}  {}", word(d, "address"), word(d, "name"), word(d, "text"));
    }
    println!("\n{}\n{}", word(&v["iommu"], "text"), word(&v["memory"], "text"));
}

fn usb_text(v: &Value) {
    for d in v["devices"].as_array().into_iter().flatten() {
        let mark = if d["connected"] == true { "*" } else { " " };
        let power = if d["at_power_on"] == true { ", connected at power-on" } else { "" };
        println!("{mark} {:<8} {}:{}  {}{power}", word(d, "port"), word(d, "vendor"), word(d, "product"), word(d, "name"));
        reasons(d);
    }
    for d in v["assigned"].as_array().into_iter().flatten() {
        if d["present"] == false {
            println!("! {:<8} {}  not connected to the host", word(d, "key"), word(d, "name"));
        }
        if let Some(e) = d["error"].as_str() {
            println!("! {:<8} {}  {e}", word(d, "key"), word(d, "name"));
        }
    }
}

/// `anthem pci|usb [ID]`, `anthem pci|usb attach|detach ID WHICH ...`
pub fn run(args: &[String]) -> Result<()> {
    let pci = args[0] == "pci";
    let host = Host::default();
    let mut words: Vec<&String> = Vec::new();
    let mut rest = args[1..].iter();
    while let Some(a) = rest.next() {
        match a.as_str() {
            "--accept" => drop(rest.next()),
            "--json" | "--at-power-on" | "--any-port" => {}
            a if a.starts_with("--") => bail!("there is no option {a} here"),
            _ => words.push(a),
        }
    }
    let what = words.first().map(|w| w.as_str()).unwrap_or("");
    if what != "attach" && what != "detach" {
        let m = words.first().map(|id| Machine::open(id)).transpose()?;
        let v = if pci { passthrough::host_pci(&host, m.as_ref()) } else { passthrough::host_usb(&host, m.as_ref()) };
        match (has(args, "--json"), pci) {
            (true, _) => show(&v),
            (_, true) => pci_text(&v),
            _ => usb_text(&v),
        }
        return Ok(());
    }
    let [_, id, which] = words[..] else {
        bail!("anthem {} {what} ID {}", args[0], if pci { "ADDRESS" } else { "PORT|VENDOR:PRODUCT" })
    };
    let mut m = Machine::open(id)?;
    let accept: Vec<&str> = value(args, "--accept").map(|a| a.split(',').collect()).unwrap_or_default();
    let v = match (pci, what) {
        (true, "attach") => passthrough::attach_pci(&host, &mut m, &json!({"address": which, "accept": accept}))?,
        (true, _) => passthrough::detach_pci(&mut m, which)?,
        (_, "attach") => {
            let options = json!({"port": which, "accept": accept, "any_port": has(args, "--any-port"), "at_power_on": has(args, "--at-power-on")});
            passthrough::attach_usb(&host, &mut m, &options)?
        }
        _ => passthrough::detach_usb(&mut m, which)?,
    };
    if has(args, "--json") {
        show(&v);
    }
    if v["ok"] == true {
        if !has(args, "--json") {
            println!("{which}: {} the machine. {}", if what == "attach" { "assigned to" } else { "removed from" }, word(&v, "note").trim());
        }
        return Ok(());
    }
    let codes: Vec<&str> = v["warnings"].as_array().into_iter().flatten().map(|w| word(w, "code")).collect();
    let how = if codes.is_empty() { String::new() } else { format!("\nTo attach it all the same: --accept {}", codes.join(",")) };
    Err(anyhow!("{}{how}", word(&v, "error")))
}
