//! Laptop mode (laptop=on): the machine's battery, power adapter, lid, sleep button, panel
//! brightness and touchpad. They are devices of Anthem's own QEMU whose state this computer sets
//! while the guest runs; QEMU has no more of them than that state, so who may change it and where
//! it is written down is settled here.
//!
//! - QEMU holds the truth while the machine runs. `set` changes it over the machine's protocol,
//!   and so may anybody else (`anthem qmp`); the guest changes the brightness by itself.
//! - `laptop.json` in the machine's folder is what the next start is given: the charge, whether
//!   the adapter is plugged in, the lid, the brightness, and how the charge moves by itself.
//!   `set` on a machine that is off changes that alone.
//! - The brightness is the guest's to say, as on a real laptop: it is read, never set here. What a
//!   hand has is the keyboard's two brightness keys, and the guest does what it likes with them.
//! - `laptop.json` in the run folder is the whole state as it was last read from QEMU, for whoever
//!   looks at it often (the window). The machine's run writes it (`watch`: twice a second, and at
//!   once when the guest changed the brightness), and `set`.
//! - Both files are written under one lock, with QEMU read while it is held: a reading never
//!   goes back behind a change made by another program.
//! - The charge moves by itself (auto=on) in the machine's run, so it goes on with no window open
//!   and ends with the machine: by the rate the guest is told, which `speed` multiplies. macOS's
//!   own estimate of the time left is therefore right at any speed.

use crate::machine::Machine;
use crate::qmp::{Endpoint, Qmp};
use crate::settings;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The monitor the machine's run has for this alone (it waits on it for the guest's changes).
pub const MONITOR: &str = "laptop-qmp";
const FILE: &str = "laptop.json";

/// What can be pressed once (taps are the touchpad's, tap2 with two fingers).
const BUTTONS: &[&str] = &["sleep", "power", "brightness-up", "brightness-down", "tap", "tap2"];

/// What the battery gives and takes when speed is 1, in mW: about 6 hours of use, under 2 to charge.
const DISCHARGE: i64 = 9_000;
const CHARGE: i64 = 30_000;
/// The most the device takes as a rate.
const MOST: i64 = 1_000_000;

/// The state a machine that was never changed starts with.
fn fresh() -> Value {
    json!({"charge": 80, "ac": "on", "battery": "in", "lid": "open", "brightness": 100, "auto": "off", "speed": 1})
}

/// The settings' parts, each with the devices it is made of.
const PARTS: &[(&str, &[&str])] = &[
    ("laptop_battery", &["acpi-battery", "acpi-ac-adapter"]),
    ("laptop_lid", &["acpi-lid"]),
    ("laptop_backlight", &["acpi-backlight"]),
    ("laptop_touchpad", &["intel-lpss-i2c", "i2c-hid-touchpad"]),
];

/// The QEMU devices laptop mode takes with these settings.
pub fn devices(s: &Value) -> Vec<&'static str> {
    if !settings::on(s, "laptop") {
        return Vec::new();
    }
    let mut d = vec!["acpi-sleep-button"];
    d.extend(PARTS.iter().filter(|(key, _)| settings::on(s, key)).flat_map(|(_, d)| d.iter()));
    d
}

/// Those of `wanted` that a QEMU's `-device help` does not list.
pub fn missing(help: &str, wanted: &[&'static str]) -> Vec<&'static str> {
    wanted.iter().filter(|d| !help.contains(&format!("name \"{d}\""))).copied().collect()
}

/// The rates (discharging, charging) the guest is told.
fn rates(state: &Value) -> (i64, i64) {
    let by = if state["auto"] == "on" { state["speed"].as_i64().unwrap_or(1).max(1) } else { 1 };
    ((DISCHARGE * by).min(MOST), (CHARGE * by).min(MOST))
}

/// The arguments of QEMU's command line for a machine with these settings and the state it was left in.
pub fn arguments(s: &Value, kept: &Value) -> Vec<String> {
    if !settings::on(s, "laptop") {
        return Vec::new();
    }
    let mut k = fresh();
    merge(&mut k, kept);
    let is = |key: &str, word: &str| if k[key] == word { "on" } else { "off" };
    let mut d = Vec::new();
    if settings::on(s, "laptop_battery") {
        let (out, back) = rates(&k);
        d.push(format!(
            "acpi-battery,id=battery0,charge={},present={},design-capacity={},full-capacity={},cycles={},discharge-rate={out},charge-rate={back}",
            k["charge"],
            is("battery", "in"),
            settings::int(s, "battery_design"),
            settings::int(s, "battery_full"),
            settings::int(s, "battery_cycles"),
        ));
        d.push(format!("acpi-ac-adapter,id=ac0,online={}", is("ac", "on")));
    }
    if settings::on(s, "laptop_lid") {
        d.push(format!("acpi-lid,id=lid0,open={}", is("lid", "open")));
    }
    d.push("acpi-sleep-button,id=sleep0".into());
    if settings::on(s, "laptop_backlight") {
        d.push(format!("acpi-backlight,id=backlight0,brightness={}", k["brightness"]));
    }
    if settings::on(s, "laptop_touchpad") {
        // (at 00:15.0, as on real laptops. pointer: the pad takes the screen's mouse only where the machine has no
        // other pointing device - it would take the clicks from the tablet otherwise)
        d.push("intel-lpss-i2c,id=lpss0,addr=0x15".into());
        let alone = if settings::text(s, "input") == "none" { "on" } else { "off" };
        d.push(format!("i2c-hid-touchpad,id=touchpad0,bus=lpss0.0,pointer={alone}"));
    }
    d.into_iter().flat_map(|d| ["-device".to_string(), d]).collect()
}

// ---- what can be changed

/// A change of `key` as asked for from outside: what `check` takes, but for what only the guest sets.
fn asked(key: &str, value: &Value) -> Result<Value> {
    if key == "brightness" {
        bail!("brightness is read-only: the guest sets the panel's backlight level. brightness-up and brightness-down send the brightness keys");
    }
    check(key, value)
}

/// A value for `key` as given, checked and in one form.
pub fn check(key: &str, value: &Value) -> Result<Value> {
    let text = match value {
        Value::String(s) => s.trim().to_string(),
        other => other.to_string(),
    };
    let number = |min: i64, max: i64| match text.trim_end_matches('%').parse::<i64>() {
        Ok(n) if (min..=max).contains(&n) => Ok(json!(n)),
        _ => Err(anyhow!("{key}: a number from {min} to {max}, not \"{text}\"")),
    };
    let word = |words: &[&str]| {
        if words.contains(&text.as_str()) {
            Ok(json!(text))
        } else {
            Err(anyhow!("{key}: {}, not \"{text}\"", words.join(" or ")))
        }
    };
    match key {
        "charge" | "brightness" => number(0, 100),
        "speed" => number(1, 100),
        "ac" | "auto" => word(&["on", "off"]),
        "battery" => word(&["in", "out"]),
        "lid" => word(&["open", "closed"]),
        "press" if BUTTONS.contains(&text.as_str()) => Ok(json!(text)),
        "press" => bail!("there is no button \"{text}\": {}", BUTTONS.join(", ")),
        "move" | "scroll" => {
            let xy: Vec<i64> = text.split(',').filter_map(|n| n.trim().parse().ok()).collect();
            if xy.len() != 2 || xy.iter().any(|n| !(-100..=100).contains(n)) {
                bail!("{key}: how far to the right and down, in percent of the touchpad, as 20,-10; not \"{text}\"");
            }
            Ok(json!(xy))
        }
        _ => bail!(
            "\"{key}\" is nothing a laptop has here: charge, ac, battery, lid, auto, speed; move and scroll on the touchpad"
        ),
    }
}

/// The device a key is of, and what to say when the machine has none.
fn device_of(key: &str, value: &Value) -> (&'static str, &'static str) {
    match key {
        "charge" | "battery" | "auto" | "speed" => ("battery0", "battery (laptop_battery=off)"),
        "ac" => ("ac0", "power adapter (laptop_battery=off)"),
        "lid" => ("lid0", "lid (laptop_lid=off)"),
        "move" | "scroll" => ("touchpad0", "touchpad (laptop_touchpad=off)"),
        _ => match value.as_str().unwrap_or("") {
            "sleep" => ("sleep0", "sleep button"),
            "power" => ("", ""),
            "tap" | "tap2" => ("touchpad0", "touchpad (laptop_touchpad=off)"),
            _ => ("backlight0", "brightness keys (laptop_backlight=off)"),
        },
    }
}

fn put(q: &mut Qmp, device: &str, property: &str, value: Value) -> Result<()> {
    q.cmd("qom-set", json!({"path": format!("/machine/peripheral/{device}"), "property": property, "value": value})).map(|_| ())
}

fn apply(q: &mut Qmp, key: &str, value: &Value) -> Result<()> {
    match key {
        "charge" => put(q, "battery0", "charge", value.clone()),
        "battery" => put(q, "battery0", "present", json!(value == "in")),
        "ac" => put(q, "ac0", "online", json!(value == "on")),
        "lid" => put(q, "lid0", "open", json!(value == "open")),
        "press" => match value.as_str().unwrap_or("") {
            "sleep" => put(q, "sleep0", "press", json!(true)),
            "power" => q.cmd("system_powerdown", Value::Null).map(|_| ()),
            "brightness-up" => put(q, "backlight0", "key", json!("up")),
            "brightness-down" => put(q, "backlight0", "key", json!("down")),
            "tap" => stroke(q, 1, (0, 0)),
            _ => stroke(q, 2, (0, 0)),
        },
        "move" | "scroll" => {
            let by = |i: usize| value[i].as_i64().unwrap_or(0);
            stroke(q, if key == "move" { 1 } else { 2 }, (by(0), by(1)))
        }
        _ => Ok(()),
    }
}

// ---- the files

struct Place {
    dir: PathBuf,
    run: PathBuf,
}

impl Place {
    fn of(m: &Machine) -> Place {
        Place { dir: m.dir.clone(), run: m.run_dir() }
    }

    /// One at a time, whichever program: until what is returned is dropped.
    fn lock(&self) -> Result<std::fs::File> {
        let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(self.dir.join("laptop.lock"))?;
        f.lock()?;
        Ok(f)
    }

    fn kept(&self) -> Value {
        let mut k = fresh();
        merge(&mut k, &read_json(&self.dir.join(FILE)));
        k
    }

    fn keep(&self, changes: &Value) -> Result<()> {
        let before = self.kept();
        let mut k = before.clone();
        merge(&mut k, changes);
        if k != before {
            write_json(&self.dir.join(FILE), &k)?;
        }
        Ok(())
    }

    /// The state as just read from QEMU, written down: for the window, and for the next start.
    fn note(&self, state: &Value) -> Result<()> {
        let file = self.run.join(FILE);
        if read_json(&file) != *state {
            write_json(&file, state)?;
        }
        let mut k = state.clone();
        // (the guest turns the panel off as its display sleeps: the next start has the brightness from before)
        if k["brightness"] == 0 {
            k.as_object_mut().unwrap().remove("brightness");
        }
        self.keep(&k)
    }
}

fn read_json(file: &Path) -> Value {
    std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null)
}

fn write_json(file: &Path, v: &Value) -> Result<()> {
    let new = file.with_extension("json.new");
    std::fs::write(&new, crate::jsonfmt::to_string(v))?;
    std::fs::rename(new, file)?;
    Ok(())
}

/// The keys a state is made of, taken over from `from` where they are there and in order.
fn merge(into: &mut Value, from: &Value) {
    let keys: Vec<String> = fresh().as_object().unwrap().keys().cloned().collect();
    for k in keys {
        if let Some(Ok(v)) = from.get(&k).map(|v| check(&k, v)) {
            into[&k] = v;
        }
    }
}

/// What `qemu::plan` gives the next start (`arguments`).
pub fn kept(m: &Machine) -> Value {
    Place::of(m).kept()
}

// ---- the state

/// The state of a running machine, from its QEMU: the keys that can be set, for the devices it has, and
/// "told", what the guest is told of the battery.
fn read(q: &mut Qmp, kept: &Value) -> Result<Value> {
    let there = q.cmd("qom-list", json!({"path": "/machine/peripheral"}))?;
    let has = |id: &str| there.as_array().is_some_and(|a| a.iter().any(|p| p["name"] == id));
    let mut get =
        |device: &str, property: &str| q.cmd("qom-get", json!({"path": format!("/machine/peripheral/{device}"), "property": property}));
    let mut v = json!({"running": true});
    if has("battery0") {
        v["charge"] = get("battery0", "charge")?;
        v["battery"] = json!(if get("battery0", "present")? == true { "in" } else { "out" });
        v["auto"] = kept["auto"].clone();
        v["speed"] = kept["speed"].clone();
        let mut told = Map::new();
        for (key, property) in [
            ("status", "status"),
            ("minutes", "time-remaining"),
            ("cycles", "cycles"),
            ("design_capacity", "design-capacity"),
            ("full_capacity", "full-capacity"),
            ("low", "low-level"),
            ("critical", "critical-level"),
        ] {
            told.insert(key.into(), get("battery0", property)?);
        }
        let rate = match told["status"].as_str() {
            Some("discharging") => get("battery0", "discharge-rate")?,
            Some("charging") => get("battery0", "charge-rate")?,
            _ => json!(0),
        };
        told.insert("rate".into(), rate);
        v["told"] = Value::Object(told);
    }
    if has("ac0") {
        v["ac"] = json!(if get("ac0", "online")? == true { "on" } else { "off" });
    }
    if has("lid0") {
        v["lid"] = json!(if get("lid0", "open")? == true { "open" } else { "closed" });
    }
    if has("backlight0") {
        v["brightness"] = get("backlight0", "brightness")?;
        v["display_off"] = json!(v["brightness"] == 0);
    }
    if has("touchpad0") {
        v["touchpad"] = get("touchpad0", "mode")?;
    }
    if !has("sleep0") && v.as_object().unwrap().len() == 1 {
        bail!("the machine was started without laptop mode: with laptop=on it has it from its next start");
    }
    Ok(v)
}

fn off(m: &Machine, kept: &Value) -> Value {
    let on = |key: &str| settings::on(m.settings(), key);
    let mut v = json!({"running": false});
    let mut take = |keys: &[&str]| keys.iter().for_each(|k| v[*k] = kept[*k].clone());
    if on("laptop_battery") {
        take(&["charge", "battery", "ac", "auto", "speed"]);
    }
    if on("laptop_lid") {
        take(&["lid"]);
    }
    if on("laptop_backlight") {
        take(&["brightness"]);
    }
    v
}

fn need_on(m: &Machine) -> Result<()> {
    if !settings::on(m.settings(), "laptop") {
        bail!("laptop mode is off for this machine: anthem set {} laptop=on", m.id);
    }
    Ok(())
}

fn monitor(m: &Machine) -> Result<Qmp> {
    let e = m.endpoints().find("qmp").ok_or_else(|| anyhow!("the machine is just being switched on or off: try again in a moment"))?;
    Qmp::connect(&e, Duration::from_secs(3))
}

/// The state now: a running machine's from its QEMU, else the one it starts with.
pub fn state(m: &Machine) -> Result<Value> {
    let p = Place::of(m);
    if m.running() {
        return read(&mut monitor(m)?, &p.kept());
    }
    need_on(m)?;
    Ok(off(m, &p.kept()))
}

/// The state as it was last written down (half a second old at most), without asking QEMU: for who asks often.
/// None: a machine without laptop mode (a running one: started without it).
pub fn seen(m: &Machine) -> Option<Value> {
    let p = Place::of(m);
    if crate::runner::run_lives(&m.dir) {
        let v = read_json(&p.run.join(FILE));
        if v.is_object() {
            return Some(v);
        }
        // (its QEMU was not asked yet)
        return m.endpoints().find(MONITOR).map(|_| json!({"running": true, "starting": true}));
    }
    settings::on(m.settings(), "laptop").then(|| off(m, &p.kept()))
}

/// Changes the state, `changes` as {"charge": 42, "ac": "off", ...}; "press" is a button or key pressed once,
/// after the rest. Nothing is changed when one of them is refused here. The state after it.
pub fn set(m: &Machine, changes: &Value) -> Result<Value> {
    let Some(changes) = changes.as_object().filter(|c| !c.is_empty()) else { bail!("what to change is given as KEY=VALUE") };
    let mut checked = Map::new();
    for (k, v) in changes {
        checked.insert(k.clone(), asked(k, v)?);
    }
    let p = Place::of(m);
    let momentary = |k: &str| matches!(k, "press" | "move" | "scroll");
    let running = m.running();
    if !running && m.suspended() {
        bail!("the machine is suspended: its laptop is as it was then until it is resumed (anthem resume {})", m.id);
    }
    if !running {
        need_on(m)?;
        if checked.keys().any(|k| momentary(k)) {
            bail!("the machine is switched off: its buttons, keys and touchpad are there while it runs");
        }
        let _lock = p.lock()?;
        let now = off(m, &p.kept());
        for (k, v) in &checked {
            if now.get(k).is_none() {
                bail!("this machine has no {}", device_of(k, v).1);
            }
        }
        p.keep(&Value::Object(checked))?;
        return Ok(off(m, &p.kept()));
    }
    let _lock = p.lock()?;
    let mut q = monitor(m)?;
    let there = q.cmd("qom-list", json!({"path": "/machine/peripheral"}))?;
    let has = |id: &str| id.is_empty() || there.as_array().is_some_and(|a| a.iter().any(|p| p["name"] == id));
    if !has("sleep0") {
        read(&mut q, &p.kept())?;
    }
    for (k, v) in &checked {
        let (device, what) = device_of(k, v);
        if !has(device) {
            bail!("this machine has no {what}");
        }
    }
    for (k, v) in checked.iter().filter(|(k, _)| !momentary(k)) {
        apply(&mut q, k, v)?;
    }
    let mut kept = p.kept();
    if checked.contains_key("auto") || checked.contains_key("speed") {
        // (what the guest is told goes with it, so that its own estimate of the time is right)
        merge(&mut kept, &Value::Object(checked.clone()));
        let (out, back) = rates(&kept);
        put(&mut q, "battery0", "discharge-rate", json!(out))?;
        put(&mut q, "battery0", "charge-rate", json!(back))?;
    }
    for (k, v) in checked.iter().filter(|(k, _)| momentary(k)) {
        apply(&mut q, k, v)?;
    }
    let now = read(&mut q, &kept)?;
    p.note(&now)?;
    Ok(now)
}

// ---- the touchpad

/// Fingers on the touchpad at one moment: [{"slot": 0, "what": "begin"|"move"|"end", "x": 0.5, "y": 0.5}], x and y
/// from 0 to 1 from the left and the top.
pub fn touch(m: &Machine, fingers: &Value) -> Result<()> {
    let events: Vec<Value> = fingers.as_array().into_iter().flatten().flat_map(finger).collect();
    if events.is_empty() {
        return Ok(());
    }
    monitor(m)?.cmd("input-send-event", json!({ "events": events })).map(|_| ())
}

fn finger(f: &Value) -> Vec<Value> {
    let slot = f["slot"].as_i64().unwrap_or(0).clamp(0, 4);
    let what = f["what"].as_str().unwrap_or("move");
    let event = |kind: &str, axis: &str, value: i64| json!({"type": "mtt", "data": {"type": kind, "slot": slot, "tracking-id": slot, "axis": axis, "value": value}});
    let at = |axis: &str| (f[axis].as_f64().unwrap_or(0.5).clamp(0.0, 1.0) * 32767.0) as i64;
    match what {
        "end" => vec![event("end", "x", 0)],
        "begin" => vec![event("begin", "x", 0), event("data", "x", at("x")), event("data", "y", at("y"))],
        _ => vec![event("data", "x", at("x")), event("data", "y", at("y"))],
    }
}

/// One to two fingers put down, moved by so much of the pad (percent) and lifted; not moved: a tap.
fn stroke(q: &mut Qmp, fingers: i64, by: (i64, i64)) -> Result<()> {
    let mut send = |what: &str, part: f64| {
        let events: Vec<Value> = (0..fingers)
            .flat_map(|slot| {
                // (from where the way across fits on the pad; the fingers side by side)
                let from = |by: i64| 0.5 - by as f64 / 200.0;
                let x = from(by.0) + by.0 as f64 / 100.0 * part + slot as f64 * 0.15;
                finger(&json!({"slot": slot, "what": what, "x": x, "y": from(by.1) + by.1 as f64 / 100.0 * part}))
            })
            .collect();
        q.cmd("input-send-event", json!({ "events": events }))
    };
    send("begin", 0.0)?;
    if by != (0, 0) {
        const STEPS: u32 = 20;
        for n in 1..=STEPS {
            std::thread::sleep(Duration::from_millis(12));
            send("move", n as f64 / STEPS as f64)?;
        }
    }
    std::thread::sleep(Duration::from_millis(50));
    send("end", 1.0).map(|_| ())
}

// ---- the machine's run

/// The charge that moves by itself. QEMU has whole percents: the parts of one are counted here.
#[derive(Default)]
struct Drain {
    shown: i64,
    level: f64,
}

impl Drain {
    /// The charge after `seconds` more, from the one QEMU has now (another than this last made it: set by
    /// somebody, counted on from there). `rate` in mW, `full` in mWh.
    fn step(&mut self, now: i64, status: &str, rate: f64, full: f64, seconds: f64) -> i64 {
        if now != self.shown {
            *self = Drain { shown: now, level: now as f64 };
        }
        let by = rate * seconds / 3600.0 / full.max(1.0) * 100.0;
        self.level = match status {
            "discharging" => self.level - by,
            "charging" => self.level + by,
            _ => return now,
        }
        .clamp(0.0, 100.0);
        // (only by whole percents either way: plugging in does not make it jump)
        if self.level <= (self.shown - 1) as f64 {
            self.shown = self.level.ceil() as i64;
        } else if self.level >= (self.shown + 1) as f64 {
            self.shown = self.level.floor() as i64;
        }
        self.shown
    }
}

/// In the machine's run, as long as it lasts: the state is written down as it changes, and the charge moves.
pub fn watch(m: &Machine, end: Endpoint, stop: Arc<AtomicBool>) {
    if !settings::on(m.settings(), "laptop") {
        return;
    }
    let p = Place::of(m);
    std::thread::spawn(move || {
        while !stop.load(Ordering::SeqCst) {
            if let Ok(mut q) = Qmp::connect(&end, Duration::from_secs(2)) {
                let _ = follow(&mut q, &p, &stop);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    });
}

fn follow(q: &mut Qmp, p: &Place, stop: &AtomicBool) -> Result<()> {
    let mut drain = Drain::default();
    let mut last = Instant::now();
    let mut charge = i64::MAX;
    let mut raised = false;
    while !stop.load(Ordering::SeqCst) {
        let lock = p.lock()?;
        let mut now = read(q, &p.kept())?;
        let seconds = last.elapsed().as_secs_f64();
        last = Instant::now();
        // (a guest that is held still uses nothing)
        if now["auto"] == "on" && now["battery"] == "in" && q.cmd("query-status", Value::Null)?["status"] == "running" {
            let told = &now["told"];
            let number = |v: &Value| v.as_f64().unwrap_or(0.0);
            let was = now["charge"].as_i64().unwrap_or(0);
            let is = drain.step(was, told["status"].as_str().unwrap_or(""), number(&told["rate"]), number(&told["full_capacity"]), seconds);
            if is != was {
                put(q, "battery0", "charge", json!(is))?;
                now = read(q, &p.kept())?;
            }
        }
        // macOS does not believe a charge that goes up while the adapter is out: once it has made its estimate of the
        // time left, it goes on showing the lower one (27.3, pmset and the menu bar). So the adapter is put in for a
        // moment once the new charge has settled; nobody reads the state meanwhile, the lock is held.
        let is = now["charge"].as_i64().unwrap_or(0);
        if now["ac"] != "off" || now["battery"] != "in" {
            raised = false;
        } else if is > charge {
            raised = true;
        } else if raised {
            raised = false;
            put(q, "ac0", "online", json!(true))?;
            std::thread::sleep(Duration::from_millis(250));
            put(q, "ac0", "online", json!(false))?;
        }
        charge = is;
        p.note(&now)?;
        drop(lock);
        // until the guest says something (its brightness changed), half a second at most
        q.wait(Duration::from_millis(500))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_follow_the_settings() {
        assert!(arguments(&json!({}), &Value::Null).is_empty());
        assert!(arguments(&json!({"laptop_lid": "on", "battery_full": 40000}), &json!({"charge": 5})).is_empty());
        let all = arguments(&json!({"laptop": "on"}), &Value::Null);
        assert_eq!(all.iter().filter(|a| *a == "-device").count(), 7, "{all:?}");
        assert!(all[1].starts_with("acpi-battery,id=battery0,charge=80,present=on,design-capacity=57000,full-capacity=52000,cycles=120,"));
        assert!(all.last().unwrap().ends_with("pointer=off"));
        let left = json!({"charge": 5, "ac": "off", "battery": "out", "lid": "closed", "brightness": 30, "auto": "on", "speed": 10});
        let some =
            arguments(&json!({"laptop": "on", "laptop_touchpad": "off", "battery_full": 40000, "battery_cycles": 900}), &left).join(" ");
        assert_eq!(
            some,
            "-device acpi-battery,id=battery0,charge=5,present=off,design-capacity=57000,full-capacity=40000,cycles=900,discharge-rate=90000,charge-rate=300000 \
             -device acpi-ac-adapter,id=ac0,online=off -device acpi-lid,id=lid0,open=off -device acpi-sleep-button,id=sleep0 \
             -device acpi-backlight,id=backlight0,brightness=30"
        );
        assert_eq!(
            devices(&json!({"laptop": "on", "laptop_battery": "off", "laptop_lid": "off", "laptop_touchpad": "off"})),
            ["acpi-sleep-button", "acpi-backlight"]
        );
        assert!(arguments(&json!({"laptop": "on", "input": "none"}), &Value::Null).last().unwrap().ends_with("pointer=on"));
    }

    #[test]
    fn a_qemu_without_the_devices_is_told() {
        let help = "name \"acpi-erst\", bus PCI\nname \"acpi-lid\", bus ISA\n";
        assert_eq!(missing(help, &["acpi-lid", "acpi-battery"]), ["acpi-battery"]);
    }

    #[test]
    fn values_are_checked() {
        assert_eq!(check("charge", &json!(42)).unwrap(), json!(42));
        assert_eq!(check("charge", &json!("42%")).unwrap(), json!(42));
        assert!(check("charge", &json!(101)).is_err());
        assert!(check("lid", &json!("shut")).is_err());
        assert_eq!(check("move", &json!("20, -10")).unwrap(), json!([20, -10]));
        assert!(check("move", &json!("20")).is_err());
        assert!(check("running", &json!(true)).is_err());
        // a damaged file does not stop a start
        let mut k = fresh();
        merge(&mut k, &json!({"charge": 900, "lid": 3, "ac": "off"}));
        assert_eq!((&k["charge"], &k["lid"], &k["ac"]), (&json!(80), &json!("open"), &json!("off")));
    }

    #[test]
    fn the_charge_moves_by_the_rate() {
        // 9 W of 52 Wh: a percent in 208 seconds
        let mut d = Drain::default();
        assert_eq!(d.step(50, "discharging", 9000.0, 52000.0, 200.0), 50);
        assert_eq!(d.step(50, "discharging", 9000.0, 52000.0, 10.0), 49);
        // plugged in: no jump back, and up once a whole percent more is there
        assert_eq!(d.step(49, "charging", 30000.0, 52000.0, 1.0), 49);
        assert_eq!(d.step(49, "charging", 30000.0, 52000.0, 65.0), 50);
        // set by somebody: on from there
        assert_eq!(d.step(10, "discharging", 9000.0, 52000.0, 0.5), 10);
        assert_eq!(d.step(10, "discharging", 900000.0, 52000.0, 60.0), 0);
        assert_eq!(d.step(0, "discharging", 900000.0, 52000.0, 60.0), 0);
        assert_eq!(d.step(99, "charging", 900000.0, 52000.0, 60.0), 100);
        assert_eq!(d.step(100, "full", 0.0, 52000.0, 60.0), 100);
    }

    #[test]
    fn the_backlight_level_is_the_guests() {
        let e = asked("brightness", &json!(40)).unwrap_err().to_string();
        assert!(e.contains("read-only") && e.contains("brightness-up"), "{e}");
        // the brightness keys are the keyboard's, and what the guest set is still kept for the next start
        assert!(asked("press", &json!("brightness-up")).is_ok() && asked("charge", &json!(40)).is_ok());
        let mut k = fresh();
        assert_eq!(k["brightness"], 100);
        merge(&mut k, &json!({"brightness": 40}));
        assert_eq!(k["brightness"], 40);
    }

    #[test]
    fn a_sleeping_display_is_not_what_is_kept() {
        let d = std::env::temp_dir().join(format!("anthem-laptop-{}", std::process::id()));
        let p = Place { dir: d.clone(), run: d.join("run") };
        std::fs::create_dir_all(&p.run).unwrap();
        assert_eq!(p.kept(), fresh());
        p.note(&json!({"running": true, "charge": 42, "brightness": 70, "lid": "closed"})).unwrap();
        p.note(&json!({"running": true, "charge": 41, "brightness": 0, "lid": "closed"})).unwrap();
        let k = p.kept();
        assert_eq!((&k["charge"], &k["brightness"], &k["lid"], &k["ac"]), (&json!(41), &json!(70), &json!("closed"), &json!("on")));
        assert_eq!(read_json(&p.run.join(FILE))["brightness"], 0);
        let _ = std::fs::remove_dir_all(&d);
    }
}
