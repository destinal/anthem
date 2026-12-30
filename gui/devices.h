// The host's USB and PCI devices on the Settings pages: which there are, which of them this VM has, Attach and
// Detach. What the library says about a device (why it cannot be attached, what attaching it takes from the
// host) is shown in its words; a warning is asked about before anything is done.
#pragma once
#include "actions.h"
#include "names.h"
#include "shell.h"
#include "widgets.h"

namespace settings {

class HostDevices : public QWidget
{
public:
    enum Kind { Usb, Pci };
    HostDevices(Kind kind, const QString &id, bool running) : kind(kind), id(id), running(running)
    {
        const shell::Look l = shell::look();
        v = new QVBoxLayout(this);
        v->setContentsMargins(0, 0, 0, 0);
        v->setSpacing(0);
        auto *top = new QWidget;
        auto *h = new QHBoxLayout(top);
        h->setContentsMargins(0, l.px(13), 0, l.px(13));
        h->setSpacing(l.px(14));
        auto *texts = new QVBoxLayout;
        texts->setSpacing(2);
        texts->addWidget(words(kind == Usb ? tr("USB passthrough") : tr("PCI passthrough (VFIO)"), l.text, QFont::Medium));
        texts->addWidget(words(kind == Usb ? tr("Host devices. A device attached to the VM is not available to the host.")
                                           : tr("Host devices, attached by IOMMU group at power-on. Returned to the host at power-off."), l.soft));
        said = words(QString(), l.badText);
        said->hide();
        texts->addWidget(said);
        h->addLayout(texts, 1);
        sum = words(QString(), l.soft);
        sum->setWordWrap(false);
        h->addWidget(sum, 0, Qt::AlignTop);
        auto *again = new QPushButton(tr("Rescan"));
        again->setProperty("shell", "plain");
        connect(again, &QPushButton::clicked, this, [this] { read(); });
        h->addWidget(again, 0, Qt::AlignTop);
        v->addWidget(top);
        list = new QVBoxLayout;
        list->setSpacing(0);
        v->addLayout(list);
        more = new QPushButton;
        more->setProperty("shell", "link");
        more->hide();
        connect(more, &QPushButton::clicked, this, [this] {
            showAll = !showAll;
            draw(shownNow);
        });
        v->addWidget(more, 0, Qt::AlignLeft);
        note = words(tr("Reading the host's devices"), l.soft);
        note->setContentsMargins(0, l.px(13), 0, l.px(13));
        v->addWidget(note);
        read();
    }
    // For pictures and tests: "press NAME" (a device's button)
    void press(const QString &device)
    {
        for (QPushButton *b : findChildren<QPushButton *>())
            if (b->accessibleName().endsWith(device) && b->isEnabled())
                return b->click();
    }

private:
    using Call = std::function<char *()>;

    static QLabel *words(const QString &text, const QColor &color, QFont::Weight weight = QFont::Normal)
    {
        auto *w = new QLabel(text);
        w->setTextFormat(Qt::PlainText);
        w->setWordWrap(true);
        QPalette p = w->palette();
        p.setColor(QPalette::WindowText, color);
        w->setPalette(p);
        QFont f = w->font();
        f.setWeight(weight);
        w->setFont(f);
        return w;
    }
    void read()
    {
        const QByteArray i = id.toUtf8();
        const bool usb = kind == Usb;
        async(this, [i, usb] { return take(usb ? anthem_host_usb_json(i.constData()) : anthem_host_pci_json(i.constData())); }, [this](const QJsonObject &r) {
            if (r["ok"].toBool(true))
                draw(r);
            else
                note->setText(r["error"].toString());
        });
    }
    void draw(const QJsonObject &r)
    {
        shownNow = r;
        kind == Usb ? drawUsb(r) : drawPci(r);
    }
    // something done to a device: the answer, then the list as it is now
    void go(const QByteArray &options, const std::function<char *(const QByteArray &id, const QByteArray &options)> &call, const QString &name, bool asks)
    {
        if (busy)
            return;
        busy = true;
        for (QPushButton *b : findChildren<QPushButton *>())
            b->setEnabled(false);
        say(asks ? tr("Waiting for authorization") : QString(), false);
        const QByteArray i = id.toUtf8();
        async(this, [i, options, call] { return take(call(i, options)); }, [this, options, call, name, asks](const QJsonObject &r) {
            busy = false;
            const QJsonArray warnings = r["warnings"].toArray();
            say(r["ok"].toBool() || !warnings.isEmpty() ? QString() : r["error"].toString(), true);
            if (!r["ok"].toBool() && !warnings.isEmpty()) {
                // what attaching it means for the host: asked, then done with those warnings accepted
                QStringList what;
                QJsonArray codes;
                for (const auto &w : warnings) {
                    what << w.toObject()["text"].toString();
                    codes << w.toObject()["code"];
                }
                if (sure(this, tr("Anthem"), tr("Attach \"%1\" to the VM?").arg(name), what.join(QStringLiteral("\n\n")), tr("Attach"))) {
                    QJsonObject o = QJsonDocument::fromJson(options).object();
                    o["accept"] = codes;
                    return go(QJsonDocument(o).toJson(QJsonDocument::Compact), call, name, asks);
                }
            }
            read();
        });
    }
    void say(const QString &text, bool bad)
    {
        const shell::Look l = shell::look();
        QPalette p = said->palette();
        p.setColor(QPalette::WindowText, bad ? l.badText : l.soft);
        said->setPalette(p);
        said->setText(text);
        said->setVisible(!text.isEmpty());
    }
    void empty()
    {
        while (QLayoutItem *it = list->takeAt(0)) {
            if (it->widget()) {
                it->widget()->hide();
                it->widget()->deleteLater();
            }
            delete it;
        }
    }
    static QString texts(const QJsonArray &a)
    {
        QStringList t;
        for (const auto &x : a)
            t << x.toObject()["text"].toString();
        return t.join('\n');
    }
    // One device: its name, where it is, a remark, its button
    void row(const QString &name, const QString &where, const QString &remark, bool bad, const QString &verb, bool can, std::function<void()> act, QCheckBox *tick = nullptr)
    {
        const shell::Look l = shell::look();
        list->addWidget(new shell::Rule);
        auto *box = new QWidget;
        auto *h = new QHBoxLayout(box);
        h->setContentsMargins(0, l.px(12), 0, l.px(12));
        h->setSpacing(l.px(14));
        auto *t = new QVBoxLayout;
        t->setSpacing(2);
        t->addWidget(words(name, l.text, QFont::Medium));
        t->addWidget(words(where, l.soft));
        if (!remark.isEmpty())
            t->addWidget(words(remark, bad ? l.badText : l.soft));
        if (tick)
            t->addWidget(tick);
        h->addLayout(t, 1);
        auto *b = new QPushButton(verb);
        b->setProperty("shell", "plain");
        b->setAccessibleName(QStringLiteral("%1 %2").arg(verb, name));
        b->setMinimumWidth(l.px(96));
        b->setEnabled(can);
        connect(b, &QPushButton::clicked, this, act);
        h->addWidget(b, 0, Qt::AlignTop);
        list->addWidget(box);
    }
    static QByteArray json(const QJsonObject &o) { return QJsonDocument(o).toJson(QJsonDocument::Compact); }

    void drawUsb(const QJsonObject &r)
    {
        empty();
        const auto detach = [this](const QString &key, const QString &name) {
            go(key.toUtf8(), [](const QByteArray &i, const QByteArray &k) { return anthem_usb_detach_json(i.constData(), k.constData()); }, name, false);
        };
        const auto attach = [this](const QString &port, const QString &name, bool powerOn, bool anyPort, bool asks) {
            go(json({{"port", port}, {"at_power_on", powerOn}, {"any_port", anyPort}}),
               [](const QByteArray &i, const QByteArray &o) { return anthem_usb_attach_json(i.constData(), o.constData()); }, name, asks);
        };
        QHash<QString, QJsonObject> mine;
        for (const auto &x : r["assigned"].toArray())
            mine.insert(x.toObject()["key"].toString(), x.toObject());
        int count = 0, attached = 0;
        for (const auto &x : r["devices"].toArray()) {
            const QJsonObject d = x.toObject();
            const QString name = d["name"].toString(), port = d["port"].toString(), key = d["key"].toString();
            const bool has = d["attached"].toBool(), refused = !d["refused"].toArray().isEmpty();
            const QJsonObject entry = mine.take(key);
            const int speed = d["speed_mbps"].toInt();
            const QString where = tr("%1:%2, port %3, %4").arg(d["vendor"].toString(), d["product"].toString(), port, speed >= 1000 ? tr("%1 Gbit/s").arg(speed / 1000) : tr("%1 Mbit/s").arg(speed));
            QCheckBox *tick = nullptr;
            if (has && running) {       // (while the VM is off its list is what it gets at power-on, nothing else)
                tick = new QCheckBox(tr("Attach at power-on"));
                tick->setProperty("shell", "check");
                tick->setChecked(d["at_power_on"].toBool());
                const bool any = !entry["port"].isString();
                connect(tick, &QCheckBox::clicked, this, [=](bool on) { attach(port, name, on, any, false); });
            }
            const QString error = entry["error"].toString();
            row(name, where, refused && !has ? texts(d["refused"].toArray()) : !error.isEmpty() ? error : has ? (d["connected"].toBool() ? tr("Attached") : tr("Attached at the next power-on")) : QString(),
                !error.isEmpty(), has ? tr("Detach") : tr("Attach"), has || !refused,
                [=] { has ? detach(key, name) : attach(port, name, !running, false, running); }, tick);
            count++;
            attached += has;
        }
        for (const QJsonObject &d : std::as_const(mine)) {      // (in the VM's list, but not plugged in)
            const QString name = d["name"].toString(), key = d["key"].toString();
            row(name, QStringLiteral("%1:%2").arg(d["vendor"].toString(), d["product"].toString()), tr("Not connected to the host"), false, tr("Detach"), true, [=] { detach(key, name); });
            attached++;
            count++;
        }
        finish(count, attached, tr("No USB devices on this host."));
    }

    // Where a PCI device stands in the list: GPUs, network, USB, storage, audio. "Rest": other kinds (the
    // chipset's own), and what the host is using itself, by the library's judgement of it.
    enum { Rest = 6 };
    static int rank(const QJsonObject &d)
    {
        for (const auto &x : d["refused"].toArray()) {
            const QString code = x.toObject()["code"].toString();
            if (code != "iommu-off" && code != "no-group")      // (says nothing about this device)
                return Rest;
        }
        for (const auto &x : d["warnings"].toArray())
            if (QStringList{"default-route", "network", "input"}.contains(x.toObject()["code"].toString()))
                return Rest;
        const int c = d["class_code"].toString().toInt(nullptr, 16);
        switch (c >> 16) {
        case 0x03: return 1;
        case 0x02: case 0x0d: return 2;     // (0d: wireless controllers)
        case 0x0c: return (c >> 8) == 0x0c03 ? 3 : int(Rest);
        case 0x01: return 4;
        case 0x04: return 5;
        }
        return Rest;
    }
    void drawPci(const QJsonObject &r)
    {
        empty();
        const auto detach = [this](const QString &address, const QString &name) {
            go(address.toUtf8(), [](const QByteArray &i, const QByteArray &a) { return anthem_pci_detach_json(i.constData(), a.constData()); }, name, false);
        };
        int count = 0, attached = 0;
        const auto show = [&](const QJsonObject &d) {
            const QString name = d["name"].toString(), address = d["address"].toString();
            const bool has = d["attached"].toBool(), refused = !d["refused"].toArray().isEmpty();
            QStringList where{address, d["class"].toString()};
            if (d["group"].isDouble())
                where << tr("IOMMU group %1").arg(d["group"].toInt());
            where << (d["driver"].isString() ? tr("host driver %1").arg(d["driver"].toString()) : tr("no host driver"));
            QStringList remark;
            if (has)
                remark << (running ? tr("Attached. Changes take effect at the next power-on.") : tr("Attached at the next power-on"));
            else if (refused)
                remark << texts(d["refused"].toArray());
            QStringList with;
            for (const auto &a : d["group_with"].toArray())
                with << a.toString();
            if (!with.isEmpty() && (has || !refused))
                remark << (has ? tr("Attached together with %1 (same IOMMU group)") : tr("Will attach together with %1 (same IOMMU group)")).arg(with.join(QStringLiteral(", ")));
            if (!has && !refused && !d["warnings"].toArray().isEmpty())     // (asked about at Attach, too)
                remark << texts(d["warnings"].toArray());
            row(name, where.join(QStringLiteral(", ")), remark.join('\n'), false, has ? tr("Detach") : tr("Attach"), has || !refused, [=] {
                if (has)
                    return detach(address, name);
                go(json({{"address", address}}), [](const QByteArray &i, const QByteArray &o) { return anthem_pci_attach_json(i.constData(), o.constData()); }, name, false);
            });
            count++;
            attached += has;
        };
        // (what this VM has, then what is worth attaching, by kind; the rest only when asked for)
        const QJsonArray devices = r["devices"].toArray();
        int rest = 0;
        for (int pass = 0; pass <= Rest; pass++)
            for (const auto &x : devices) {
                const QJsonObject d = x.toObject();
                if ((d["attached"].toBool() ? 0 : rank(d)) != pass)
                    continue;
                if (pass < Rest || showAll)
                    show(d);
                rest += pass == Rest;
            }
        more->setText(showAll ? tr("Show fewer devices") : tr("Show all devices (%1 more)").arg(rest));
        more->setEnabled(true);
        more->setVisible(rest > 0);
        for (const auto &x : r["missing"].toArray()) {
            const QJsonObject d = x.toObject();
            const QString name = d["name"].toString(), address = d["address"].toString();
            row(name, address, d["text"].toString(), true, tr("Detach"), true, [=] { detach(address, name); });
            count++;
            attached++;
        }
        finish(count, attached, rest ? QString() : tr("No PCI devices on this host."));
        QStringList n;
        if (!count && rest)
            n << tr("No PCI device is free for passthrough: all are in use by the host.");
        n << QStringList{r["iommu"].toObject()["text"].toString()};
        if (attached)
            n << tr("With a PCI device attached, all guest RAM is locked on the host, the VM cannot be suspended, and each power-on asks for the administrator's password.") << r["memory"].toObject()["text"].toString();
        n.removeAll(QString());
        note->setText(n.join('\n'));
        note->setVisible(!n.isEmpty());
    }
    void finish(int count, int attached, const QString &none)
    {
        for (QPushButton *b : findChildren<QPushButton *>())
            if (b->text() == tr("Rescan"))
                b->setEnabled(true);
        sum->setText(count ? tr("%1 attached").arg(attached) : QString());
        note->setText(count ? QString() : none);
        note->setVisible(!count);
    }

    Kind kind;
    QString id;
    bool running, busy = false, showAll = false;
    QJsonObject shownNow;
    QPushButton *more;
    QVBoxLayout *v, *list;
    QLabel *said, *sum, *note;
};

} // namespace settings
