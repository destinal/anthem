//! `anthem laptop`: the battery, the lid and the rest of a machine with laptop=on, shown and changed.

use crate::{has, pairs, show};
use anthem_core::laptop;
use anthem_core::machine::Machine;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

/// "2 h 25 min"
fn duration(minutes: i64) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, m) => format!("{h} h {m:02} min"),
    }
}

fn battery(s: &Value) -> String {
    if s["battery"] == "out" {
        return "taken out".into();
    }
    let told = &s["told"];
    let mut t = format!("{} %", s["charge"]);
    let left = told["minutes"].as_i64().filter(|m| *m >= 0).map(duration);
    match told["status"].as_str().unwrap_or("") {
        "discharging" => {
            t.push_str(", in use");
            if s["charge"].as_i64() <= told["critical"].as_i64() {
                t.push_str(", critical");
            } else if s["charge"].as_i64() <= told["low"].as_i64() {
                t.push_str(", low");
            }
            t.push_str(&left.map(|l| format!(", {l} left")).unwrap_or_default());
        }
        "charging" => t.push_str(&format!(", charging{}", left.map(|l| format!(", {l} until full")).unwrap_or_default())),
        "full" => t.push_str(", full"),
        "idle" => t.push_str(", not charging"),
        _ => {}
    }
    t
}

fn text(s: &Value) -> String {
    let mut rows: Vec<(&str, String)> = Vec::new();
    let word = |k: &str| s[k].as_str().unwrap_or("").to_string();
    if s["running"] == false {
        rows.push(("machine", "off: this is what it starts with".into()));
    }
    if s["charge"].is_i64() {
        rows.push(("battery", battery(s)));
        if let Some(full) = s["told"]["full_capacity"].as_i64() {
            let design = s["told"]["design_capacity"].as_i64().unwrap_or(0).max(1);
            rows.push(("", format!("{} charge cycles, holds {} % of what it did when new", s["told"]["cycles"], full * 100 / design)));
        }
        rows.push((
            "charge moves",
            if s["auto"] == "on" {
                format!("by itself, {} times as fast as real", s["speed"])
            } else {
                "only when set (auto=on: by itself)".into()
            },
        ));
    }
    if s["ac"].is_string() {
        rows.push(("adapter", if s["ac"] == "on" { "plugged in" } else { "unplugged" }.into()));
    }
    if s["lid"].is_string() {
        rows.push(("lid", word("lid")));
    }
    if s["brightness"].is_i64() {
        rows.push((
            "brightness",
            if s["display_off"] == true { "0 %, the display is off".into() } else { format!("{} %", s["brightness"]) },
        ));
    }
    if s["touchpad"].is_string() {
        rows.push(("touchpad", format!("{} mode", word("touchpad"))));
    }
    rows.iter().map(|(k, v)| format!("{k:<13} {v}\n")).collect()
}

/// laptop ID [--json] [KEY=VALUE ...] [BUTTON]
pub fn run(args: &[String]) -> Result<()> {
    let m = Machine::open(args.get(1).ok_or_else(|| anyhow!("which machine? (anthem list)"))?)?;
    let words: Vec<String> = args[2..].iter().filter(|a| *a != "--json").cloned().collect();
    let (changes, presses): (Vec<String>, Vec<String>) = words.into_iter().partition(|w| w.contains('='));
    let mut changes = pairs(&changes)?;
    match presses.as_slice() {
        [] => {}
        [one] => changes["press"] = json!(one),
        _ => bail!("one button at a time: {}", presses.join(", ")),
    }
    let s = if changes.as_object().is_some_and(|c| !c.is_empty()) { laptop::set(&m, &changes)? } else { laptop::state(&m)? };
    if has(args, "--json") {
        show(&s);
    } else {
        print!("{}", text(&s));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_in_words() {
        let told = json!({"status": "discharging", "minutes": 145, "low": 10, "critical": 4, "cycles": 120, "full_capacity": 52000, "design_capacity": 57000});
        let s = |charge: i64| json!({"running": true, "charge": charge, "battery": "in", "ac": "off", "auto": "off", "told": told});
        assert_eq!(battery(&s(42)), "42 %, in use, 2 h 25 min left");
        assert!(battery(&s(8)).contains(", low,") && battery(&s(3)).contains(", critical,"));
        let t = text(&s(42));
        assert!(t.contains("120 charge cycles, holds 91 %") && t.contains("unplugged"), "{t}");
    }
}
