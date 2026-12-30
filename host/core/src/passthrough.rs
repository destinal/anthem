//! PCI and USB passthrough: which devices of the host a machine has, and handing them over and back.
//!
//! **PCI (VFIO).** The devices are kept in machine.json ("pci"), always whole IOMMU groups, and are the guest's from the
//! next power-on. A power-on binds them to vfio-pci; the end of the machine's run gives each back to the driver it had.
//!
//! **USB.** Attached to the running machine at once, and at power-on where the user wants that (machine.json "usb").
//! QEMU gets the open device file over its monitor, so its rights are changed for an instant only.
//!
//! **Root.** Binding, the rights of /dev/vfio/GROUP and the limit of locked memory need it. passthrough.sh does just
//! that, run by pkexec (polkit asks for the administrator's password each time). It stays for as long as the machine's
//! run holds the other end of its standard input, and undoes everything when that closes: also after a crash or a kill
//! of QEMU, of the run, or of the program that started it. Nothing is installed; a restart of the host leaves nothing.

use crate::hostdev::{self, Host, Pci, Usb};
use crate::machine::Machine;
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
const ROOT_STEP: &str = include_str!("passthrough.sh");
/// The words before the root step instead of "pkexec": where there is no polkit, and in tests ("sudo").
#[cfg(target_os = "linux")]
const ELEVATE: &str = "ANTHEM_ELEVATE";
/// What a started run was handed: open files and their meaning.
#[cfg(target_os = "linux")]
const HANDED: &str = "ANTHEM_DEVICES";
/// In the run folder: why a USB device was not attached at power-on, by its key.
const USB_ERRORS: &str = "usb-errors.json";
/// The start of the ids QEMU knows the USB devices by; alone, the id of their own controller.
const USB_ID: &str = "hostusb";
/// Locked beside the guest's RAM: QEMU's own mappings (as libvirt reckons it).
const LOCK_EXTRA: u64 = 1 << 30;

fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64)
}

fn entries<'a>(m: &'a Machine, what: &str) -> &'a [Value] {
    m.meta[what].as_array().map(Vec::as_slice).unwrap_or_default()
}

fn word<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

/// The machine as its file has it now: polkit's dialog may have been open for minutes.
fn read_again(m: &mut Machine) {
    let now = std::fs::read(m.dir.join("machine.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    if let Some(v) = now.filter(Value::is_object) {
        m.meta = v;
    }
}

fn accepted(v: &Value) -> Vec<String> {
    v["accept"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
}

// ---- PCI: the list, attaching, detaching

pub fn host_pci(host: &Host, m: Option<&Machine>) -> Value {
    let all = host.pci();
    let mine = m.map(|m| entries(m, "pci")).unwrap_or_default();
    let devices: Vec<Value> = all
        .iter()
        .map(|p| {
            let mut v = p.json();
            v["attached"] = json!(mine.iter().any(|e| same_device(e, p)));
            v
        })
        .collect();
    let missing: Vec<Value> = mine
        .iter()
        .filter(|e| !all.iter().any(|p| same_device(e, p)))
        .map(|e| json!({"address": e["address"], "name": e["name"], "text": "Not in this host now, or at another address. Detach it and attach it anew."}))
        .collect();
    let on = host.iommu_on();
    let limit = host.locked_limit();
    let text = match limit {
        None => "All of the guest's RAM is locked in the host's memory while a PCI device is attached.".to_string(),
        Some(l) => format!(
            "All of the guest's RAM is locked in the host's memory while a PCI device is attached. This user's limit for locked memory is {}: Anthem raises it for the machine at power-on.",
            if l < 1 << 28 { format!("{} MB", l >> 20) } else { gb(l) }
        ),
    };
    json!({
        "iommu": {"on": on, "text": if on { "The IOMMU is on." } else { "The IOMMU is off: enable VT-d (Intel) or AMD-Vi (AMD) in the firmware setup; on Intel add intel_iommu=on to the kernel command line." }},
        "memory": {"locked_bytes": host.memory("Mlocked"), "limit_bytes": limit, "text": text},
        "devices": devices, "missing": missing,
    })
}

fn same_device(entry: &Value, p: &Pci) -> bool {
    word(entry, "address") == p.address && word(entry, "vendor") == p.vendor && word(entry, "device") == p.device
}

/// The entries of a whole group for machine.json, or the answer that says why not.
fn group_entries(host: &Host, address: &str, accept: &[String]) -> Result<std::result::Result<Vec<Value>, Value>> {
    let all = host.pci();
    let p = all.iter().find(|p| p.address == address).ok_or_else(|| anyhow!("this host has no PCI device {address}"))?;
    if let Some(no) = hostdev::refusal(&p.refused).or_else(|| hostdev::open_warnings(&p.warnings, accept)) {
        return Ok(Err(no));
    }
    let mut group: Vec<&str> = p.with.iter().map(String::as_str).chain([address]).collect();
    group.sort_unstable();
    Ok(Ok(all
        .iter()
        .filter(|o| group.contains(&o.address.as_str()))
        .map(|o| json!({"address": o.address, "vendor": o.vendor, "device": o.device, "name": o.name, "with": group, "accept": accept}))
        .collect()))
}

/// Attaches the device and the rest of its IOMMU group, from the next power-on. {"ok": bool, ...} (hostdev.rs).
pub fn attach_pci(host: &Host, m: &mut Machine, options: &Value) -> Result<Value> {
    let address = word(options, "address").to_ascii_lowercase();
    let address = if address.len() == 7 { format!("0000:{address}") } else { address };
    if !hostdev::is_address(&address) {
        bail!("a PCI address looks like 0000:03:00.0");
    }
    let new = match group_entries(host, &address, &accepted(options))? {
        Ok(new) => new,
        Err(no) => return Ok(no),
    };
    let names: Vec<Value> = new.iter().map(|e| e["address"].clone()).collect();
    let mut list: Vec<Value> = entries(m, "pci").iter().filter(|e| !names.contains(&e["address"])).cloned().collect();
    list.extend(new);
    m.meta["pci"] = json!(list);
    m.save()?;
    let mut note = String::from("From the next power-on: all guest memory is reserved on the host then, and the machine can't be suspended.");
    if names.len() > 1 {
        note.push_str(" The whole IOMMU group is attached.");
    }
    Ok(json!({"ok": true, "attached": names, "note": note}))
}

pub fn detach_pci(m: &mut Machine, address: &str) -> Result<Value> {
    let address = if address.len() == 7 { format!("0000:{address}") } else { address.to_string() };
    let list = entries(m, "pci").to_vec();
    let e = list.iter().find(|e| word(e, "address") == address).ok_or_else(|| anyhow!("{address} is not attached to this machine"))?;
    let gone = e["with"].as_array().cloned().unwrap_or_else(|| vec![json!(address)]);
    let keep: Vec<Value> = list.iter().filter(|e| !gone.contains(&e["address"])).cloned().collect();
    m.meta["pci"] = json!(keep);
    m.save()?;
    let note = m.running().then_some("The running guest keeps it until the VM is powered off.");
    Ok(json!({"ok": true, "detached": gone, "note": note}))
}

/// What QEMU gets for the attached devices: a PCIe root port for each slot of the host, its functions behind it.
pub fn arguments(meta: &Value) -> Vec<String> {
    let mut a = Vec::new();
    let mut slots: Vec<(String, Vec<String>)> = Vec::new();
    for e in meta["pci"].as_array().into_iter().flatten() {
        let address = word(e, "address");
        let Some((slot, _)) = address.split_once('.') else { continue };
        match slots.iter_mut().find(|(s, _)| s == slot) {
            Some((_, f)) => f.push(address.to_string()),
            None => slots.push((slot.to_string(), vec![address.to_string()])),
        }
    }
    let mut add = |v: String| a.extend(["-device".to_string(), v]);
    for (i, (_, functions)) in slots.iter_mut().enumerate() {
        functions.sort();
        add(format!("pcie-root-port,id=hostpci{i},chassis={},port={}", 64 + i, 64 + i));
        for (f, address) in functions.iter().enumerate() {
            let multi = if f == 0 && functions.len() > 1 { ",multifunction=on" } else { "" };
            add(format!("vfio-pci,host={address},id=hostpci{i}-{f},bus=hostpci{i},addr=0x0.{f:#x}{multi}"));
        }
    }
    // (the machine's own controller has four ports, two of them taken by keyboard and tablet)
    if meta["usb"].as_array().into_iter().flatten().any(|e| e["at_power_on"] == true) {
        add(format!("qemu-xhci,id={USB_ID},p2=8,p3=8"));
    }
    a
}

/// Before a power-on: each attached device is there, its group is as it was, nothing speaks against it now, and no
/// other VM has it.
fn check_pci(host: &Host, m: &Machine) -> Result<Vec<Pci>> {
    let mine = entries(m, "pci");
    if mine.is_empty() {
        return Ok(Vec::new());
    }
    let all = host.pci();
    let mut out = Vec::new();
    for e in mine {
        let (address, name) = (word(e, "address"), word(e, "name"));
        let p = all
            .iter()
            .find(|p| same_device(e, p))
            .ok_or_else(|| anyhow!("the attached PCI device {name} ({address}) is not in this host now, or at another address: detach it, or attach it anew"))?;
        if let Some(r) = p.refused.first() {
            bail!("the PCI device {name} ({address}) can't be attached now. {}", r.text);
        }
        if let Some(open) = hostdev::open_warnings(&p.warnings, &accepted(e)) {
            bail!("the PCI device {name} ({address}): {} Attach it again to accept that", word(&open, "error"));
        }
        if let Some(o) = p.with.iter().find(|w| !mine.iter().any(|e| word(e, "address") == w.as_str())) {
            bail!("the IOMMU group of {name} ({address}) contains {o} too now: attach it again");
        }
        let who = p.group.map(|g| host.holders(&[format!("/dev/vfio/{g}")])).unwrap_or_default();
        if !who.is_empty() {
            bail!("the PCI device {name} ({address}) is in use by another VM: {}", who.join(", "));
        }
        out.push(p.clone());
    }
    Ok(out)
}

/// The limit of locked memory the machine's QEMU needs (None: what it has is enough), or why its RAM can't be locked.
fn lock_limit(host: &Host, ram: u64) -> Result<Option<u64>> {
    if let Some(total) = host.memory("MemTotal").filter(|t| ram + LOCK_EXTRA > *t) {
        bail!("with a PCI device attached all of the guest's RAM ({}) is locked in the host's memory, which has {}: give the machine less RAM", gb(ram), gb(total));
    }
    let need = ram + LOCK_EXTRA;
    Ok(host.locked_limit().filter(|l| *l < need).map(|_| need))
}

// ---- USB: the list, attaching, detaching

/// "1-4.2" (this port), "0403:6001" (any port).
fn usb_key(e: &Value) -> String {
    e["port"].as_str().map(str::to_string).unwrap_or_else(|| format!("{}:{}", word(e, "vendor"), word(e, "product")))
}

fn qemu_id(key: &str) -> String {
    format!("{USB_ID}-{}", key.replace(':', "_"))
}

fn find_usb<'a>(all: &'a [Usb], e: &Value) -> Option<&'a Usb> {
    all.iter().find(|u| u.vendor == word(e, "vendor") && u.product == word(e, "product") && e["port"].as_str().is_none_or(|p| p == u.port))
}

/// The keys of the USB devices the running guest has now.
pub fn connected_usb(m: &Machine) -> Vec<String> {
    let start = format!("{USB_ID}-");
    let Ok(list) = m.qmp("qom-list", json!({"path": "/machine/peripheral"})) else { return Vec::new() };
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|o| o["name"].as_str()?.strip_prefix(&start))
        // (unplugged from the host: QEMU keeps the device, no longer attached)
        .filter(|k| m.qmp("qom-get", json!({"path": format!("/machine/peripheral/{start}{k}"), "property": "attached"})).is_ok_and(|v| v == true))
        .map(|k| k.replace('_', ":"))
        .collect()
}

pub fn host_usb(host: &Host, m: Option<&Machine>) -> Value {
    let all = host.usb();
    let mine = m.map(|m| entries(m, "usb")).unwrap_or_default();
    let connected = m.map(connected_usb).unwrap_or_default();
    let errors = m
        .and_then(|m| std::fs::read(m.run_dir().join(USB_ERRORS)).ok())
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .unwrap_or(Value::Null);
    let devices: Vec<Value> = all
        .iter()
        .map(|u| {
            let e = mine.iter().find(|e| find_usb(&all, e).is_some_and(|f| f.port == u.port));
            let key = e.map(usb_key);
            let on = key.as_ref().is_some_and(|k| connected.contains(k));
            let mut v = u.json();
            if on {
                // (what speaks against it is that this machine has it)
                v["refused"] = json!([]);
                v["warnings"] = json!([]);
            }
            v["attached"] = json!(e.is_some());
            v["connected"] = json!(on);
            v["at_power_on"] = json!(e.is_some_and(|e| e["at_power_on"] == true));
            v["key"] = json!(key);
            v
        })
        .collect();
    let assigned: Vec<Value> = mine
        .iter()
        .map(|e| {
            let key = usb_key(e);
            json!({"key": key, "vendor": e["vendor"], "product": e["product"], "port": e["port"], "name": e["name"],
                   "present": find_usb(&all, e).is_some(), "connected": connected.contains(&key), "at_power_on": e["at_power_on"] == true,
                   "error": if connected.contains(&key) { Value::Null } else { errors[&key].clone() }})
        })
        .collect();
    json!({"devices": devices, "assigned": assigned})
}

/// Attaches a USB device: to the running guest now, and at each power-on when "at_power_on".
pub fn attach_usb(host: &Host, m: &mut Machine, options: &Value) -> Result<Value> {
    let all = host.usb();
    let port = word(options, "port");
    let u = if hostdev::is_usb_id(port) {
        let same: Vec<&Usb> = all.iter().filter(|u| u.id() == port).collect();
        if same.len() > 1 {
            bail!("this host has {} USB devices {port}: name the port ({})", same.len(), same.iter().map(|u| u.port.as_str()).collect::<Vec<_>>().join(", "));
        }
        same.first().copied()
    } else {
        all.iter().find(|u| u.port == port)
    };
    let u = u.ok_or_else(|| anyhow!("this host has no USB device {port}"))?;
    let at_power_on = options["at_power_on"] == true;
    let any_port = options["any_port"] == true;
    let running = m.running();
    if !running && !at_power_on {
        bail!("the VM is powered off: a USB device is attached to a running VM, or connected at power-on");
    }
    let accept = accepted(options);
    let entry = json!({"port": if any_port { Value::Null } else { json!(u.port) }, "vendor": u.vendor, "product": u.product,
                       "name": u.name, "at_power_on": at_power_on, "accept": accept});
    let key = usb_key(&entry);
    let had = entries(m, "usb").iter().find(|e| find_usb(&all, e).is_some_and(|f| f.port == u.port)).map(usb_key);
    let on = running && had.as_ref().is_some_and(|k| connected_usb(m).contains(k));
    if on && had.as_ref() != Some(&key) {
        bail!("it is attached to this machine already, as {}: detach it first", had.unwrap_or_default());
    }
    if !on {
        if let Some(no) = hostdev::refusal(&u.refused).or_else(|| hostdev::open_warnings(&u.warnings, &accept)) {
            return Ok(no);
        }
    }
    if running && !on {
        connect_now(m, &key, u)?;
        read_again(m);
    }
    let mut list: Vec<Value> = entries(m, "usb").iter().filter(|e| usb_key(e) != key && Some(usb_key(e)) != had).cloned().collect();
    list.push(entry);
    m.meta["usb"] = json!(list);
    m.save()?;
    let note = if running { "The device is not available to the host while it is attached." } else { "It is attached at the next power-on." };
    Ok(json!({"ok": true, "key": key, "note": note}))
}

pub fn detach_usb(m: &mut Machine, key: &str) -> Result<Value> {
    let live = m.running() && m.qmp("qom-list", json!({"path": format!("/machine/peripheral/{}", qemu_id(key))})).is_ok();
    let known = entries(m, "usb").iter().any(|e| usb_key(e) == key);
    if !live && !known {
        bail!("{key} is not attached to this machine");
    }
    if live {
        m.qmp("device_del", json!({"id": qemu_id(key)}))?;
    }
    let keep: Vec<Value> = entries(m, "usb").iter().filter(|e| usb_key(e) != key).cloned().collect();
    m.meta["usb"] = json!(keep);
    m.save()?;
    Ok(json!({"ok": true, "note": if live { json!("The host has the device back.") } else { Value::Null }}))
}

#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::qmp::{Endpoint, Qmp};
    use std::io::{BufRead, Read, Write};
    use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    /// The root step at work: it undoes what it did when this is dropped by the last process that has it.
    struct Lease {
        pipe: std::fs::File,
        /// The PCI devices it took from their drivers.
        bound: Vec<String>,
    }

    /// Runs the root step for these items ("pci:...", "usb:001/005") and returns when it is through.
    fn root_step(limit: u64, items: &[String]) -> Result<Lease> {
        let elevate = crate::qemu::split_words(&std::env::var(ELEVATE).unwrap_or_else(|_| "pkexec".into()))?;
        let program = elevate.first().ok_or_else(|| anyhow!("{ELEVATE} is empty"))?;
        // SAFETY: getuid has no preconditions.
        let uid = unsafe { libc::getuid() }.to_string();
        let mut c = Command::new(program);
        c.args(&elevate[1..]).args(["/bin/sh", "-c", ROOT_STEP, "anthem-passthrough", &uid, &limit.to_string()]).args(items);
        c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).current_dir("/");
        let mut child = c.spawn().map_err(|e| anyhow!("{program} (polkit) could not be started, which PCI and USB passthrough need for root rights: {e}"))?;
        let pipe: OwnedFd = child.stdin.take().context("no pipe")?.into();
        let out = child.stdout.take().context("no pipe")?;
        let mut err = child.stderr.take().context("no pipe")?;
        let (tell, told) = std::sync::mpsc::channel::<std::result::Result<Vec<String>, String>>();
        std::thread::spawn(move || {
            let mut bound = Vec::new();
            let mut end = None;
            for l in std::io::BufReader::new(out).lines().map_while(std::result::Result::ok) {
                match l.split_once(' ').unwrap_or((&l, "")) {
                    ("bound", a) => bound.push(a.to_string()),
                    ("failed", why) => end = Some(Err(why.to_string())),
                    ("ready", _) => end = Some(Ok(std::mem::take(&mut bound))),
                    _ => {}
                }
                if end.is_some() {
                    break;
                }
            }
            let answered = end.is_some();
            if let Some(e) = end {
                let _ = tell.send(e);
            }
            let status = child.wait();
            if !answered {
                let mut said = String::new();
                let _ = err.read_to_string(&mut said);
                let why = match status.ok().and_then(|s| s.code()) {
                    Some(126) => "authorization was refused or cancelled".to_string(),
                    Some(127) => format!("polkit could not ask for the administrator's password, or refused it ({})", said.trim().lines().last().unwrap_or("")),
                    _ => said.trim().lines().last().unwrap_or("no reason given").to_string(),
                };
                let _ = tell.send(Err(why));
            }
        });
        match told.recv_timeout(Duration::from_secs(300)) {
            Ok(Ok(bound)) => Ok(Lease { pipe: pipe.into(), bound }),
            Ok(Err(why)) => bail!("Host devices not attached: {why}"),
            Err(_) => bail!("Host devices not attached: no authorization within 5 minutes"),
        }
    }

    fn open_node(u: &Usb) -> std::io::Result<OwnedFd> {
        std::fs::OpenOptions::new().read(true).write(true).open(format!("/dev/bus/usb/{}", u.node())).map(Into::into)
    }

    /// What a run gets for its devices.
    pub struct Held {
        lease: Option<Lease>,
        limit: Option<u64>,
        usb: Vec<(String, OwnedFd)>,
    }

    /// Before a power-on, by the program the user started: everything is checked, and root's part done. None: the
    /// machine has no devices of the host. Notes for the user are added to `notes`.
    pub fn prepare(host: &Host, m: &mut Machine, ram: u64, notes: &mut Vec<String>) -> Result<Option<Held>> {
        // (attached to an earlier run only)
        let kept: Vec<Value> = entries(m, "usb").iter().filter(|e| e["at_power_on"] == true).cloned().collect();
        if kept.len() != entries(m, "usb").len() {
            m.meta["usb"] = json!(kept);
        }
        let pci = check_pci(host, m)?;
        if pci.is_empty() && kept.is_empty() {
            return Ok(None);
        }
        let mut items = Vec::new();
        let mut limit = None;
        if !pci.is_empty() {
            limit = lock_limit(host, ram)?;
            if let Some(free) = host.memory("MemAvailable").filter(|f| ram > *f) {
                notes.push(format!("All of the guest's RAM ({}) is locked in the host's memory, of which {} is available: the host will swap.", gb(ram), gb(free)));
            }
            // (devices the user keeps on vfio-pci, with rights to the group: nothing to ask root for)
            let ready = |p: &Pci| {
                let node = format!("/dev/vfio/{}", p.group.unwrap_or(u32::MAX));
                p.driver.as_deref() == Some("vfio-pci") && std::fs::OpenOptions::new().read(true).write(true).open(node).is_ok()
            };
            if limit.is_some() || !pci.iter().all(ready) {
                items.extend(pci.iter().map(|p| format!("pci:{}", p.address)));
            }
        }
        let all = host.usb();
        let mut usb = Vec::new();
        let mut locked: Vec<(String, &Usb)> = Vec::new();
        for e in &kept {
            let (key, name) = (usb_key(e), word(e, "name"));
            let Some(u) = find_usb(&all, e) else {
                notes.push(format!("The USB device {name} ({key}) is not connected to the host: the machine starts without it."));
                continue;
            };
            let no = hostdev::refusal(&u.refused).or_else(|| hostdev::open_warnings(&u.warnings, &accepted(e)));
            if let Some(no) = no {
                notes.push(format!("The USB device {name} ({key}) is not attached. {}", word(&no, "error")));
                continue;
            }
            match open_node(u) {
                Ok(f) => usb.push((key, f)),
                Err(_) => locked.push((key, u)),
            }
        }
        items.extend(locked.iter().map(|(_, u)| format!("usb:{}", u.node())));
        let mut lease = None;
        if !items.is_empty() {
            let mut l = root_step(limit.unwrap_or(0), &items)?;
            for (key, u) in locked {
                usb.push((key, open_node(u).with_context(|| format!("opening the USB device {}", u.name))?));
            }
            let _ = l.pipe.write_all(b"opened\n");
            lease = (!pci.is_empty()).then_some(l);
        }
        Ok(Some(Held { lease, limit, usb }))
    }

    impl Held {
        #[cfg(test)]
        pub(super) fn of_usb(usb: Vec<(String, OwnedFd)>) -> Held {
            Held { lease: None, limit: None, usb }
        }

        /// Hands the open files to the program about to be started (`received` there).
        pub fn hand_to(&self, c: &mut Command) {
            use std::os::unix::process::CommandExt;
            let mut fds: Vec<i32> = self.usb.iter().map(|(_, f)| f.as_raw_fd()).collect();
            let usb: Vec<Value> = self.usb.iter().map(|(k, f)| json!([k, f.as_raw_fd()])).collect();
            let lease = self.lease.as_ref().map(|l| {
                fds.push(l.pipe.as_raw_fd());
                json!({"fd": l.pipe.as_raw_fd(), "bound": l.bound})
            });
            c.env(HANDED, json!({"lease": lease, "limit": self.limit, "usb": usb}).to_string());
            // SAFETY: fcntl is async-signal-safe; the descriptors stay open in the parent until the child has started.
            unsafe {
                c.pre_exec(move || {
                    for fd in &fds {
                        if libc::fcntl(*fd, libc::F_SETFD, 0) < 0 {
                            return Err(std::io::Error::last_os_error());
                        }
                    }
                    Ok(())
                });
            }
        }

        /// In a machine's run: what its starter handed over. Call it once, before other threads and programs start.
        pub fn received() -> Option<Held> {
            let v: Value = serde_json::from_str(&std::env::var(HANDED).ok()?).ok()?;
            std::env::remove_var(HANDED);
            let own = |fd: &Value| -> Option<OwnedFd> {
                let fd = i32::try_from(fd.as_i64()?).ok().filter(|f| *f > 2)?;
                // SAFETY: the number names a descriptor `hand_to` left open for this program, or fcntl fails; taken once.
                unsafe { (libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) == 0).then(|| OwnedFd::from_raw_fd(fd)) }
            };
            let bound = v["lease"]["bound"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
            Some(Held {
                lease: own(&v["lease"]["fd"]).map(|f| Lease { pipe: f.into(), bound }),
                limit: v["limit"].as_u64(),
                usb: v["usb"].as_array().into_iter().flatten().filter_map(|p| Some((p[0].as_str()?.to_string(), own(&p[1])?))).collect(),
            })
        }

        /// In the run, before its QEMU starts: the limit of locked memory raised for this process and what it starts.
        pub fn raise_limit(&mut self) -> Result<()> {
            let (Some(limit), Some(l)) = (self.limit, self.lease.as_mut()) else { return Ok(()) };
            l.pipe.write_all(format!("limit {}\n", std::process::id()).as_bytes()).context("the root step of the passthrough is gone")?;
            let until = Instant::now() + Duration::from_secs(5);
            while Host::default().locked_limit().is_some_and(|l| l < limit) {
                if Instant::now() > until {
                    bail!("the limit for locked memory could not be raised to {} (prlimit): a PCI device needs all of the guest's RAM locked", gb(limit));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(())
        }

        /// In the run, once its QEMU was started: the USB devices attached, in the background. What fails is written
        /// down for the list; the guest runs without it. `again`: this start may be followed by a second one (3D that
        /// QEMU cannot start), which needs the same files; `over`: this QEMU has ended.
        pub fn attach_at_power_on(&mut self, m: &Machine, again: bool, over: Arc<AtomicBool>) {
            let usb = self.usb_files(again);
            if usb.is_empty() {
                return;
            }
            let (ends, file) = (m.endpoints(), m.run_dir().join(USB_ERRORS));
            std::thread::spawn(move || {
                let mut errors = serde_json::Map::new();
                let until = Instant::now() + Duration::from_secs(60);
                let mut q = loop {
                    let e = ends.find("qmp").ok_or_else(|| anyhow!("QEMU does not answer")).and_then(|e| Qmp::connect(&e, Duration::from_secs(20)));
                    match e {
                        Ok(q) => break Some(q),
                        Err(_) if over.load(Ordering::SeqCst) => return,
                        Err(_) if Instant::now() < until => std::thread::sleep(Duration::from_millis(100)),
                        Err(_) => break None,
                    }
                };
                for (key, f) in &usb {
                    if over.load(Ordering::SeqCst) {
                        return;
                    }
                    let done = q.as_mut().ok_or_else(|| anyhow!("QEMU does not answer")).and_then(|q| give_usb(q, key, f));
                    match done {
                        Ok(()) => println!("USB device {key}: attached"),
                        Err(e) => {
                            eprintln!("USB device {key}: {e:#}");
                            errors.insert(key.clone(), json!(format!("{e:#}")));
                        }
                    }
                }
                let _ = std::fs::write(file, Value::Object(errors).to_string());
            });
        }

        /// The USB devices' files for a QEMU; `again`: the same ones stay here for the next QEMU.
        pub(super) fn usb_files(&mut self, again: bool) -> Vec<(String, OwnedFd)> {
            if !again {
                return std::mem::take(&mut self.usb);
            }
            self.usb.iter().filter_map(|(k, f)| Some((k.clone(), f.try_clone().ok()?))).collect()
        }

        /// No second start any more: the files are the running QEMU's alone.
        pub fn handed_over(&mut self) {
            self.usb.clear();
        }

        /// At the run's end, QEMU gone: the PCI devices given back, waited for, said.
        pub fn give_back(self) {
            let Some(Lease { pipe, bound }) = self.lease else { return };
            drop(pipe);
            let host = Host::default();
            // (less than Machine::stop waits for the run's end; the root step goes on by itself)
            let until = Instant::now() + Duration::from_secs(8);
            let left = |b: &[String]| b.iter().filter(|a| host.driver(a).as_deref() == Some("vfio-pci")).cloned().collect::<Vec<_>>();
            while !left(&bound).is_empty() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(100));
            }
            for a in &bound {
                match host.driver(a) {
                    Some(d) if d == "vfio-pci" => eprintln!("PCI device {a}: not given back to the host yet"),
                    d => println!("PCI device {a}: given back to the host ({})", d.as_deref().unwrap_or("no driver")),
                }
            }
        }
    }

    fn give_usb(q: &mut Qmp, key: &str, file: &OwnedFd) -> Result<()> {
        let id = qemu_id(key);
        let known = q.cmd("qom-list", json!({"path": "/machine/peripheral"}))?;
        let has = |n: &str| known.as_array().into_iter().flatten().any(|o| o["name"] == n);
        if has(&id) {
            // (unplugged from the host earlier, its QEMU device still there)
            q.cmd("device_del", json!({"id": id}))?;
        }
        let bus = if has(USB_ID) { format!("{USB_ID}.0") } else { "xhci.0".into() };
        let name = q.give_file(file.as_fd())?;
        q.cmd("device_add", json!({"driver": "usb-host", "id": id, "bus": bus, "hostdevice": name})).map(|_| ()).map_err(|e| {
            let said = format!("{e:#}");
            match () {
                _ if said.contains("not a valid device model") => anyhow!("this QEMU was built without USB passthrough (usb-host needs libusb)"),
                _ if said.contains("no free port") || said.contains("speed mismatch") => {
                    anyhow!("the guest's USB controller has no free port for it: choose \"connect at power-on\" and power the machine off and on, which gives it a second controller ({said})")
                }
                _ => anyhow!("QEMU did not take the device: {said}"),
            }
        })
    }

    pub(super) fn connect_now(m: &Machine, key: &str, u: &Usb) -> Result<()> {
        let Some(e @ Endpoint::Unix(_)) = m.endpoints().find("qmp") else { bail!("the VM is powered off") };
        let file = match open_node(u) {
            Ok(f) => f,
            Err(_) => {
                // (the rights go back when the lease drops, right after the file was opened)
                let _lease = root_step(0, &[format!("usb:{}", u.node())])?;
                open_node(u).with_context(|| format!("opening the USB device {}", u.name))?
            }
        };
        give_usb(&mut Qmp::connect(&e, Duration::from_secs(20))?, key, &file)
    }
}

#[cfg(not(target_os = "linux"))]
fn connect_now(_: &Machine, _: &str, _: &Usb) -> Result<()> {
    bail!("USB passthrough needs Linux")
}

#[cfg(test)]
mod tests;
