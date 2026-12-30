//! A machine's QEMU command line, made from its settings (`plan`), and what this computer has to
//! have for it. Nothing is started here: `anthem qemu-args ID` prints the plan, the runner runs it.
//!
//! The machine is a q35 with KVM and its SATA controller off (Apple's AHCI driver waits about 45 s
//! on q35's empty ports), UEFI firmware, an xHCI controller with the stick on its first port, and
//! the system disk. QEMU is started in the run folder, so sockets and logs are named without a
//! path there (a socket's path has to stay short).
//!
//! macOS and VirtIO: a modern VirtIO device's vendor capabilities are linked from the highest
//! offset down by stock QEMU, and AppleVirtIOPCITransport's walk over them then goes round between
//! two of them for ever. Anthem's own QEMU links them in ascending order. So the modern devices
//! (disk, network, sound, input, GPU, virtio-fs, vsock) need that QEMU, and with a stock one the
//! adb console is the legacy device without MSI-X, which works there.

use crate::laptop;
use crate::machine::Machine;
use crate::paths;
use crate::qmp::Endpoints;
use crate::settings::{self, Need};
use anyhow::{anyhow, bail, Result};
use std::path::{Path, PathBuf};

/// The guest's adb daemon on its network (an image made for Anthem has nocry-adbd there).
pub const GUEST_ADB_PORT: u16 = 5555;

pub struct Plan {
    pub program: PathBuf,
    /// It is Anthem's own QEMU (or one the machine's `qemu` setting names, taken to be as good).
    pub own: bool,
    pub args: Vec<String>,
    /// virtiofsd and its arguments, for a shared folder; started before QEMU.
    pub virtiofsd: Option<(PathBuf, Vec<String>)>,
    /// The VNC sockets' names, one per display, in order.
    pub vnc: Vec<String>,
    /// QEMU's environment beyond Anthem's own: VK_DRIVER_FILES for gpu=virtio-3d.
    pub env: Vec<(String, String)>,
    /// QEMU shows the screen on its D-Bus display with GL (screen=native, gpu=virtio-3d): QEMU has no VNC then, and
    /// the VNC sockets are Anthem's, served by the run from the D-Bus display (runner.rs). (gpu=virtio on the D-Bus
    /// display keeps QEMU's own VNC: without GL the two go together.)
    pub native: bool,
    /// How the screen is shown, and why not natively where it is not (for the run's log).
    pub screen: String,
    /// gpu=auto: why it did not take a faster card (graphics.rs), if there is one.
    pub gpu_why: Option<String>,
}

pub(crate) fn rw(path: &str) -> bool {
    std::fs::OpenOptions::new().read(true).write(true).open(path).is_ok()
}

/// Words split at spaces; single and double quotes keep a space, a backslash the next character.
pub fn split_words(text: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut open = false;
    let mut quote: Option<char> = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => word.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                open = true;
            }
            (None, '\\') => {
                word.push(chars.next().ok_or_else(|| anyhow!("a backslash at the end of the words"))?);
                open = true;
            }
            (None, c) if c.is_whitespace() => {
                if open || !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                    open = false;
                }
            }
            (None, c) => word.push(c),
        }
    }
    if quote.is_some() {
        bail!("a quote is not closed in: {text}");
    }
    if open || !word.is_empty() {
        out.push(word);
    }
    Ok(out)
}

/// The audio backends this QEMU was built with ("pipewire", "pa", "none", ...).
fn audio_backends(program: &Path) -> Vec<String> {
    let out = std::process::Command::new(program).args(["-audiodev", "help"]).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.ends_with(':')).map(str::to_string).collect()
}

fn audio(program: &Path, wanted: &str) -> Result<String> {
    let have = audio_backends(program);
    if wanted != "auto" {
        if !have.iter().any(|b| b == wanted) {
            bail!("audio={wanted}: this QEMU was built without it (it has: {})", have.join(", "));
        }
        return Ok(wanted.to_string());
    }
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_default();
    for (backend, socket) in [("pipewire", "pipewire-0"), ("pa", "pulse/native")] {
        if have.iter().any(|b| b == backend) && runtime.join(socket).exists() {
            return Ok(backend.to_string());
        }
    }
    Ok("none".to_string())
}

/// QEMU's device for a `nic` setting. The four cards after e1000e are QEMU models of Anthem's own, being
/// written (qemu/MODEL-*.md): these are the names their devices have.
pub fn nic_device(nic: &str) -> &'static str {
    match nic {
        "e1000e" => "e1000e",
        "i219" => "i219",
        "rtl8111" => "rtl8168",
        "rtl8111h" => "rtl8168,hwrev=0x541",
        "rtl8125" => "rtl8125",
        "i226" => "igc",
        "i210" => "i210",
        "aqc107" => "aqc107",
        "aqc113" => "aqc113",
        "bcm57766" => "bcm57766",
        "ar8171" => "ar8171",
        "rtl8126" => "rtl8126",
        "x550" => "x550",
        "x520" => "x520",
        "i350" => "i210,device-id=0x1521",
        "igb" => "igb",
        "i82579" => "i219,device-id=0x1502",
        // (USB adapters: on the machine's xHCI controller, on a port QEMU picks)
        "rtl8153" => "usb-rtl8153,bus=xhci.0",
        "rtl8156" => "usb-rtl8156,bus=xhci.0",
        "ax88179" => "usb-ax88179,bus=xhci.0",
        "yukon" => "yukon",
        _ => "virtio-net-pci",
    }
}

/// What a QEMU says of its devices (`-device help`).
/// QEMU has its D-Bus display (`-display help` names dbus)
fn has_dbus_display(program: &Path) -> bool {
    let out = std::process::Command::new(program).args(["-display", "help"]).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).lines().any(|l| l.trim() == "dbus")).unwrap_or(false)
}

pub(crate) fn device_help(program: &Path) -> String {
    let out = std::process::Command::new(program).args(["-device", "help"]).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default()
}

/// Whether that QEMU's device has that property (`-device DEVICE,help`).
fn device_has(program: &Path, device: &str, property: &str) -> bool {
    let out = std::process::Command::new(program).args(["-device", &format!("{device},help")]).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    text.lines().any(|l| l.trim_start().starts_with(&format!("{property}=")))
}

/// QEMU's `-name`, `file=` and such take commas as separators: one in a value is written twice.
fn commas(text: &str) -> String {
    text.replace(',', ",,")
}

/// With iommu=on: the settings that would give the guest a VirtIO device, each as the `key=value` that avoids it.
pub fn iommu_conflicts(s: &serde_json::Value) -> Vec<&'static str> {
    let text = |k: &str| settings::text(s, k);
    let mut fix = Vec::new();
    if text("disk_bus") == "virtio" {
        fix.push("disk_bus=nvme");
    }
    if text("nic") == "virtio" {
        fix.push("nic=e1000e");
    }
    if text("sound") == "virtio" {
        fix.push("sound=off");
    }
    if text("input").starts_with("virtio") {
        fix.push("input=usb");
    }
    if text("gpu") == "virtio" || text("gpu") == "virtio-3d" {
        fix.push("gpu=std");
    }
    if !text("share").is_empty() {
        fix.push("share=");
    }
    if settings::on(s, "vsock") {
        fix.push("vsock=off");
    }
    fix
}

pub fn plan(m: &Machine, ends: &mut Endpoints) -> Result<Plan> {
    plan_without(m, ends, None)
}

/// The processor model for this host. An AMD host's KVM gives an Intel model AMD's vendor, and macOS then divides by the
/// threads per core that only topoext's CPUID leaf 0x8000001e says: without it the kernel panics at its start.
fn cpu_model(model: &str, cpuinfo: &str) -> String {
    let named = |w: &str| model.contains(w);
    if !cpuinfo.contains("AuthenticAMD") || named("topoext") || model.split(',').next() == Some("host") {
        return model.to_string();
    }
    format!("{model},+topoext{}", if named("xlevel") { "" } else { ",xlevel=0x8000001e" })
}

/// `plan` once more, after a QEMU with the 3D that gpu=auto chose ended at once; `failed` is what it said.
pub fn plan_without(m: &Machine, ends: &mut Endpoints, failed: Option<&str>) -> Result<Plan> {
    let chosen = settings::text(m.settings(), "qemu");
    let (program, own) = if chosen.is_empty() { paths::qemu()? } else { (PathBuf::from(&chosen), true) };
    let Some((m, gpu, why)) = crate::graphics::resolved(m, &program, own, failed) else { return plan_named(m, ends, program, own) };
    let mut p = plan_named(&m, ends, program, own)?;
    p.screen.push_str(&format!("; gpu=auto: {gpu}{}", why.as_ref().map(|w| format!(" ({w})")).unwrap_or_default()));
    p.gpu_why = why;
    Ok(p)
}

fn plan_named(m: &Machine, ends: &mut Endpoints, program: PathBuf, own: bool) -> Result<Plan> {
    m.check_base()?;
    let s = m.settings();
    let text = |k: &str| settings::text(s, k);
    let on = |k: &str| settings::on(s, k);

    if !Path::new("/dev/kvm").exists() {
        bail!("this host has no /dev/kvm: the machines need KVM (a Linux host with virtualization on in its firmware setup)");
    }
    if !rw("/dev/kvm") {
        bail!("no access to /dev/kvm: add yourself to the group kvm (sudo usermod -aG kvm $USER) and log in again");
    }
    let blob = text("gpu") == "virtio" && on("gpu_blob");
    for (need, why) in settings::needs(s) {
        match need {
            Need::OwnQemu if !own => bail!(
                "{why} needs Anthem's own QEMU, and the one found is the system's ({}): build.sh builds it. \
                 macOS only finds a modern VirtIO device in a QEMU that links its capabilities in ascending order. \
                 Without it: disk_bus=nvme nic=e1000e sound=off input=usb gpu=std",
                program.display()
            ),
            Need::VhostVsock if !rw("/dev/vhost-vsock") => {
                bail!("{why} needs write access to /dev/vhost-vsock (sudo modprobe vhost_vsock; the device belongs to the group kvm)")
            }
            Need::LaptopDevices => {
                let without = laptop::missing(&device_help(&program), &laptop::devices(s));
                if !without.is_empty() {
                    bail!(
                        "{why} needs a QEMU with Anthem's laptop devices, and {} has no {}. Name one that has them with the machine's \
                         qemu setting or ANTHEM_QEMU, or build Anthem's (build.sh). Without them: laptop=off",
                        program.display(),
                        without.join(", ")
                    );
                }
            }
            Need::Venus if !device_help(&program).contains("\"virtio-vga-gl\"") => bail!(
                "{why} needs a QEMU with virtio-gpu 3D (built with virglrenderer), and {} has no virtio-vga-gl: build.sh \
                 builds Anthem's with it (unless ANTHEM_3D=off)",
                program.display()
            ),
            Need::Virtiofsd if paths::helper("virtiofsd").is_none() => {
                bail!("{why} needs the program virtiofsd (Debian and Arch: the package virtiofsd)")
            }
            _ => {}
        }
    }
    // Apple's AppleVirtIO panics in start() under a system mapper (VT-d), whatever the device: no VirtIO at all then
    if on("iommu") {
        let virtio = iommu_conflicts(s);
        if !virtio.is_empty() {
            bail!(
                "iommu=on does not go with VirtIO devices: Apple's VirtIO driver panics under VT-d. Set {} (adb then goes over the guest's network)",
                virtio.join(" ")
            );
        }
        if on("adb") && text("network") != "user" {
            bail!("iommu=on leaves the VirtIO adb console out, so adb needs the guest's network: set network=user, or adb=off");
        }
    }
    let mut env = Vec::new();
    let mut rendernode = None;
    if text("gpu") == "virtio-3d" {
        if on("qemu_window") {
            // (QEMU's GTK window with GL takes the GL context for itself, and VNC cannot share the screen then)
            bail!("gpu=virtio-3d does not go with qemu_window=on: QEMU's window with 3D cannot share the screen with VNC. Set qemu_window=off");
        }
        let c = crate::vulkan::for_machine(&text("gpu_vulkan"))?;
        if let Some(n) = &c.rendernode {
            if !rw(&n.to_string_lossy()) {
                bail!("gpu=virtio-3d needs read and write access to {} (it belongs to the group render on most systems)", n.display());
            }
        }
        env.push(("VK_DRIVER_FILES".to_string(), c.icd.to_string_lossy().to_string()));
        // gpu_priority=high: Venus's render server started with CAP_SYS_NICE (gpuprio.rs)
        #[cfg(target_os = "linux")]
        if let Some(e) = crate::gpuprio::env_for(s)? {
            env.push(e);
        }
        rendernode = c.rendernode;
    }
    if blob && !rw("/dev/udmabuf") {
        bail!("gpu_blob=on needs read and write access to /dev/udmabuf (it belongs to the group kvm on most systems); or set gpu_blob=off");
    }
    let (code, vars_from) =
        paths::firmware().ok_or_else(|| anyhow!("no UEFI firmware was found (Debian: the package ovmf; Arch: edk2-ovmf)"))?;
    let vars = m.dir.join("vars.fd");
    // screen=native: QEMU's D-Bus display where this QEMU has it, for every graphics card (with GL for virtio-3d,
    // whose frames are the graphics card's; without for the others, QEMU's VNC beside it), else VNC as before
    // (gpu=std: the VGA's memory cannot be shared, so QEMU sends each changed frame whole over the connection, where
    // its VNC sends the changed tiles: about twice the window's processor time for the same frames. Native when asked
    // for by name only)
    let asked = m.meta["settings"]["screen"].as_str() == Some("native");
    let why_not = if text("screen") == "vnc" {
        Some("screen=vnc")
    } else if text("gpu") == "std" && !asked {
        Some("gpu=std: QEMU would send whole frames over its D-Bus display; screen=native asks for it anyway")
    } else if on("qemu_window") {
        // (gpu=virtio-3d refuses qemu_window above)
        Some("QEMU's own window is its display (qemu_window=on)")
    } else if !cfg!(unix) {
        Some("no D-Bus display on this system")
    } else if !has_dbus_display(&program) {
        Some("this QEMU has no D-Bus display (-display help lists no dbus)")
    } else {
        None
    };
    let dbus = why_not.is_none();
    let (args, virtiofsd, vnc) = arguments(m, ends, &program, own, &code, &vars, rendernode.as_deref(), dbus)?;
    let native = dbus && text("gpu") == "virtio-3d";
    #[allow(unused_mut)]
    let mut screen = match why_not {
        Some(why) => format!("QEMU's VNC ({why})"),
        None if native => {
            "QEMU's D-Bus display with GL (Anthem's window draws the guest's frames from the graphics card; VNC served by this run)"
                .to_string()
        }
        None => "QEMU's D-Bus display (Anthem's window shares the picture's memory with QEMU; QEMU's VNC beside it)".to_string(),
    };
    // (the variables are the machine's own from its first start on)
    if !vars.is_file() {
        std::fs::copy(&vars_from, &vars)?;
    }
    #[cfg(target_os = "linux")]
    if native && own && !args.iter().any(|a| a == "name=opt/anthem/guestblob,string=1") {
        screen.push_str("; the guest's own frames are copied, not shared (anthem doctor says why, anthem host-setup fixes it)");
    }
    Ok(Plan { program, own, args, virtiofsd, vnc, env, native, screen, gpu_why: None })
}

/// The command line alone: QEMU's arguments, virtiofsd and its arguments, the VNC sockets' names.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn arguments(
    m: &Machine,
    ends: &mut Endpoints,
    program: &Path,
    own: bool,
    code: &Path,
    vars: &Path,
    rendernode: Option<&Path>,
    dbus: bool,
) -> Result<(Vec<String>, Option<(PathBuf, Vec<String>)>, Vec<String>)> {
    let s = m.settings();
    let text = |k: &str| settings::text(s, k);
    let on = |k: &str| settings::on(s, k);
    let sock = |ends: &mut Endpoints, name: &str| ends.get(name).qemu_server();
    let blob = text("gpu") == "virtio" && on("gpu_blob");
    let three_d = text("gpu") == "virtio-3d";
    let w_h = settings::resolution(&text("resolution")).unwrap_or((1920, 1080));
    // (QEMU's VNC cannot share a GL display: with 3D on the D-Bus display the run serves the VNC sockets instead)
    let native = dbus && three_d;
    let mut virtiofsd = None;
    let memory = text("memory");
    let share = text("share");
    // (virtio-3d: Venus's blob resources need the guest's RAM shareable as well)
    let memfd = blob || three_d || !share.is_empty();

    let mut a: Vec<String> = Vec::new();
    let mut add = |words: &[&str]| a.extend(words.iter().map(|w| w.to_string()));
    add(&["-name", &commas(&format!("anthem: {}", m.name()))]);
    let iommu = on("iommu");
    // an IOMMU with interrupt remapping needs the I/O APIC in QEMU, not in KVM (kernel-irqchip=split)
    add(&[
        "-machine",
        &format!(
            "q35,accel=kvm,sata=off{}{}",
            if memfd { ",memory-backend=mem" } else { "" },
            if iommu { ",kernel-irqchip=split" } else { "" }
        ),
    ]);
    add(&["-cpu", &cpu_model(&text("cpu"), &std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default()), "-m", &memory, "-smp", &text("cpus")]);
    if memfd {
        // guest RAM in a shared memfd: vhost-user (the shared folder) maps it, and virtio-gpu blobs reach it through udmabuf
        add(&["-object", &format!("memory-backend-memfd,id=mem,size={memory},share=on")]);
    }

    // The IOMMU must be created before any PCI device it translates, so it comes first. Without an IOMMU, Apple
    // drivers that map a multi-page buffer as one device range (AppleEthernetAquantiaAqtion, AppleBCM5701Ethernet)
    // move the wrong memory; with it, AppleVTD can give them contiguous device addresses (M27_VTD sticks).
    if iommu {
        add(&["-device", "intel-iommu,intremap=on,device-iotlb=off"]);
    }

    // ---- the display, and the sockets it is shown through
    let mut vnc = Vec::new();
    if text("gpu") == "virtio" || three_d {
        let (w, h) = settings::resolution(&text("resolution")).unwrap_or((1920, 1080));
        let outputs = settings::int(s, "displays").max(1);
        // virtio-3d: the same GPU with virgl and Venus (Vulkan to the host's driver); hostmem is the window the
        // guest's mapped GPU memory is seen through
        let device = if three_d {
            format!("virtio-vga-gl,id=vgpu,max_outputs={outputs},xres={w},yres={h},blob=true,venus=on,hostmem=4G")
        } else {
            format!("virtio-vga,id=vgpu,max_outputs={outputs},xres={w},yres={h}{}", if blob { ",blob=true" } else { "" })
        };
        add(&["-vga", "none", "-device", &device]);
        for head in 0..outputs {
            let name = if head == 0 { "vnc".to_string() } else { format!("vnc-{head}") };
            // (native: QEMU's VNC cannot share a GL display; the run serves these sockets from the D-Bus display)
            if !native {
                add(&["-vnc", &format!("{},id={name},display=vgpu,head={head}", ends.get(&name).qemu_client())]);
            } else {
                ends.get(&name);
            }
            vnc.push(name);
        }
    } else {
        add(&["-vga", "std", "-vnc", &ends.get("vnc").qemu_client()]);
        vnc.push("vnc".to_string());
    }
    if three_d && native {
        // QEMU's D-Bus display with GL: each client (Anthem's window, the run's VNC) is handed a connection of its
        // own over the machine protocol on display-qmp.sock (p2p, no bus); the window takes the picture as a dma-buf
        let node = rendernode.map(|n| format!(",rendernode={}", commas(&n.to_string_lossy()))).unwrap_or_default();
        add(&["-display", &format!("dbus,p2p=yes,gl=on{node}")]);
        add(&["-qmp", &sock(ends, "display-qmp")]);
        // the guest may scan out its own buffers (a full-screen program's, no copy): this display shows them, with
        // Anthem's QEMU (destinal/anthem-qemu#12: a stock D-Bus display blanks on every such page flip). Anathema's
        // loader reads it (boot argument anfb_scanout=1); without it the guest copies its frames as before
        if own {
            add(&["-fw_cfg", "name=opt/anthem/scanout,string=1"]);
            // and its own memory too, where this computer can make dma-bufs of it (zerocopy.rs); otherwise the
            // guest copies its frames as before
            #[cfg(target_os = "linux")]
            if crate::zerocopy::usable(&crate::zerocopy::gather(rendernode), w_h.0, w_h.1) {
                add(&["-fw_cfg", "name=opt/anthem/guestblob,string=1"]);
            }
        }
    } else if dbus {
        // gpu=virtio or std on QEMU's D-Bus display: the picture as pixels in memory QEMU shares with the window
        // (Listener.Unix.Map), and QEMU's own VNC beside it as before
        add(&["-display", "dbus,p2p=yes,gl=off"]);
        add(&["-qmp", &sock(ends, "display-qmp")]);
    } else if three_d {
        // the GL context for virgl, with no window: it reads each frame back for VNC
        let node = rendernode.map(|n| format!(",rendernode={}", commas(&n.to_string_lossy()))).unwrap_or_default();
        add(&["-display", &format!("egl-headless{node}")]);
    } else {
        add(&["-display", if on("qemu_window") { "gtk" } else { "none" }]);
    }

    // ---- control, the kernel's console, adb
    add(&["-qmp", &sock(ends, "qmp"), "-qmp", &sock(ends, "run-qmp"), "-qmp", &sock(ends, "adb-qmp")]);
    if on("laptop") {
        add(&["-qmp", &sock(ends, laptop::MONITOR)]);
    }
    add(&["-chardev", &ends.get("serial").qemu_logged_server("serial", "serial.log"), "-serial", "chardev:serial"]);
    if on("adb") {
        // (a stock QEMU: the legacy device without MSI-X, see the top of this file)
        let legacy = if own { "" } else { ",disable-modern=on,disable-legacy=off,vectors=0" };
        add(&["-chardev", &ends.get("adb").qemu_chardev_server("adb")]);
        // (with an IOMMU the console is left out, see iommu_conflicts: the run's end of it then just waits, and adb
        // goes over the guest's network, adb::Connection::to)
        if !iommu {
            add(&["-device", &format!("virtio-serial-pci,id=vser{legacy}")]);
            add(&["-device", "virtconsole,bus=vser.0,chardev=adb,name=adb"]);
        }
    }
    if on("gdb") {
        add(&["-gdb", &sock(ends, "gdb")]);
    }

    // the system UUID of the machine identity (identity.rs): SMBIOS type 1, which Anathema's loader gives macOS
    if let Some(u) = crate::identity::uuid(m) {
        add(&["-uuid", u]);
    }

    // ---- firmware, stick, disk
    add(&["-drive", &format!("if=pflash,format=raw,readonly=on,file={}", commas(&code.to_string_lossy()))]);
    add(&["-drive", &format!("if=pflash,format=raw,file={}", commas(&vars.to_string_lossy()))]);
    add(&["-device", "qemu-xhci,id=xhci"]);
    // (stick.img is never written to: what the loader keeps is in the UEFI variables. stick_writable=on: the
    // machine's own copy of it, written, for a system that runs from the stick and keeps its changes there)
    if m.own_boot() {
        // (started from after the disk: an empty disk falls through to it)
        if let Some(i) = m.meta["installer"].as_str().filter(|_| on("installer")).and_then(|i| installer_at(i, crate::release::channel::installer_like(std::path::Path::new(i)))) {
            add(&["-drive", &format!("file={},format=raw,if=none,id=stick,snapshot=on", commas(&i.to_string_lossy()))]);
            add(&["-device", "usb-storage,bus=xhci.0,port=1,drive=stick,bootindex=1"]);
        }
    } else if on("stick_writable") {
        add(&["-drive", &format!("file={},format=raw,if=none,id=stick", commas(&m.writable_stick().to_string_lossy()))]);
    } else {
        add(&["-drive", &format!("file={},format=raw,if=none,id=stick,snapshot=on", commas(&m.stick().to_string_lossy()))]);
    }
    if !m.own_boot() {
        add(&["-device", "usb-storage,bus=xhci.0,port=1,drive=stick,bootindex=0"]);
    }
    let discard = text("disk_writes") == "discard";
    add(&[
        "-drive",
        &format!(
            "file={},format=qcow2,if=none,id=target,snapshot={}",
            commas(&m.disk().to_string_lossy()),
            if discard { "on" } else { "off" }
        ),
    ]);
    let bus = if text("disk_bus") == "virtio" { "virtio-blk-pci,drive=target" } else { "nvme,serial=anthem,drive=target" };
    add(&["-device", &format!("{bus}{}", if m.own_boot() { ",bootindex=0" } else { "" })]);

    // ---- network
    add(&["-nic", "none"]);
    if text("network") == "user" {
        let mut net = "user,id=n0".to_string();
        if let Some(p) = m.meta["adb_net_port"].as_u64() {
            net.push_str(&format!(",hostfwd=tcp:127.0.0.1:{p}-:{GUEST_ADB_PORT}"));
        }
        for (proto, host, guest) in settings::forwards(&text("forward"))? {
            net.push_str(&format!(",hostfwd={proto}:127.0.0.1:{host}-:{guest}"));
        }
        add(&["-netdev", &net, "-device", &format!("{},netdev=n0", nic_device(&text("nic")))]);
    }

    // the emulated Wi-Fi card: its access points' network is a QEMU network of its own (qemu/MODEL.md)
    let wifi = text("wifi");
    if wifi != "off" {
        add(&["-netdev", "user,id=wan", "-device", &format!("iwl-{wifi},id=wifi,netdev=wan")]);
    }

    // ---- sound, input
    if text("sound") == "virtio" {
        add(&["-audiodev", &format!("{},id=a0", audio(program, &text("audio"))?), "-device", "virtio-sound-pci,audiodev=a0"]);
    } else if text("sound") == "hda" {
        add(&["-audiodev", &format!("{},id=a0", audio(program, &text("audio"))?), "-device", "ich9-intel-hda", "-device", "hda-output,audiodev=a0"]);
    }
    // Apple's AppleVirtIOInput takes BTN_RIGHT for the middle button and BTN_MIDDLE for the secondary click: the
    // fork's macos-buttons=on swaps the two, so a right click is one. A QEMU without the property keeps them as sent.
    let input = text("input");
    let buttons =
        if input.starts_with("virtio") && device_has(program, "virtio-tablet-pci", "macos-buttons") { ",macos-buttons=on" } else { "" };
    let (tablet, mouse) = (format!("virtio-tablet-pci,id=vtab{buttons}"), format!("virtio-mouse-pci,id=vmouse{buttons}"));
    match input.as_str() {
        "usb" => add(&["-device", "usb-kbd,bus=xhci.0,port=3", "-device", "usb-tablet,bus=xhci.0,port=4"]),
        "virtio" => add(&["-device", "virtio-keyboard-pci,id=vkbd", "-device", &tablet]),
        // the mouse before the tablet: QEMU sends the pointer to the device added last, and the tablet needs no grab
        "virtio-mouse" => add(&["-device", "virtio-keyboard-pci,id=vkbd", "-device", &mouse, "-device", &tablet]),
        _ => {}
    }

    // ---- kernel panics: Apple's ApplePVPanic reports one, and QEMU answers query-status with guest-panicked.
    // events=1: the driver sends "crash loaded" instead whenever the device offers it (QEMU's default), which QEMU only logs
    if on("pvpanic") {
        let action = match text("on_panic").as_str() {
            "none" => "none",
            "shutdown" => "shutdown",
            _ => "pause",
        };
        add(&["-device", "pvpanic,events=1", "-action", &format!("panic={action}")]);
    }

    // ---- sharing
    if !share.is_empty() {
        let program = paths::helper("virtiofsd").ok_or_else(|| anyhow!("virtiofsd was not found"))?;
        let (uid, gid) = unsafe { (libc::getuid(), libc::getgid()) };
        // virtiofsd runs as the user, unprivileged. squash: it cannot take other ids, so every file the guest makes
        // is the user's here, and the guest sees the user's files as uid 501, gid 20 (the first account, staff).
        // The map: Linux keeps extended attributes of other names only under "user.".
        let args = vec![
            "--socket-path=virtiofs.sock".to_string(),
            format!("--shared-dir={share}"),
            "--sandbox=none".into(),
            "--cache=auto".into(),
            "--xattr".into(),
            "--xattrmap=:map::user.macos.:".into(),
            format!("--translate-uid=squash-guest:0:{uid}:4294967295"),
            format!("--translate-gid=squash-guest:0:{gid}:4294967295"),
            "--translate-uid=squash-host:0:501:4294967295".into(),
            "--translate-gid=squash-host:0:20:4294967295".into(),
        ];
        virtiofsd = Some((program, args));
        add(&[
            "-chardev",
            "socket,id=vfs,path=virtiofs.sock",
            "-device",
            &format!("vhost-user-fs-pci,chardev=vfs,tag={}", commas(&text("share_tag"))),
        ]);
    }
    if on("vsock") {
        add(&["-device", &format!("vhost-vsock-pci,guest-cid={}", m.meta["vsock_cid"].as_u64().unwrap_or(3))]);
    }

    // ---- a laptop's battery, lid, touchpad ..., as they were left
    a.extend(laptop::arguments(s, &laptop::kept(m)));

    let devices = crate::passthrough::arguments(&m.meta);
    if devices.iter().any(|d| d.starts_with("vfio-pci")) && !device_help(program).contains("\"vfio-pci\"") {
        bail!("this QEMU ({}) was built without PCI passthrough (vfio-pci)", program.display());
    }
    a.extend(devices);
    a.extend(split_words(&text("qemu_args"))?);
    Ok((a, virtiofsd, vnc))
}

/// The installer a machine was made with, or the one that is here now: a newer version or a moved work folder must not leave
/// an empty disk without anything to install it from.
fn installer_at(made_with: &str, now: Option<PathBuf>) -> Option<PathBuf> {
    Some(PathBuf::from(made_with)).filter(|p| p.is_file()).or(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amd_host_gets_a_processor_macos_starts_on() {
        let (amd, intel) = ("vendor_id\t: AuthenticAMD\n", "vendor_id\t: GenuineIntel\n");
        assert_eq!(cpu_model("Haswell-noTSX,stepping=3", amd), "Haswell-noTSX,stepping=3,+topoext,xlevel=0x8000001e");
        assert_eq!(cpu_model("Haswell-noTSX,stepping=3", intel), "Haswell-noTSX,stepping=3");
        assert_eq!(cpu_model("host,+x", amd), "host,+x");
        assert_eq!(cpu_model("EPYC,-topoext", amd), "EPYC,-topoext", "what the settings say about it stays");
    }

    #[test]
    fn an_empty_disk_always_has_its_installer() {
        let here = std::env::current_exe().unwrap();
        let newer = PathBuf::from("/newer/installer.img");
        assert_eq!(installer_at(here.to_str().unwrap(), Some(newer.clone())), Some(here));
        assert_eq!(installer_at("/an/older/version/installer.img", Some(newer.clone())), Some(newer));
        assert_eq!(installer_at("/gone", None), None);
    }

    #[test]
    fn an_iommu_goes_with_no_virtio_device() {
        use serde_json::json;
        // a machine as created: VirtIO disk, network card and sound
        assert_eq!(iommu_conflicts(&json!({})), ["disk_bus=nvme", "nic=e1000e", "sound=off"]);
        let all = json!({"disk_bus": "virtio", "nic": "virtio", "sound": "virtio", "input": "virtio-mouse", "gpu": "virtio", "share": "/tmp", "vsock": "on"});
        assert_eq!(iommu_conflicts(&all), ["disk_bus=nvme", "nic=e1000e", "sound=off", "input=usb", "gpu=std", "share=", "vsock=off"]);
        let none = json!({"disk_bus": "nvme", "nic": "aqc107", "sound": "off", "input": "usb", "gpu": "std"});
        assert!(iommu_conflicts(&none).is_empty());
    }

    /// The command line of a machine as created, word for word as it was before laptop mode: with laptop mode off
    /// nothing is different, whatever its other settings say.
    #[test]
    fn a_machine_that_is_no_laptop() {
        use serde_json::json;
        let line = |settings: serde_json::Value| {
            let dir = PathBuf::from("/w/machines/plain");
            let m = Machine {
                id: "plain".into(),
                dir: dir.clone(),
                meta: json!({"name": "plain", "adb_net_port": 6567, "settings": settings}),
            };
            let mut ends = Endpoints::new(&dir.join("run"));
            arguments(&m, &mut ends, Path::new("/no/qemu"), true, Path::new("/fw/CODE.fd"), &dir.join("vars.fd"), None, false).unwrap().0
        };
        let before = "-name|anthem: plain|-machine|q35,accel=kvm,sata=off|-cpu|Haswell-noTSX,stepping=3|-m|6G|-smp|4|-vga|std|-vnc|unix:vnc.sock|\
            -display|none|-qmp|unix:qmp.sock,server=on,wait=off|-qmp|unix:run-qmp.sock,server=on,wait=off|-qmp|unix:adb-qmp.sock,server=on,wait=off|\
            -chardev|socket,id=serial,path=serial.sock,server=on,wait=off,logfile=serial.log|-serial|chardev:serial|\
            -chardev|socket,id=adb,path=adb.sock,server=on,wait=off|-device|virtio-serial-pci,id=vser|-device|virtconsole,bus=vser.0,chardev=adb,name=adb|\
            -drive|if=pflash,format=raw,readonly=on,file=/fw/CODE.fd|-drive|if=pflash,format=raw,file=/w/machines/plain/vars.fd|\
            -device|qemu-xhci,id=xhci|-drive|file=/w/machines/plain/stick.img,format=raw,if=none,id=stick,snapshot=on|\
            -device|usb-storage,bus=xhci.0,port=1,drive=stick,bootindex=0|\
            -drive|file=/w/machines/plain/disk.qcow2,format=qcow2,if=none,id=target,snapshot=off|-device|virtio-blk-pci,drive=target|\
            -nic|none|-netdev|user,id=n0,hostfwd=tcp:127.0.0.1:6567-:5555|-device|virtio-net-pci,netdev=n0|\
            -audiodev|none,id=a0|-device|virtio-sound-pci,audiodev=a0|-device|usb-kbd,bus=xhci.0,port=3|-device|usb-tablet,bus=xhci.0,port=4|\
            -device|pvpanic,events=1|-action|panic=pause";
        assert_eq!(line(json!({})), before.split('|').collect::<Vec<_>>());
        assert_eq!(line(json!({"laptop": "off", "laptop_lid": "off", "battery_full": 40000, "battery_cycles": 3})), line(json!({})));
        let laptop = line(json!({"laptop": "on"}));
        assert!(
            laptop.contains(&"unix:laptop-qmp.sock,server=on,wait=off".to_string())
                && laptop.iter().any(|a| a.starts_with("acpi-battery,"))
        );
    }

    /// input=virtio: the tablet and the mouse get macos-buttons=on where the QEMU has the property, and nothing
    /// changes where it does not.
    #[test]
    fn virtio_input_buttons_for_macos() {
        use serde_json::json;
        use std::os::unix::fs::PermissionsExt;
        let line = |program: &Path, input: &str| {
            let dir = PathBuf::from("/w/machines/v");
            let m = Machine { id: "v".into(), dir: dir.clone(), meta: json!({"name": "v", "settings": {"input": input, "sound": "off"}}) };
            let mut ends = Endpoints::new(&dir.join("run"));
            arguments(&m, &mut ends, program, true, Path::new("/fw/CODE.fd"), &dir.join("vars.fd"), None, false).unwrap().0
        };
        let dir = std::env::temp_dir().join(format!("anthem-test-buttons-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("qemu");
        std::fs::write(
            &fake,
            "#!/bin/sh\n[ \"$2\" = virtio-tablet-pci,help ] && echo '  macos-buttons=<bool>   - on/off (default: off)'\nexit 0\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let has = |a: &[String], d: &str| a.iter().any(|x| x == d);
        let with = line(&fake, "virtio-mouse");
        assert!(has(&with, "virtio-tablet-pci,id=vtab,macos-buttons=on") && has(&with, "virtio-mouse-pci,id=vmouse,macos-buttons=on"));
        assert!(has(&line(&fake, "virtio"), "virtio-tablet-pci,id=vtab,macos-buttons=on"));
        assert!(!line(&fake, "usb").iter().any(|a| a.contains("macos-buttons")));
        let without = line(Path::new("/no/qemu"), "virtio");
        assert!(has(&without, "virtio-tablet-pci,id=vtab"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// stick.img is never written; stick_writable=on starts from the machine's writable copy.
    #[test]
    fn a_writable_stick() {
        use serde_json::json;
        let line = |settings: serde_json::Value| {
            let dir = PathBuf::from("/w/machines/s");
            let m = Machine { id: "s".into(), dir: dir.clone(), meta: json!({"name": "s", "settings": settings}) };
            let mut ends = Endpoints::new(&dir.join("run"));
            arguments(&m, &mut ends, Path::new("/no/qemu"), true, Path::new("/fw/CODE.fd"), &dir.join("vars.fd"), None, false)
                .unwrap()
                .0
                .join("|")
        };
        assert!(line(json!({})).contains("|-drive|file=/w/machines/s/stick.img,format=raw,if=none,id=stick,snapshot=on|"));
        let w = line(json!({"stick_writable": "on"}));
        assert!(w.contains("|-drive|file=/w/machines/s/stick-writable.img,format=raw,if=none,id=stick|"), "{w}");
    }

    /// gpu=virtio stays as it was; virtio-3d is the GL device with Venus, guest RAM in a memfd, and egl-headless.
    #[test]
    fn the_gpus() {
        use serde_json::json;
        let line = |settings: serde_json::Value, node: Option<&Path>| {
            let dir = PathBuf::from("/w/machines/g");
            let m = Machine { id: "g".into(), dir: dir.clone(), meta: json!({"name": "g", "settings": settings}) };
            let mut ends = Endpoints::new(&dir.join("run"));
            arguments(&m, &mut ends, Path::new("/no/qemu"), true, Path::new("/fw/CODE.fd"), &dir.join("vars.fd"), node, false)
                .unwrap()
                .0
                .join("|")
        };
        let virtio = line(json!({"gpu": "virtio", "displays": 2}), None);
        assert!(virtio.contains("|-machine|q35,accel=kvm,sata=off,memory-backend=mem|"), "{virtio}");
        assert!(virtio.contains("|-vga|none|-device|virtio-vga,id=vgpu,max_outputs=2,xres=1920,yres=1080,blob=true|"), "{virtio}");
        assert!(virtio.contains("|-vnc|unix:vnc-1.sock,id=vnc-1,display=vgpu,head=1|-display|none|"), "{virtio}");
        let unblobbed = line(json!({"gpu": "virtio", "gpu_blob": "off"}), None);
        assert!(unblobbed.contains("|-machine|q35,accel=kvm,sata=off|") && unblobbed.contains("yres=1080|"), "{unblobbed}");
        let node = Path::new("/dev/dri/renderD128");
        let three_d = line(json!({"gpu": "virtio-3d", "gpu_blob": "off"}), Some(node));
        assert!(three_d.contains("|-machine|q35,accel=kvm,sata=off,memory-backend=mem|"), "{three_d}");
        assert!(three_d.contains("|-object|memory-backend-memfd,id=mem,size=6G,share=on|"), "{three_d}");
        assert!(
            three_d.contains("|-vga|none|-device|virtio-vga-gl,id=vgpu,max_outputs=1,xres=1920,yres=1080,blob=true,venus=on,hostmem=4G|"),
            "{three_d}"
        );
        assert!(
            three_d.contains("|-vnc|unix:vnc.sock,id=vnc,display=vgpu,head=0|-display|egl-headless,rendernode=/dev/dri/renderD128|"),
            "{three_d}"
        );
        assert!(line(json!({"gpu": "virtio-3d"}), None).contains("|-display|egl-headless|"));
        // screen=native with a QEMU that has the D-Bus display: no QEMU VNC, the display's own machine protocol
        let dir = PathBuf::from("/w/machines/g");
        let m = Machine { id: "g".into(), dir: dir.clone(), meta: json!({"name": "g", "settings": {"gpu": "virtio-3d"}}) };
        let mut ends = Endpoints::new(&dir.join("run"));
        let (args, _, vnc) =
            arguments(&m, &mut ends, Path::new("/no/qemu"), true, Path::new("/fw/CODE.fd"), &dir.join("vars.fd"), Some(node), true)
                .unwrap();
        let native = args.join("|");
        assert!(
            native.contains(
                "|-display|dbus,p2p=yes,gl=on,rendernode=/dev/dri/renderD128|-qmp|unix:display-qmp.sock,server=on,wait=off|-fw_cfg|name=opt/anthem/scanout,string=1|"
            ),
            "{native}"
        );
        assert!(!native.contains("-vnc") && vnc == ["vnc"], "{native}");
        // gpu=virtio on the D-Bus display: no GL, QEMU's VNC stays
        let m = Machine { id: "g".into(), dir: dir.clone(), meta: json!({"name": "g", "settings": {"gpu": "virtio", "displays": 2}}) };
        let mut ends = Endpoints::new(&dir.join("run"));
        let (args, _, vnc) =
            arguments(&m, &mut ends, Path::new("/no/qemu"), true, Path::new("/fw/CODE.fd"), &dir.join("vars.fd"), None, true).unwrap();
        let plain = args.join("|");
        assert!(plain.contains("|-vnc|unix:vnc-1.sock,id=vnc-1,display=vgpu,head=1|-display|dbus,p2p=yes,gl=off|-qmp|unix:display-qmp.sock,server=on,wait=off|"), "{plain}");
        assert!(vnc == ["vnc", "vnc-1"], "{plain}");
        // gpu=std on the D-Bus display: the same, one display
        let m = Machine { id: "g".into(), dir: dir.clone(), meta: json!({"name": "g", "settings": {}}) };
        let mut ends = Endpoints::new(&dir.join("run"));
        let (args, _, vnc) =
            arguments(&m, &mut ends, Path::new("/no/qemu"), true, Path::new("/fw/CODE.fd"), &dir.join("vars.fd"), None, true).unwrap();
        let std = args.join("|");
        assert!(
            std.contains("|-vga|std|-vnc|unix:vnc.sock|-display|dbus,p2p=yes,gl=off|-qmp|unix:display-qmp.sock,server=on,wait=off|"),
            "{std}"
        );
        assert!(vnc == ["vnc"] && !std.contains("fw_cfg"), "{std}");
    }

    #[test]
    fn words() {
        assert_eq!(split_words("-device foo,bar=1  -x").unwrap(), ["-device", "foo,bar=1", "-x"]);
        assert_eq!(split_words("-name 'a b' \"c d\" e\\ f ''").unwrap(), ["-name", "a b", "c d", "e f", ""]);
        assert!(split_words("-name 'a b").is_err());
        assert!(split_words("").unwrap().is_empty());
    }

    #[test]
    fn a_comma_in_a_value() {
        assert_eq!(commas("anthem: a, b"), "anthem: a,, b");
    }
}
