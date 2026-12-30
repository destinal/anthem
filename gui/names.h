// What the settings are called in the windows: the name of each, a line under it, the names of its
// choices, and the page of the settings it is on. The engine's catalogue (anthem_settings_json) stays
// the authority for what there is: a setting or a choice that is not named here is shown with the
// catalogue's own words, on the page of its group.
#pragma once
#include <QtWidgets>

namespace names {

// A machine's name that is not taken yet: `plain`, or with the first free number
inline QString freeName(const QString &plain, const QStringList &taken)
{
    QString n = plain;
    for (int i = 2; taken.contains(n, Qt::CaseInsensitive); i++)
        n = QStringLiteral("%1 %2").arg(plain).arg(i);
    return n;
}

struct Name {
    QString page, label, note;
    bool advanced = false;
};

// the pages of the settings, in their order
inline QStringList pages()
{
    return {QObject::tr("System"), QObject::tr("Storage"), QObject::tr("Display"), QObject::tr("Network"),
            QObject::tr("USB"), QObject::tr("PCI passthrough"), QObject::tr("Sharing and audio"), QObject::tr("Debugging"),
            QObject::tr("Machine identity")};
}

inline const QList<QPair<QString, Name>> &table()
{
    const auto t = [](const char *s) { return QObject::tr(s); };
    static const QString system = pages()[0], storage = pages()[1], display = pages()[2], network = pages()[3], pci = pages()[5], sharing = pages()[6], debugging = pages()[7];
    static const QList<QPair<QString, Name>> all = {
        {"memory", {system, t("Memory (RAM)"), t("Allocated to the guest while it is running.")}},
        {"cpus", {system, t("Processors (vCPUs)"), QString()}},
        {"input", {system, t("Keyboard and pointing device"), t("An absolute pointer needs no mouse grab.")}},
        {"laptop", {system, t("Laptop mode"), t("Emulates an ACPI battery, AC adapter, lid, sleep button, backlight and a touchpad.")}},
        {"laptop_battery", {system, t("Battery and AC adapter"), QString(), true}},
        {"battery_design", {system, t("Battery design capacity"), QString(), true}},
        {"battery_full", {system, t("Battery full-charge capacity"), QString(), true}},
        {"battery_cycles", {system, t("Battery cycle count"), QString(), true}},
        {"laptop_lid", {system, t("Lid switch"), QString(), true}},
        {"laptop_backlight", {system, t("ACPI backlight"), t("The guest sets the level. It is read-only on the host."), true}},
        {"laptop_touchpad", {system, t("Touchpad"), QString(), true}},
        {"cpu", {system, t("CPU model"), t("QEMU -cpu. Haswell-noTSX is the proven model for macOS 27."), true}},
        {"priority", {system, t("Host scheduling priority"), t("Nice value of the QEMU threads, -20 to 19."), true}},
        {"macos", {system, t("Boot image version"), t("Build of the kernel and kexts on the boot image."), true}},
        {"disk_bus", {storage, t("Controller"), QString()}},
        {"disk_writes", {storage, t("Disk mode"), t("Non-persistent disks revert to the same state at every power-off.")}},
        {"installer", {storage, t("Installer medium"), t("Attached as a USB device. Boots only while the virtual disk is empty.")}},
        {"stick_writable", {storage, t("Writable boot image"), t("Runs from a writable copy of the boot image."), true}},
        {"gpu", {display, t("Graphics adapter"), QString()}},
        {"resolution", {display, t("Resolution"), t("Initial mode. Needs virtio-gpu.")}},
        {"displays", {display, t("Displays"), t("More than one needs virtio-gpu.")}},
        {"gpu_vulkan", {display, t("Host Vulkan driver"), t("For 3D acceleration."), true}},
        {"gpu_priority", {display, t("GPU queue priority"), t("Highest Vulkan queue priority the guest may request."), true}},
        {"gpu_blob", {display, t("Blob resources"), t("Zero-copy scanout from guest memory. Needs /dev/udmabuf."), true}},
        {"screen", {display, t("Display backend"), QString(), true}},
        {"qemu_window", {display, t("QEMU GTK window"), t("Opened in addition to the console."), true}},
        {"network", {network, t("Attached to"), t("With NAT the guest is reachable only through forwarded ports.")}},
        {"nic", {network, t("Network adapter"), QString()}},
        {"wifi", {network, t("Wi-Fi adapter"), t("Emulated card with simulated access points, for driver tests.")}},
        {"forward", {network, t("Port forwarding"), t("tcp:HOST:GUEST or udp:HOST:GUEST, separated by commas. Bound to 127.0.0.1.")}},
        {"vsock", {network, t("vsock"), t("AF_VSOCK sockets between host and guest."), true}},
        {"iommu", {pci, t("Virtual IOMMU (VT-d)"), t("Emulated for the guest, for testing drivers that need DMA remapping. Experimental."), true}},
        {"share", {sharing, t("Shared folder"), t("Host folder, attached with virtio-fs.")}},
        {"share_tag", {sharing, t("Mount tag"), t("Mounted at /Volumes/<tag>."), true}},
        {"sound", {sharing, t("Audio controller"), QString()}},
        {"audio", {sharing, t("Host audio driver"), QString()}},
        {"adb", {debugging, t("adb service"), t("Root shell and file transfer over virtio-console. No authentication, bound to 127.0.0.1.")}},
        {"gdb", {debugging, t("GDB stub"), t("QEMU's gdb remote protocol on a socket in the VM's folder.")}},
        {"pvpanic", {debugging, t("pvpanic device"), t("Reports guest kernel panics to the host.")}},
        {"on_panic", {debugging, t("On kernel panic"), QString()}},
        {"qemu", {debugging, t("QEMU binary"), t("Another qemu-system-x86_64 for this VM."), true}},
        {"qemu_args", {debugging, t("Additional QEMU arguments"), t("Appended to the command line."), true}},
    };
    return all;
}

inline int placeOf(const QString &key)
{
    const auto &all = table();
    for (int i = 0; i < all.size(); i++)
        if (all[i].first == key)
            return i;
    return -1;
}

// s: the setting as the catalogue has it
inline Name of(const QJsonObject &s)
{
    const int at = placeOf(s["key"].toString());
    if (at >= 0)
        return table()[at].second;
    static const QHash<QString, QString> pageOf = {{"System", pages()[0]}, {"Input", pages()[0]}, {"Laptop", pages()[0]}, {"Storage", pages()[1]}, {"Display", pages()[2]},
                                                   {"Network", pages()[3]}, {"USB", pages()[4]}, {"Hardware", pages()[5]}, {"PCI", pages()[5]}, {"Sharing", pages()[6]}, {"Sound", pages()[6]}};
    return {pageOf.value(s["group"].toString(), pages()[7]), s["label"].toString(), s["help"].toString(), s["group"].toString() == "Advanced"};
}

// "16G", "6144M" as people read it
inline QString size(const QString &value)
{
    bool ok = false;
    const double n = value.chopped(1).toDouble(&ok);
    const QChar unit = value.isEmpty() ? QChar() : value.back().toUpper();
    if (!ok || (unit != 'G' && unit != 'M'))
        return value;
    return QObject::tr("%1 GB").arg(QLocale().toString(unit == 'G' ? n : n / 1024, 'g', 4));
}

// A choice's name; the value itself where it has none here
inline QString choice(const QString &key, const QString &value)
{
    const auto t = [](const char *s) { return QObject::tr(s); };
    static const QHash<QString, QString> all = {
        {"disk_bus=virtio", t("virtio-blk")}, {"disk_bus=nvme", t("NVMe")},
        {"disk_writes=keep", t("Persistent")}, {"disk_writes=discard", t("Non-persistent")},
        {"gpu=auto", t("Automatic")}, {"gpu=std", t("Standard VGA")}, {"gpu=virtio", t("virtio-gpu, 2D")}, {"gpu=virtio-3d", t("virtio-gpu, 3D acceleration")},
        {"gpu_priority=normal", t("Normal")}, {"gpu_priority=high", t("High, realtime")},
        {"gpu_vulkan=auto", t("Automatic")}, {"gpu_vulkan=nvidia", t("NVIDIA")}, {"gpu_vulkan=amd", t("AMD (RADV)")}, {"gpu_vulkan=intel", t("Intel (ANV)")}, {"gpu_vulkan=lavapipe", t("lavapipe (software)")},
        {"screen=native", t("D-Bus, dma-buf")}, {"screen=vnc", t("VNC")},
        {"input=usb", t("USB keyboard and tablet")}, {"input=virtio", t("virtio keyboard and tablet")}, {"input=virtio-mouse", t("virtio, relative mouse")}, {"input=none", t("None")},
        {"network=user", t("NAT")}, {"network=none", t("Not attached")},
        {"nic=virtio", t("virtio-net")}, {"nic=e1000e", t("Intel 82574L (e1000e)")}, {"nic=i219", t("Intel I219-LM")}, {"nic=rtl8111", t("Realtek RTL8111F")}, {"nic=rtl8111h", t("Realtek RTL8111H")},
        {"nic=rtl8125", t("Realtek RTL8125B")}, {"nic=rtl8126", t("Realtek RTL8126")}, {"nic=i226", t("Intel I226-V")}, {"nic=i210", t("Intel I210")}, {"nic=i350", t("Intel I350")},
        {"nic=igb", t("Intel 82576 (igb)")}, {"nic=i82579", t("Intel 82579")}, {"nic=aqc107", t("Aquantia AQC107")}, {"nic=aqc113", t("Marvell AQC113")}, {"nic=bcm57766", t("Broadcom BCM57766")},
        {"nic=ar8171", t("Qualcomm Atheros AR8171")}, {"nic=x550", t("Intel X550")}, {"nic=x520", t("Intel X520 (82599)")}, {"nic=rtl8153", t("Realtek RTL8153 (USB)")}, {"nic=rtl8156", t("Realtek RTL8156 (USB)")},
        {"nic=ax88179", t("ASIX AX88179 (USB)")}, {"nic=yukon", t("Marvell Yukon 88E8057")},
        {"wifi=off", t("None")}, {"wifi=ax200", t("Intel AX200")}, {"wifi=ax201", t("Intel AX201")},
        {"sound=off", t("None")}, {"sound=virtio", t("virtio-snd")}, {"sound=hda", t("Intel HD Audio")},
        {"audio=auto", t("Automatic")}, {"audio=pipewire", t("PipeWire")}, {"audio=pa", t("PulseAudio")}, {"audio=none", t("Null output")}, {"audio=wav", t("WAV file")},
        {"macos=disk", t("Same as the installed system")},
        {"on_panic=pause", t("Pause the VM")}, {"on_panic=none", t("Continue (KDP)")}, {"on_panic=shutdown", t("Power off the VM")},
    };
    return all.value(key + '=' + value, value);
}

// The display adapter of a machine (its status): what gpu=auto took, or would take, is said with it
inline QString adapter(const QJsonObject &status)
{
    const QString set = status["settings"].toObject()["gpu"].toString(), card = status["graphics"].toObject()["card"].toString();
    if (card.isEmpty() || card == set)
        return choice("gpu", set);
    return set == "auto" ? QObject::tr("Automatic: %1").arg(choice("gpu", card)) : choice("gpu", card);
}

// Why gpu=auto took no faster adapter, or why its system has Standard VGA; empty: there is nothing to say
inline QString adapterWhy(const QJsonObject &status)
{
    const QJsonObject g = status["graphics"].toObject();
    const QString failed = g["failed"].toObject()["why"].toString(), why = g["why"].toString();
    return failed.isEmpty() || g["card"].toString() == "virtio-3d" ? why : QObject::tr("QEMU failed to start with 3D acceleration: %1").arg(failed);
}

// Why a running machine cannot be suspended (its status); empty: it can
inline QString noSuspend(const QJsonObject &status)
{
    static const QHash<QString, QString> all = {
        {"3d", QObject::tr("3D acceleration: QEMU cannot save virgl's state")},
        {"share", QObject::tr("shared folder: virtiofsd's state is not saved")},
        {"wifi", QObject::tr("emulated Wi-Fi adapter: the QEMU model has no migration state")},
        {"nic", QObject::tr("USB network adapter: the QEMU model has no migration state")},
        {"pci", QObject::tr("PCI passthrough: vfio-pci devices cannot be saved")},
    };
    QStringList why;
    for (const auto &w : status["cannot_suspend"].toArray())
        why << all.value(w.toString(), w.toString());
    return why.isEmpty() ? QString() : QObject::tr("Suspend is not available with this configuration.\n%1").arg(why.join('\n'));
}

// The vCPUs wait for the host's processor so much that the guest stands still for seconds; empty while they do not
inline QString contention(const QJsonObject &status)
{
    const int share = status["run"].toObject()["cpu_ready"].toInt();
    if (share <= 0)
        return QString();
    const QJsonObject p = status["priority"].toObject();
    const int nice = p["qemu"].toInt();
    return nice > p["wanted"].toInt() ? QObject::tr("Host CPU contention: vCPU ready time %1 %, QEMU at nice %2").arg(share).arg(nice)
                                      : QObject::tr("Host CPU contention: vCPU ready time %1 %").arg(share);
}

} // namespace names
