use super::*;
use crate::hostdev::tests::Tree;

const CARD: &str = "0000:03:00.0";

fn machine(t: &Tree) -> Machine {
    let dir = t.root.join("machine");
    std::fs::create_dir_all(&dir).unwrap();
    Machine { id: "passthrough-test".into(), dir, meta: json!({"name": "t", "settings": {}}) }
}

#[test]
fn a_whole_group_is_attached_and_detached() {
    let t = Tree::new("pt-group");
    t.pci("0000:01:00.0", "10de:2484", "030000", Some(1), "vfio-pci");
    t.pci("0000:01:00.1", "10de:228b", "040300", Some(1), "vfio-pci");
    t.pci(CARD, "8086:a348", "040300", Some(7), "snd_hda_intel");
    let mut m = machine(&t);
    let r = attach_pci(&t.host(), &mut m, &json!({"address": "01:00.1"})).unwrap();
    assert_eq!(r["attached"], json!(["0000:01:00.0", "0000:01:00.1"]));
    attach_pci(&t.host(), &mut m, &json!({"address": CARD})).unwrap();
    assert_eq!(
        arguments(&m.meta).join("|"),
        "-device|pcie-root-port,id=hostpci0,chassis=64,port=64|\
         -device|vfio-pci,host=0000:01:00.0,id=hostpci0-0,bus=hostpci0,addr=0x0.0x0,multifunction=on|\
         -device|vfio-pci,host=0000:01:00.1,id=hostpci0-1,bus=hostpci0,addr=0x0.0x1|\
         -device|pcie-root-port,id=hostpci1,chassis=65,port=65|\
         -device|vfio-pci,host=0000:03:00.0,id=hostpci1-0,bus=hostpci1,addr=0x0.0x0"
    );
    assert_eq!(check_pci(&t.host(), &m).unwrap().len(), 3);
    assert_eq!(detach_pci(&mut m, "0000:01:00.0").unwrap()["detached"].as_array().unwrap().len(), 2);
    assert_eq!(entries(&m, "pci").len(), 1);
    assert!(detach_pci(&mut m, "0000:01:00.0").is_err());
}

#[test]
fn a_warning_has_to_be_accepted_and_is_looked_at_again() {
    let t = Tree::new("pt-warn");
    let c = t.pci(CARD, "8086:15f3", "020000", Some(13), "igc");
    let mut m = machine(&t);
    attach_pci(&t.host(), &mut m, &json!({"address": CARD})).unwrap();
    check_pci(&t.host(), &m).unwrap();
    // it carries the default route by the time of the power-on
    t.net(&c, "enp3s0", true);
    t.file("proc/net/route", "Iface\nenp3s0 00000000 0144A8C0 0003 0 0 100 00000000 0 0 0\n");
    assert!(check_pci(&t.host(), &m).unwrap_err().to_string().contains("default route"));
    let r = attach_pci(&t.host(), &mut m, &json!({"address": CARD})).unwrap();
    assert!(r["ok"] == false && r["warnings"][0]["code"] == "default-route", "{r}");
    let r = attach_pci(&t.host(), &mut m, &json!({"address": CARD, "accept": ["default-route"]})).unwrap();
    assert_eq!(r["ok"], true);
    check_pci(&t.host(), &m).unwrap();
}

#[test]
fn a_power_on_that_can_not_be() {
    let t = Tree::new("pt-refuse");
    t.pci(CARD, "8086:a348", "040300", Some(7), "vfio-pci");
    let mut m = machine(&t);
    attach_pci(&t.host(), &mut m, &json!({"address": CARD})).unwrap();
    // another VM has it open
    t.file("proc/99/comm", "qemu-system-x86\n");
    t.dir("proc/99/fd");
    std::os::unix::fs::symlink("/dev/vfio/7", t.root.join("proc/99/fd/30")).unwrap();
    assert!(check_pci(&t.host(), &m).unwrap_err().to_string().contains("in use by another VM: qemu-system-x86 (99)"));
    std::fs::remove_file(t.root.join("proc/99/fd/30")).unwrap();
    // a card more in the group
    t.pci("0000:03:00.1", "8086:a348", "040300", Some(7), "");
    assert!(check_pci(&t.host(), &m).unwrap_err().to_string().contains("contains 0000:03:00.1 too"));
    // another card at the address
    t.pci(CARD, "10de:2484", "030000", Some(7), "");
    assert!(check_pci(&t.host(), &m).unwrap_err().to_string().contains("not in this host now"));
    assert_eq!(host_pci(&t.host(), Some(&m))["missing"][0]["address"], CARD);
    // nothing of a refused device is kept
    std::fs::remove_dir(t.root.join("sys/class/iommu/dmar0")).unwrap();
    let r = attach_pci(&t.host(), &mut m, &json!({"address": "0000:03:00.1"})).unwrap();
    assert!(r["ok"] == false && r["refused"][0]["code"] == "iommu-off", "{r}");
    assert_eq!(entries(&m, "pci").len(), 1);
}

#[test]
fn locked_memory() {
    let t = Tree::new("pt-lock");
    assert_eq!(lock_limit(&t.host(), 4 << 30).unwrap(), Some(5 << 30));
    assert!(lock_limit(&t.host(), 16 << 30).unwrap_err().to_string().contains("16.0 GB"));
    t.file("proc/self/limits", "Max locked memory         unlimited            unlimited            bytes\n");
    assert_eq!(lock_limit(&t.host(), 4 << 30).unwrap(), None);
    assert!(host_pci(&t.host(), None)["memory"]["limit_bytes"].is_null());
}

#[test]
fn usb_at_power_on() {
    let t = Tree::new("pt-usb");
    t.usb("1-3", "0403:6001", "USB serial", "ffffff", "ftdi_sio");
    let kbd = t.usb("1-4.2", "046d:c31c", "Keyboard", "030101", "usbhid");
    t.input(&kbd, "input5", "Keyboard", "ff9f207ac14057ff febeffdfffefffff fffffffffffffffe");
    let mut m = machine(&t);
    assert!(attach_usb(&t.host(), &mut m, &json!({"port": "1-3"})).unwrap_err().to_string().contains("powered off"));
    assert!(arguments(&m.meta).is_empty());
    let r = attach_usb(&t.host(), &mut m, &json!({"port": "1-3", "any_port": true, "at_power_on": true})).unwrap();
    assert_eq!(r["key"], "0403:6001");
    // once more, by its port: instead of the first
    let r = attach_usb(&t.host(), &mut m, &json!({"port": "0403:6001", "at_power_on": true})).unwrap();
    assert_eq!((r["key"].as_str(), entries(&m, "usb").len()), (Some("1-3"), 1));
    assert_eq!(arguments(&m.meta), ["-device", "qemu-xhci,id=hostusb,p2=8,p3=8"]);
    let r = attach_usb(&t.host(), &mut m, &json!({"port": "1-4.2", "at_power_on": true})).unwrap();
    assert!(r["ok"] == false && r["warnings"][0]["code"] == "input", "{r}");
    let v = host_usb(&t.host(), Some(&m));
    assert!(v["devices"][0]["attached"] == true && v["devices"][1]["attached"] == false && v["assigned"][0]["present"] == true, "{v}");
    // another device in the port is not it
    t.usb("1-3", "0403:6014", "Other", "ffffff", "ftdi_sio");
    assert_eq!(host_usb(&t.host(), Some(&m))["assigned"][0]["present"], false);
    detach_usb(&mut m, "1-3").unwrap();
    assert!(entries(&m, "usb").is_empty());
}

/// The file goes over the monitor's socket itself, as QEMU's add-fd wants it.
#[test]
fn an_open_file_over_the_monitor() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::fd::{AsFd, AsRawFd};
    let t = Tree::new("pt-fd");
    let sock = t.root.join("q.sock");
    let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
    let qemu = std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        s.write_all(b"{\"QMP\": {}}\n").unwrap();
        let mut line = String::new();
        BufReader::new(s.try_clone().unwrap()).read_line(&mut line).unwrap();
        s.write_all(b"{\"return\": {}}\n").unwrap();
        let (mut data, mut control) = ([0u8; 64], [0u64; 8]);
        let mut iov = libc::iovec { iov_base: data.as_mut_ptr().cast(), iov_len: 64 };
        unsafe {
            let mut msg: libc::msghdr = std::mem::zeroed();
            (msg.msg_iov, msg.msg_iovlen) = (&mut iov, 1);
            (msg.msg_control, msg.msg_controllen) = (control.as_mut_ptr().cast(), 64);
            assert!(libc::recvmsg(s.as_raw_fd(), &mut msg, 0) > 0);
            let c = libc::CMSG_FIRSTHDR(&msg);
            assert!(!c.is_null() && (*c).cmsg_type == libc::SCM_RIGHTS);
            let fd = std::ptr::read_unaligned(libc::CMSG_DATA(c).cast::<libc::c_int>());
            let mut b = [0u8; 5];
            assert_eq!(libc::read(fd, b.as_mut_ptr().cast(), 5), 5);
            assert_eq!(&b, b"hello");
        }
        s.write_all(b"{\"return\": {\"fdset-id\": 3, \"fd\": 20}}\n").unwrap();
    });
    t.file("f", "hello");
    let f = std::fs::File::open(t.root.join("f")).unwrap();
    let mut q = crate::qmp::Qmp::connect(&crate::qmp::Endpoint::Unix(sock), Duration::from_secs(5)).unwrap();
    assert_eq!(q.give_file(f.as_fd()).unwrap(), "/dev/fdset/3");
    qemu.join().unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn usb_files_stay_for_a_second_start() {
    let t = Tree::new("pt-again");
    t.file("dev", "usb");
    let file = || std::fs::File::open(t.root.join("dev")).unwrap().into();
    // a start whose 3D may fail: the next one needs the same files
    let mut h = Held::of_usb(vec![("1:2".into(), file())]);
    assert_eq!(h.usb_files(true).len(), 1);
    assert_eq!(h.usb_files(true).len(), 1, "the second start has them too");
    h.handed_over();
    assert!(h.usb_files(true).is_empty(), "QEMU's alone once no second start can follow");
    let mut h = Held::of_usb(vec![("1:2".into(), file())]);
    assert_eq!(h.usb_files(false).len(), 1);
    assert!(h.usb_files(true).is_empty());
}
