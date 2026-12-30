// The launcher's Settings page: everything that is set for one machine, from the library's catalogue
// (anthem_settings_json: host/core settings.rs) - a new setting appears here without a change to this
// file. names.h says on which page a setting is, what it is called and whether it is an advanced one;
// this file adds what is no setting: the virtual disk's size. The catalogue's whole help, what each
// choice means and what a value needs of this computer is in a row's tip. A change is kept at once
// (OK only goes back to the Details); what the library says of it - an error, or that a running machine
// has it from its next start - is shown at its row, and after an error the row shows the value that is kept.
//
// The switch and the rows' frame are scribbler's settings.h (same author, GPL-2.0-or-later).
#pragma once
#include "widgets.h"
#include "shell.h"
#include "actions.h"
#include "names.h"
#include "devices.h"
#include "identity.h"

// A switch, as on a phone: on at the right.
class Switch : public QAbstractButton
{
public:
    explicit Switch(QWidget *parent = nullptr) : QAbstractButton(parent)
    {
        setCheckable(true);
        setCursor(Qt::PointingHandCursor);
        setFocusPolicy(Qt::StrongFocus);
        setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Fixed);
    }
    QSize sizeHint() const override { return {46, 26}; }

protected:
    void paintEvent(QPaintEvent *) override
    {
        const shell::Look l = shell::look();
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        if (!isEnabled())
            p.setOpacity(0.55);
        const QRectF r = QRectF(rect()).adjusted(1, 1, -1, -1);
        const QColor off = l.dark ? QColor(0x43, 0x4b, 0x59) : QColor(0xb4, 0xba, 0xc4);
        p.setPen(Qt::NoPen);
        p.setBrush(!isChecked() ? off : l.accent);
        p.drawRoundedRect(r, r.height() / 2, r.height() / 2);
        const double d = r.height() - 6;
        p.setBrush(Qt::white);
        p.drawEllipse(QRectF(isChecked() ? r.right() - 3 - d : r.left() + 3, r.top() + 3, d, d));
        if (hasFocus()) {
            p.setBrush(Qt::NoBrush);
            p.setPen(QPen(l.mark, 1.5));
            p.drawRoundedRect(r.adjusted(-0.25, -0.25, 0.25, 0.25), r.height() / 2, r.height() / 2);
        }
    }
};


// A box of choices drawn as the frame's fields are
class ChoiceBox : public QComboBox
{
public:
    explicit ChoiceBox(QWidget *parent = nullptr) : QComboBox(parent)
    {
        setFocusPolicy(Qt::StrongFocus);
        setFixedHeight(shell::look().px(40));
    }

protected:
    // (the wheel turns the page; a box is changed by a click or a key)
    void wheelEvent(QWheelEvent *e) override { e->ignore(); }
    void paintEvent(QPaintEvent *) override
    {
        const shell::Look l = shell::look();
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        if (!isEnabled())
            p.setOpacity(0.55);
        p.setPen(QPen(hasFocus() || (isEditable() && lineEdit()->hasFocus()) ? l.mark : l.buttonLine, 1));
        p.setBrush(isEditable() ? l.field : underMouse() ? l.buttonOver : l.button);
        p.drawRoundedRect(QRectF(rect()).adjusted(0.5, 0.5, -0.5, -0.5), 6, 6);
        const int room = l.px(30);
        const double x = width() - l.px(18), y = height() / 2.0 - 1.5;
        p.setPen(QPen(l.soft, 1.6, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
        p.setBrush(Qt::NoBrush);
        p.drawPolyline(QPolygonF{{x - 4, y}, {x, y + 4}, {x + 4, y}});
        if (!isEditable()) {
            p.setPen(l.text);
            const QRect field = rect().adjusted(l.px(12), 0, -room, 0);
            p.drawText(field, Qt::AlignVCenter | Qt::AlignLeft, fontMetrics().elidedText(currentText(), Qt::ElideRight, field.width()));
        }
    }
};

// The pages of settings: their names on the left, the rows of the one in front, and under it what takes
// back and what goes back to the machine's Details. A change is kept at once.
class SettingsPage : public QWidget
{
public:
    std::function<void()> onChanged;        // a setting of the machine was changed
    std::function<void()> onDone;           // OK

    SettingsPage()
    {
        const shell::Look l = shell::look();
        setObjectName(QStringLiteral("settingsPage"));
        setStyleSheet(shell::sheet(l));
        auto *whole = new QHBoxLayout(this);
        whole->setContentsMargins(0, 0, 0, 0);
        whole->setSpacing(0);
        // the pages
        auto *left = new QWidget;
        left->setFixedWidth(qMax(l.px(196), fontMetrics().horizontalAdvance(tr("Advanced settings")) + l.px(70)));
        auto *lv = new QVBoxLayout(left);
        lv->setContentsMargins(l.px(16), l.px(16), l.px(10), l.px(16));
        lv->setSpacing(l.px(4));
        tabsBox = new QVBoxLayout;
        tabsBox->setSpacing(l.px(4));
        lv->addLayout(tabsBox);
        lv->addStretch(1);
        advanced = new QCheckBox(tr("Advanced settings"));
        advanced->setProperty("shell", "check");
        advanced->setChecked(QSettings().value("settings/advanced").toBool());
        connect(advanced, &QCheckBox::toggled, this, [this](bool on) {
            QSettings().setValue("settings/advanced", on);
            shown.clear();
            rebuild();
        });
        lv->addWidget(advanced);
        whole->addWidget(left);
        auto *side = new QFrame;
        side->setFixedWidth(1);
        side->setStyleSheet(QStringLiteral("background: %1;").arg(l.line.name()));
        whole->addWidget(side);
        // the page in front
        auto *right = new QVBoxLayout;
        right->setContentsMargins(0, 0, 0, 0);
        right->setSpacing(0);
        scroll = new QScrollArea;
        scroll->setWidgetResizable(true);
        scroll->setFrameShape(QFrame::NoFrame);
        scroll->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        auto *page = new QWidget;
        auto *v = new QVBoxLayout(page);
        v->setContentsMargins(l.px(28), l.px(12), l.px(28), l.px(20));
        v->setSpacing(l.px(8));
        wrong = words(QString(), l.badText);
        wrong->hide();
        v->addWidget(wrong);
        groups = new QVBoxLayout;
        groups->setSpacing(0);
        v->addLayout(groups);
        v->addStretch(1);
        scroll->setWidget(page);
        right->addWidget(scroll, 1);
        // under it
        auto *foot = new QWidget;
        foot->setObjectName(QStringLiteral("settingsFoot"));
        foot->setStyleSheet(QStringLiteral("QWidget#settingsFoot { background: %1; border-top: 1px solid %2; }").arg(l.side.name(), l.line.name()));
        auto *fh = new QHBoxLayout(foot);
        fh->setContentsMargins(l.px(28), l.px(11), l.px(28), l.px(11));
        fh->setSpacing(l.px(10));
        lead = words(QString(), l.soft);
        fh->addWidget(lead, 1);
        restore = new QPushButton(tr("Restore defaults"));
        restore->setProperty("shell", "plain");
        connect(restore, &QPushButton::clicked, this, [this] { restoreAll(); });
        fh->addWidget(restore);
        auto *ok = new QPushButton(tr("OK"));
        ok->setProperty("shell", "main");
        ok->setMinimumWidth(l.px(90));
        connect(ok, &QPushButton::clicked, this, [this] {
            // (a value being typed is taken: its field is left)
            if (QWidget *f = focusWidget())
                f->clearFocus();
            if (onDone)
                onDone();
        });
        fh->addWidget(ok);
        right->addWidget(foot);
        whole->addLayout(right, 1);
        sayFoot();
        timer = new QTimer(this);
        connect(timer, &QTimer::timeout, this, [this] { fetch(); });
        timer->start(3000);
    }

    // the machine the page is of
    void setMachine(const QString &machine)
    {
        if (machine == id)
            return;
        id = machine;
        diskSaid.clear();
        diskWrong = false;
        diskInfo = QJsonObject();
        data = QJsonArray();
        shown.clear();
        said.clear();
        rebuild();
        fetch(true);
    }
    void refresh() { fetch(); }

    // What gpu=auto took, or would take, is said at the adapter's row
    void setStatus(const QJsonObject &status)
    {
        const QString now = names::adapter(status) + '\n' + names::adapterWhy(status);
        if (now == adapter)
            return;
        adapter = now;
        refreshItems();
    }

    // The machine was switched off: what was said of its next start is true no longer
    void setRunning(bool on)
    {
        if (on == running)
            return;
        running = on;
        sayFoot();
        refreshDisk();
        if (!on) {
            for (auto it = said.begin(); it != said.end();)
                it = it->second ? std::next(it) : said.erase(it);
            refreshItems();
        }
        if (identity)
            identity->load();
        if (devices) {      // (Attach means another thing now)
            shown.clear();
            rebuild();
        }
    }

    // For pictures and tests: "set KEY VALUE" (as chosen in its row), "default KEY" (its Default pressed),
    // "show KEY" (scrolled to that setting's row), "page NAME", "advanced on|off", "expand GB", "disk" (prints the size)
    void play(const QString &what, const QString &arg)
    {
        if (what == "set")
            apply(arg.section(' ', 0, 0), arg.section(' ', 1));
        else if (what == "default")
            apply(arg, QStringLiteral("default"));
        else if (what == "page")
            choosePage(arg);
        else if (what == "advanced")
            advanced->setChecked(arg == "on");
        else if (what == "identity" && identity)
            identity->press(arg);
        else if (what == "device" && devices)
            devices->press(arg);
        else if (what == "expand")
            expand(arg.toInt());
        else if (what == "disk")
            printf("settings: disk %d GB, no less than %d\n", diskSize ? diskSize->value() : -1, diskSize ? diskSize->minimum() : -1);
        else if (what == "show") {
            const names::Name n = names::of(setting(arg));
            if (n.advanced)
                advanced->setChecked(true);
            choosePage(n.page);
            if (items.contains(arg))
                scroll->ensureWidgetVisible(items[arg].box, 0, 40);
        }
    }

protected:
    void resizeEvent(QResizeEvent *e) override
    {
        QWidget::resizeEvent(e);
        // (made again for another width, but not under a value being typed)
        if (madeFor != controlWidth() && !shown.isEmpty() && !(focusWidget() && scroll->isAncestorOf(focusWidget()) && focusWidget()->hasFocus())) {
            shown.clear();
            rebuild();
        }
    }
    void showEvent(QShowEvent *e) override
    {
        QWidget::showEvent(e);
        fetch();
    }

private:
    struct Item {
        QWidget *box = nullptr;
        QLabel *name = nullptr, *help = nullptr, *note = nullptr;
        QPushButton *toDefault = nullptr;
        Switch *onOff = nullptr;
        QSpinBox *spin = nullptr;
        QComboBox *choice = nullptr;        // (a list of choices, or a field with usual values to pick from)
        QLineEdit *edit = nullptr;
    };

    QLabel *words(const QString &text, const QColor &color, int weight = QFont::Normal, double scale = 1)
    {
        auto *w = new QLabel(text);
        w->setWordWrap(true);
        w->setTextFormat(Qt::PlainText);
        QPalette p = w->palette();
        p.setColor(QPalette::WindowText, color);
        w->setPalette(p);
        QFont f = w->font();
        f.setWeight(QFont::Weight(weight));
        if (scale != 1)
            f.setPixelSize(qRound(shell::look().base * scale));
        w->setFont(f);
        return w;
    }

    // again: asked anew though an answer is on its way (the machine is another, or a setting was just changed):
    // the answer on its way is dropped
    void fetch(bool again = false)
    {
        if ((asking && !again) || id.isEmpty() || !isVisible() || !window()->isVisible())
            return;
        asking = true;
        const QByteArray i = id.toUtf8();
        const quint64 mine = ++asks;
        async(this, [i] { return take(anthem_settings_json(i.constData())); }, [this, mine](const QJsonObject &r) {
            if (mine != asks)
                return;
            asking = false;
            wrong->setText(r["ok"].toBool() ? QString() : r["error"].toString());
            wrong->setVisible(!wrong->text().isEmpty());
            if (r["ok"].toBool())
                data = r["settings"].toArray();
            rebuild();
        });
    }

    QJsonObject setting(const QString &key) const
    {
        for (const auto &v : data)
            if (v.toObject()["key"].toString() == key)
                return v.toObject();
        return QJsonObject();
    }

    // ---- what there is

    // The boxes and rows, made again only when the catalogue is another (its settings, their kinds and choices)
    void rebuild()
    {
        QStringList all;
        for (const auto &v : std::as_const(data)) {
            const QJsonObject s = v.toObject();
            QString one = s["group"].toString() + '/' + s["key"].toString() + '/' + s["kind"].toString() + '/' + QString::number(s["min"].toInt()) + '/' + QString::number(s["max"].toInt());
            for (const auto &c : s["choices"].toArray())
                one += '/' + c.toObject()["value"].toString();
            all << one;
        }
        // (the laptop's parts are rows only while it is one)
        all << setting("laptop")["value"].toString();
        const bool anew = all != shown || id.isEmpty();
        if (anew) {
            setUpdatesEnabled(false);
            madeFor = controlWidth();
            shown = all;
            items.clear();
            clear(groups);
            drawPages();
        }
        refreshItems();
        if (anew) {
            // (laid out before it is painted: else the new rows show for a moment on top of each other)
            groups->activate();
            scroll->widget()->layout()->activate();
            layout()->activate();
            setUpdatesEnabled(true);
        }
    }

    // The names of the pages that have something, and the rows of the one in front
    void drawPages()
    {
        clear(tabsBox);
        diskSize = nullptr;
        QStringList there = names::pages();
        QHash<QString, QStringList> keys;
        for (const auto &v : std::as_const(data)) {
            const names::Name n = names::of(v.toObject());
            const QString key = v.toObject()["key"].toString();
            if ((key.startsWith("laptop_") || key.startsWith("battery_")) && setting("laptop")["value"].toString() != "on")
                continue;
            if (!n.advanced || advanced->isChecked())
                keys[n.page] << v.toObject()["key"].toString();
        }
        // (the host's devices: lists of their own, whatever settings there are beside them)
        const QString usb = names::pages()[4], pci = names::pages()[5], ids = names::pages()[8];
        there.removeIf([&](const QString &p) { return !keys.contains(p) && (data.isEmpty() || (p != usb && p != pci && p != ids)); });
        if (!there.contains(page))
            page = there.value(0);
        for (const QString &name : std::as_const(there)) {
            auto *b = new QPushButton(name);
            b->setProperty("shell", "ghost");
            b->setCheckable(true);
            b->setChecked(name == page);
            b->setCursor(Qt::PointingHandCursor);
            connect(b, &QPushButton::clicked, this, [this, name] { choosePage(name); });
            tabsBox->addWidget(b);
            buttons.insert(name, b);
        }
        QStringList mine = keys.value(page);
        // (in the order of names.h; what it does not name comes after)
        std::stable_sort(mine.begin(), mine.end(), [](const QString &a, const QString &b) {
            const int x = names::placeOf(a), y = names::placeOf(b);
            return (x < 0 ? 1000 : x) < (y < 0 ? 1000 : y);
        });
        const auto rule = [this] { groups->addWidget(new shell::Rule); };
        sayFoot();
        if (page == names::pages()[1] && !mine.isEmpty())
            groups->addWidget(diskRow());
        devices = nullptr;
        identity = nullptr;
        if (page == ids)
            groups->addWidget(identity = new settings::Identity(id));
        if (page == usb || page == pci)
            groups->addWidget(devices = new settings::HostDevices(page == usb ? settings::HostDevices::Usb : settings::HostDevices::Pci, id, running));
        for (const QString &key : std::as_const(mine)) {
            if (groups->count())
                rule();
            groups->addWidget(row(key));
        }
    }
    void choosePage(const QString &name)
    {
        if (name == page || !buttons.contains(name)) {
            if (buttons.contains(name))
                buttons[name]->setChecked(true);
            return;
        }
        // (a value being typed there is taken first)
        if (QWidget *f = focusWidget(); f && groups->parentWidget()->isAncestorOf(f))
            f->clearFocus();
        page = name;
        shown.clear();
        rebuild();
        scroll->verticalScrollBar()->setValue(0);
        buttons[name]->setFocus();
    }
    void clear(QVBoxLayout *l)
    {
        buttons.clear();
        while (QLayoutItem *it = l->takeAt(0)) {
            if (it->widget()) {
                it->widget()->hide();
                it->widget()->deleteLater();
            }
            delete it;
        }
    }
    // (a USB device goes in and out of a running VM)
    void sayFoot()
    {
        lead->setText(!running ? tr("Changes are saved immediately.")
                      : page == names::pages()[4] ? tr("The VM is running. USB devices are attached and detached immediately.")
                                                    : tr("The VM is running. Changes take effect at the next power-on."));
    }

    // ---- the virtual disk's size: it can only grow, and only while the machine is off

    QWidget *diskRow()
    {
        const shell::Look l = shell::look();
        auto *box = new QWidget;
        auto *h = new QHBoxLayout(box);
        h->setContentsMargins(0, l.px(13), 0, l.px(13));
        h->setSpacing(l.px(14));
        auto *texts = new QVBoxLayout;
        texts->setSpacing(2);
        texts->addWidget(words(tr("Virtual disk size"), l.text, QFont::Medium));
        diskNote = words(QString(), l.soft);
        texts->addWidget(diskNote);
        h->addLayout(texts, 1);
        diskSize = new QSpinBox;
        diskSize->setProperty("shell", "find");
        diskSize->setSuffix(tr(" GB"));
        diskSize->setRange(1, 65536);
        diskSize->setAccessibleName(tr("Virtual disk size"));
        diskSize->setEnabled(false);
        connect(diskSize, &QSpinBox::valueChanged, this, [this] { diskGo->setEnabled(diskSize->isEnabled() && diskSize->value() > have()); });
        h->addWidget(diskSize);
        diskGo = new QPushButton(tr("Expand…"));
        diskGo->setProperty("shell", "plain");
        diskGo->setEnabled(false);
        connect(diskGo, &QPushButton::clicked, this, [this] {
            const int to = diskSize->value();
            if (sure(this, tr("Anthem"), tr("Expand the virtual disk to %1 GB?").arg(to), tr("A virtual disk cannot be shrunk again."), tr("Expand")))
                expand(to);
        });
        h->addWidget(diskGo);
        diskSize->setFixedSize(controlWidth() - diskGo->sizeHint().width() - l.px(14), l.px(40));
        refreshDisk();
        askDisk(QString());
        return box;
    }
    int have() const { return qRound(diskInfo["size_gb"].toDouble()); }
    // size: what it is to be ("200G"), or empty: only read
    void askDisk(const QString &size)
    {
        if (id.isEmpty())
            return;
        const QByteArray i = id.toUtf8(), z = size.toUtf8();
        const QString asked = id;
        const bool set = !size.isEmpty();
        async(this, [i, z, set] { return take(anthem_disk_json(i.constData(), set ? z.constData() : nullptr)); }, [this, asked, set](const QJsonObject &r) {
            if (asked != id)
                return;
            diskWrong = !r["ok"].toBool();
            if (!diskWrong)
                diskInfo = r;
            diskSaid = diskWrong ? r["error"].toString() : r["note"].toString();
            refreshDisk();
            if (diskSize && !diskWrong) {
                QSignalBlocker b(diskSize);
                diskSize->setMinimum(have());
                diskSize->setValue(have());
                diskGo->setEnabled(false);
            }
            if (set && !diskWrong && onChanged)
                onChanged();
        });
    }
    void expand(int gb) { askDisk(QStringLiteral("%1G").arg(gb)); }
    void refreshDisk()
    {
        if (!diskSize)
            return;
        const shell::Look l = shell::look();
        diskSize->setEnabled(!running && !diskInfo.isEmpty());
        diskGo->setEnabled(diskSize->isEnabled() && diskSize->value() > have());
        QPalette p = diskNote->palette();
        p.setColor(QPalette::WindowText, diskWrong ? l.badText : l.soft);
        diskNote->setPalette(p);
        const QString used = diskInfo["allocated"].toString();
        QStringList w;
        if (!diskSaid.isEmpty())
            w << diskSaid;
        if (!diskWrong)
            w << (running ? tr("Can be expanded while the VM is powered off.") : tr("Dynamically allocated (qcow2)%1. Can be expanded, not shrunk.").arg(!used.isEmpty() ? tr(", %1 allocated on the host").arg(used) : QString()));
        diskNote->setText(w.join('\n'));
    }

    // ---- Restore defaults: every setting that has another value, after a question; processors and memory go
    // back to what suits this computer (anthem_resources_json), as for a new machine

    void restoreAll()
    {
        QStringList named;
        QJsonObject to;
        for (const auto &v : std::as_const(data)) {
            const QJsonObject s = v.toObject();
            if (s["is_default"].toBool(true) || s["key"] == "cpus" || s["key"] == "memory" || s["key"] == "installer")
                continue;
            to.insert(s["key"].toString(), QStringLiteral("default"));
            named << names::of(s).label;
        }
        const QJsonObject host = take(anthem_resources_json(nullptr));
        const int cpus = host["vcpus"].toObject()["default"].toInt(), ram = host["ram_gb"].toObject()["default"].toInt();
        if (cpus > 0 && setting("cpus")["value"].toString() != QString::number(cpus)) {
            to.insert("cpus", QString::number(cpus));
            named << tr("%1 vCPUs").arg(cpus);
        }
        if (ram > 0 && std::abs(shell::gigabytes(setting("memory")["value"].toString()) - ram) > 0.01) {
            to.insert("memory", QStringLiteral("%1G").arg(ram));
            named << tr("%1 GB RAM").arg(ram);
        }
        if (to.isEmpty()) {
            QMessageBox::information(this, tr("Anthem"), tr("All settings have their default values."));
            return;
        }
        if (!sure(this, tr("Anthem"), tr("Restore the default settings?"), tr("Changes: %1.\n\nThe virtual disk is not changed.").arg(named.join(QStringLiteral(", "))), tr("Restore defaults")))
            return;
        applyAll(to, QString());
    }

    // An amount of memory is "4G" to the library and "4 GB" to people; what is typed may be either
    QString shownAs(const QString &key, const QString &value) const
    {
        static const QRegularExpression amount(QStringLiteral("^(\\d+)([GM])$"));
        const QRegularExpressionMatch m = amount.match(value);
        return setting(key)["kind"].toString() == "size" && m.hasMatch() ? QStringLiteral("%1 %2B").arg(m.captured(1), m.captured(2)) : names::choice(key, value);
    }
    static QString kept(const QString &kind, const QString &typed)
    {
        const QString t = typed.trimmed();
        static const QRegularExpression amount(QStringLiteral("^(\\d+)\\s*([GM])i?B?$"), QRegularExpression::CaseInsensitiveOption);
        const QRegularExpressionMatch m = amount.match(t);
        return kind == "size" && m.hasMatch() ? m.captured(1) + m.captured(2).toUpper() : t;
    }

    // (narrower in a small window: the names and notes beside them need their room)
    int controlWidth() const { return qBound(shell::look().px(200), (width() - shell::look().px(252)) * 42 / 100, shell::look().px(320)); }

    // one setting: its name and a line about it; "Default" where it has another value; what it is set with
    QWidget *row(const QString &key)
    {
        const shell::Look l = shell::look();
        const QJsonObject s = setting(key);
        const names::Name n = names::of(s);
        const QString kind = s["kind"].toString(), label = n.label;
        Item it;
        it.box = new QWidget;
        auto *h = new QHBoxLayout(it.box);
        h->setContentsMargins(0, l.px(13), 0, l.px(13));
        h->setSpacing(l.px(14));
        auto *texts = new QVBoxLayout;
        texts->setSpacing(2);
        it.name = words(label, l.text, QFont::Medium);
        it.help = words(n.note, l.soft);
        it.help->setVisible(!n.note.isEmpty());
        it.note = words(QString(), l.soft);
        texts->addWidget(it.name);
        texts->addWidget(it.help);
        texts->addWidget(it.note);
        h->addLayout(texts, 1);
        it.toDefault = new QPushButton(tr("Default"));
        it.toDefault->setProperty("shell", "link");
        it.toDefault->setCursor(Qt::PointingHandCursor);
        it.toDefault->setAccessibleName(tr("%1: restore default").arg(label));
        const QString usual = s["default"].toString();
        it.toDefault->setToolTip(tr("Default: %1").arg(usual.isEmpty() ? tr("none") : shownAs(key, usual)));
        connect(it.toDefault, &QPushButton::clicked, this, [this, key] { apply(key, QStringLiteral("default")); });
        h->addWidget(it.toDefault);
        // what it is set with
        if (kind == "onoff") {
            it.onOff = new Switch;
            it.onOff->setAccessibleName(label);
            connect(it.onOff, &QAbstractButton::clicked, this, [this, key](bool on) { apply(key, on ? QStringLiteral("on") : QStringLiteral("off")); });
            h->addWidget(it.onOff);
        } else if (kind == "int") {
            it.spin = new QSpinBox;
            it.spin->setRange(s["min"].toInt(), s["max"].toInt());
            it.spin->setAccessibleName(label);
            if (key == "battery_design" || key == "battery_full")
                it.spin->setSuffix(tr(" mWh"));
            it.spin->setKeyboardTracking(false);        // (a number being typed is not a choice until it is whole)
            it.spin->setProperty("shell", "find");
            it.spin->setFixedSize(l.px(130), l.px(40));
            if (key == "cpus")
                it.spin->setMaximum(qMax(s["value"].toString().toInt(), qMin(s["max"].toInt(), QThread::idealThreadCount())));
            QSpinBox *spin = it.spin;
            // (the arrows held: the last number counts, once they rest)
            auto *rest = new QTimer(spin);
            rest->setSingleShot(true);
            rest->setInterval(500);
            connect(spin, &QSpinBox::valueChanged, rest, [rest] { rest->start(); });
            connect(rest, &QTimer::timeout, this, [this, key, spin] {
                if (QString::number(spin->value()) != setting(key)["value"].toString())
                    apply(key, QString::number(spin->value()));
            });
            h->addWidget(it.spin);
        } else if (kind == "choice" || kind == "size" || kind == "resolution") {
            it.choice = new ChoiceBox;
            it.choice->setAccessibleName(label);
            it.choice->setFixedWidth(controlWidth());
            QComboBox *c = it.choice;
            if (kind == "choice") {
                for (const auto &v : s["choices"].toArray()) {
                    const QJsonObject ch = v.toObject();
                    const QString value = ch["value"].toString(), named = names::choice(key, value);
                    // (a choice names.h does not know: the catalogue's own words for it)
                    c->addItem(named == value && !ch["means"].toString().isEmpty() ? QStringLiteral("%1 (%2)").arg(ch["means"].toString(), value) : named, value);
                    c->setItemData(c->count() - 1, ch["means"].toString(), Qt::ToolTipRole);
                }
                // (the list as wide as its longest line, whatever the box's width)
                c->view()->setTextElideMode(Qt::ElideNone);
                c->view()->setMinimumWidth(c->view()->sizeHintForColumn(0) + 28);
                connect(c, &QComboBox::activated, this, [this, key, c] {
                    if (c->currentData().toString() != setting(key)["value"].toString())
                        apply(key, c->currentData().toString());
                });
            } else {
                // a field for any value, with the usual ones to pick from
                c->setEditable(true);
                c->lineEdit()->setStyleSheet(QStringLiteral("QLineEdit { background: transparent; color: %1; border: 0; padding: 0 %2px; selection-background-color: %3; }").arg(l.text.name()).arg(l.px(8)).arg(l.accent.name()));
                c->setInsertPolicy(QComboBox::NoInsert);
                QStringList sizes;
                const int most = int(std::ceil(shell::HostMeters::hostRam()));
                for (int gb : {4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128})
                    if (most <= 0 || gb <= most)
                        sizes << tr("%1 GB").arg(gb);
                c->addItems(kind == "size" ? sizes
                                           : QStringList{"1280x720", "1280x800", "1440x900", "1600x900", "1920x1080", "1920x1200", "2560x1440", "3840x2160"});
                c->lineEdit()->setPlaceholderText(kind == "size" ? tr("6 GB, 8192 MB") : tr("1920x1080"));
                const auto chosen = [this, key, kind, c] {
                    const QString t = kept(kind, c->currentText());
                    if (!t.isEmpty() && t != setting(key)["value"].toString())
                        apply(key, t);
                };
                connect(c, &QComboBox::activated, this, chosen);
                connect(c->lineEdit(), &QLineEdit::editingFinished, this, chosen);
            }
            h->addWidget(it.choice);
        } else {
            // text, a list of forwarded ports, a folder or a file of this computer: a field (and Browse)
            const bool folder = kind == "folder", file = kind == "file";
            it.edit = new QLineEdit;
            it.edit->setProperty("shell", "find");
            it.edit->setAccessibleName(label);
            it.edit->setPlaceholderText(kind == "forwards" ? tr("tcp:2222:22") : folder ? tr("none") : file ? tr("Anthem's QEMU") : QString());
            QLineEdit *e = it.edit;
            connect(e, &QLineEdit::editingFinished, this, [this, key, e] {
                if (e->text().trimmed() != setting(key)["value"].toString())
                    apply(key, e->text().trimmed());
            });
            if (folder || file) {
                auto *both = new QWidget;
                both->setFixedWidth(controlWidth());
                auto *bl = new QHBoxLayout(both);
                bl->setContentsMargins(0, 0, 0, 0);
                bl->setSpacing(6);
                bl->addWidget(e, 1);
                auto *browse = new QPushButton(tr("Browse…"));
                browse->setProperty("shell", "plain");
                browse->setAccessibleName(tr("%1: browse").arg(label));
                connect(browse, &QPushButton::clicked, this, [this, key, e, folder, label] {
                    const QString from = e->text().isEmpty() ? QDir::homePath() : e->text();
                    const QString to = folder ? QFileDialog::getExistingDirectory(this, label, from) : QFileDialog::getOpenFileName(this, label, from);
                    if (!to.isEmpty() && to != setting(key)["value"].toString())
                        apply(key, to);
                });
                bl->addWidget(browse);
                h->addWidget(both);
            } else {
                e->setFixedWidth(controlWidth());
                h->addWidget(e);
            }
        }
        items.insert(key, it);
        return it.box;
    }

    // ---- what the rows say

    // back: the setting whose change was refused - its row shows the kept value again, whatever was typed there
    void refreshItems(const QString &back = QString())
    {
        const shell::Look l = shell::look();
        for (auto i = items.begin(); i != items.end(); ++i) {
            const QString key = i.key();
            const bool force = key == back;
            const Item &it = i.value();
            const QJsonObject s = setting(key);
            const QString value = s["value"].toString(), usual = s["default"].toString();
            it.toDefault->setVisible(!s["is_default"].toBool(true));
            // All there is to say of it, in its tip and behind "?": the whole help, what each choice means, and
            // what this value needs ("*": every value but the default) - whether that is met is not known here
            QStringList all{s["help"].toString()};
            for (const auto &v : s["choices"].toArray())
                all << QStringLiteral("%1: %2").arg(names::choice(key, v.toObject()["value"].toString()), v.toObject()["means"].toString());
            QStringList needs;
            for (const auto &v : s["needs"].toArray()) {
                const QJsonObject n = v.toObject();
                if (n["value"].toString() == value || (n["value"].toString() == "*" && value != usual))
                    needs << n["needs"].toString();
            }
            if (!needs.isEmpty())
                all << tr("Needs %1.").arg(needs.join(tr(", and ")));
            const QString tip = QStringLiteral("<qt>") + all.join('\n').toHtmlEscaped().replace('\n', QStringLiteral("<br>")) + QStringLiteral("</qt>");
            it.name->setToolTip(tip);
            it.help->setToolTip(tip);
            // what the library said of the last change: an error (in red), or a note
            QPair<QString, bool> note = said.value(key);
            if (key == "gpu" && note.first.isEmpty()) {
                if (value == "auto")
                    note.first = adapter.section('\n', 0, 0) + (adapter.section('\n', 1).isEmpty() ? QString() : tr(". %1").arg(adapter.section('\n', 1)));
                else if (value == "std")
                    note.first = tr("Ignores the Resolution and Displays settings: one display, with the modes of the standard VGA.");
                else if (value == "virtio-3d")
                    note.first = tr("Suspend is not available with 3D acceleration. The VM fails to power on if QEMU cannot start with 3D; Automatic falls back to 2D.");
            }
            if (it.note->text() != note.first || it.note->isHidden() == !note.first.isEmpty()) {
                QPalette p = it.note->palette();
                p.setColor(QPalette::WindowText, note.second ? l.badText : key == "gpu" && value == "auto" ? l.soft : l.waitText);
                it.note->setPalette(p);
                it.note->setText(note.first);
                it.note->setVisible(!note.first.isEmpty());
            }
            // its value in what it is set with (not under the hands of someone who is typing one)
            if (it.onOff) {
                it.onOff->setChecked(value == "on");
            } else if (it.spin) {
                if (force || !it.spin->hasFocus()) {
                    QSignalBlocker b(it.spin);
                    it.spin->setValue(value.toInt());
                }
            } else if (it.choice && !it.choice->isEditable()) {
                if (!it.choice->view()->isVisible())
                    it.choice->setCurrentIndex(it.choice->findData(value));
                it.choice->setToolTip(it.choice->currentText());
            } else if (it.choice) {
                if ((force || !(it.choice->hasFocus() && it.choice->lineEdit()->isModified())) && !it.choice->view()->isVisible() && it.choice->currentText() != shownAs(key, value)) {
                    QSignalBlocker b(it.choice);
                    it.choice->setCurrentText(shownAs(key, value));
                    it.choice->lineEdit()->setModified(false);
                }
            } else if (it.edit) {
                if ((force || !(it.edit->hasFocus() && it.edit->isModified())) && it.edit->text() != value) {
                    it.edit->setText(value);
                    it.edit->setCursorPosition(0);
                    it.edit->setToolTip(value);
                }
            }
        }
    }

    // ---- changing them

    // One setting written (anthem_set_settings_json): what the library answers is said at its row. `value` is
    // as it would be written after KEY= on the command line; "default" takes the setting back to its default.
    void apply(const QString &key, const QString &value)
    {
        applyAll(QJsonObject{{key, value}}, key);
    }
    // key: the row that says what the library answers; empty: the line over the rows says it
    void applyAll(const QJsonObject &what, const QString &key)
    {
        if (id.isEmpty())
            return;
        const QByteArray i = id.toUtf8(), j = QJsonDocument(what).toJson(QJsonDocument::Compact);
        const QString asked = id;
        async(this, [i, j] { return take(anthem_set_settings_json(i.constData(), j.constData())); }, [this, asked, key](const QJsonObject &r) {
            if (asked != id)
                return;
            if (r["ok"].toBool()) {
                const QString note = r["note"].toString();
                key.isEmpty() || note.isEmpty() ? (void)said.remove(key) : (void)said.insert(key, {note, false});
                if (onChanged)
                    onChanged();
            } else if (key.isEmpty()) {
                complain(this, r);
            } else {
                said.insert(key, {r["error"].toString(tr("Something went wrong.")), true});
            }
            refreshItems(r["ok"].toBool() ? QString() : key);
            fetch(true);
        });
    }

    QString id;
    QJsonArray data;                // anthem_settings_json's "settings": the catalogue with this machine's values
    QString adapter;                // names::adapter of its status, and names::adapterWhy in the lines after it
    QStringList shown;              // the catalogue the rows were made from
    QHash<QString, Item> items;
    QHash<QString, QPair<QString, bool>> said;      // by setting: what the library said of its last change, and whether it is an error
    QVBoxLayout *groups;
    QString page;                   // the one in front
    int madeFor = 0;                // the width the rows' controls were made for
    QVBoxLayout *tabsBox;
    QHash<QString, QPushButton *> buttons;
    QCheckBox *advanced;
    QScrollArea *scroll;
    QPushButton *restore;
    QLabel *lead, *wrong;
    QJsonObject diskInfo;           // anthem_disk_json's answer
    QString diskSaid;               // ... what it said last, and whether that is an error
    bool diskWrong = false;
    QLabel *diskNote = nullptr;
    QPointer<QSpinBox> diskSize;
    QPushButton *diskGo = nullptr;
    QTimer *timer;
    quint64 asks = 0;               // the answers asked for so far: only the last one counts
    settings::HostDevices *devices = nullptr;   // on the USB and PCI pages
    QPointer<settings::Identity> identity;
    bool asking = false, running = false;
};
