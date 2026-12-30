// The launcher's Details page for the marked machine: its display (live while it runs, else its
// picture), a red note when its kernel panicked, and boxes - what it has of the host's processors and
// memory, its devices, where it comes from, and while it runs how to reach it (adb, its sockets). A
// file by its name, the rest in its tip. All of it is read from the machine's status (anthem_status_json).
//
// The layout is scribbler's overview.h (same author, GPL-2.0-or-later); what the boxes say is new.
#pragma once
#include "shell.h"
#include "names.h"

// The machine's picture: what its display shows, put in here while there is one to show (setLive), else
// its own colours. A click opens its console.
class HeroPicture : public QWidget
{
public:
    std::function<void()> clicked;

    HeroPicture()
    {
        auto *v = new QVBoxLayout(this);
        v->setContentsMargins(1, 1, 1, 1);
        setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Preferred);
        setMinimumHeight(shell::look().px(150));
    }
    QSize sizeHint() const override { return QSize(400, shell::look().px(330)); }
    void setMachine(const QString &id)
    {
        art = shell::artOf(id);
        update();
    }
    // w: the display (this takes it), or none; the one before goes
    void setLive(QWidget *w)
    {
        delete live;
        live = w;
        if (w) {
            w->setAttribute(Qt::WA_TransparentForMouseEvents);
            layout()->addWidget(w);
        }
        setCursor(w ? Qt::PointingHandCursor : Qt::ArrowCursor);
        setToolTip(w ? tr("Open the console") : QString());
        update();
    }
    bool isLive() const { return live; }

protected:
    void paintEvent(QPaintEvent *) override
    {
        const shell::Look l = shell::look();
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        const QRectF r = QRectF(rect()).adjusted(0.5, 0.5, -0.5, -0.5);
        if (live)
            p.fillRect(rect(), Qt::black);
        else
            shell::paintArt(&p, r, art, 8);
        p.setPen(l.line);
        p.setBrush(Qt::NoBrush);
        p.drawRoundedRect(r, live ? 0 : 8, live ? 0 : 8);
    }
    void mousePressEvent(QMouseEvent *e) override
    {
        if (live && e->button() == Qt::LeftButton && clicked)
            clicked();
    }

private:
    int art = 0;
    QPointer<QWidget> live;
};

class OverviewPage : public QScrollArea
{
public:
    std::function<void(const QString &)> onLogs;        // the Logs tab, with that log in front ("serial" ...)
    HeroPicture *hero;
    std::function<void()> onTry3d, onOnly2d;

    OverviewPage()
    {
        const shell::Look l = shell::look();
        setWidgetResizable(true);
        setFrameShape(QFrame::NoFrame);
        setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        auto *page = new QWidget;
        page->setStyleSheet(shell::sheet(l));
        auto *v = new QVBoxLayout(page);
        v->setContentsMargins(l.px(28), l.px(20), l.px(28), l.px(20));
        v->setSpacing(l.px(14));

        // the kernel panicked: its first line, and when
        panic = new QFrame;
        panic->setObjectName(QStringLiteral("shellBad"));
        auto *nl = new QHBoxLayout(panic);
        nl->setContentsMargins(16, 12, 16, 12);
        nl->setSpacing(12);
        auto *nv = new QVBoxLayout;
        nv->setSpacing(4);
        panicTitle = words(QString(), l.badText, QFont::DemiBold);
        panicLine = words(QString(), l.badMore);
        panicLine->setFont(QFontDatabase::systemFont(QFontDatabase::FixedFont));
        panicMore = words(QString(), l.badMore);
        nv->addWidget(panicTitle);
        nv->addWidget(panicLine);
        nv->addWidget(panicMore);
        nl->addLayout(nv, 1);
        auto *console = new QPushButton(tr("Serial log"));
        console->setProperty("shell", "bad");
        console->setCursor(Qt::PointingHandCursor);
        connect(console, &QPushButton::clicked, this, [this] { if (onLogs) onLogs(QStringLiteral("serial")); });
        nl->addWidget(console, 0, Qt::AlignVCenter);
        panic->hide();
        v->addWidget(panic);

        // gpu=auto fell back to 2D: what QEMU said, and 3D tried again
        flat = new QFrame;
        flat->setObjectName(QStringLiteral("shellCard"));
        auto *fl = new QHBoxLayout(flat);
        fl->setContentsMargins(16, 12, 16, 12);
        fl->setSpacing(12);
        auto *fv = new QVBoxLayout;
        fv->setSpacing(4);
        fv->addWidget(flatTitle = words(QString(), l.waitText, QFont::DemiBold));
        fv->addWidget(flatLine = words(QString(), l.soft));
        fv->addWidget(flatMore = words(QString(), l.soft));
        flatLine->setFont(QFontDatabase::systemFont(QFontDatabase::FixedFont));
        flatLine->setTextInteractionFlags(Qt::TextSelectableByMouse);
        fl->addLayout(fv, 1);
        const auto add = [this, fl](const QString &text, std::function<void()> OverviewPage::*what) {
            auto *b = new QPushButton(text);
            b->setProperty("shell", "plain");
            b->setCursor(Qt::PointingHandCursor);
            connect(b, &QPushButton::clicked, this, [this, what] { if (this->*what) (this->*what)(); });
            fl->addWidget(b, 0, Qt::AlignVCenter);
            return b;
        };
        only2d = add(tr("Use 2D only"), &OverviewPage::onOnly2d);
        only2d->setToolTip(tr("Set the graphics adapter to virtio-gpu, 2D: 3D acceleration is not tried at power-on"));
        try3d = add(tr("Try 3D again"), &OverviewPage::onTry3d);
        try3d->setToolTip(tr("Power on with 3D acceleration; falls back to virtio-gpu 2D if QEMU fails to start"));
        flat->hide();
        v->addWidget(flat);

        hero = new HeroPicture;
        v->addWidget(hero, 1);
        note = words(QString(), l.soft);
        v->addWidget(note);

        grid = new QGridLayout;
        grid->setSpacing(l.px(14));
        v->addLayout(grid);

        // System: what it has of the host's
        QVBoxLayout *c = card(tr("System"));
        cpus = amount(c, tr("vCPUs"), &cpuBar);
        c->addSpacing(l.px(4));
        ram = amount(c, tr("RAM"), &ramBar);
        c->addSpacing(l.px(4));
        system = new QVBoxLayout;
        system->setSpacing(l.px(8));
        c->addLayout(system);
        c->addStretch(1);

        c = card(tr("Devices"));
        disk = amount(c, tr("Virtual disk"), &diskBar);
        c->addSpacing(l.px(4));
        devices = new QVBoxLayout;
        devices->setSpacing(l.px(8));
        c->addLayout(devices);
        c->addStretch(1);

        c = card(tr("General"));
        what = new QVBoxLayout;
        what->setSpacing(l.px(8));
        c->addLayout(what);
        c->addStretch(1);

        // Reach it: while it runs
        c = card(tr("Connections"));
        connections = cards.last();
        reach = new QVBoxLayout;
        reach->setSpacing(l.px(8));
        c->addLayout(reach);
        adbNote = words(tr("The adb service has no authentication. It is bound to 127.0.0.1."), l.waitText);
        c->addWidget(adbNote);
        c->addStretch(1);
        connections->hide();

        setWidget(page);
        place();
    }

    // status: anthem_status_json's answer (empty: not read yet); st: shell::describe's words for it
    void show(const QJsonObject &s, const shell::State &st)
    {
        const QJsonObject set = s["settings"].toObject(), run = s["run"].toObject();
        hero->setMachine(s["id"].toString());

        // the panic: while its run lives
        const QJsonObject p = run["panic"].toObject();
        panic->setVisible(st.on && !p.isEmpty());
        if (!p.isEmpty()) {
            const QString at = p["at"].toDouble() > 0 ? QDateTime::fromSecsSinceEpoch(qint64(p["at"].toDouble())).toString(QStringLiteral("HH:mm:ss")) : QString();
            panicTitle->setText(at.isEmpty() ? tr("Guest kernel panic") : tr("Guest kernel panic at %1").arg(at));
            panicLine->setText(p["line"].toString());
            panicMore->setText(s["state"].toString() == "panicked" ? tr("The VM is paused.") : QString());
            panicMore->setVisible(!panicMore->text().isEmpty());
        }
        const QJsonObject failed = s["graphics"].toObject()["failed"].toObject();
        flat->setVisible(!failed.isEmpty() && s["graphics"].toObject()["card"].toString() != (st.on ? "virtio-3d" : ""));
        if (!failed.isEmpty()) {
            flatTitle->setText(st.on ? tr("3D acceleration failed to start, running with virtio-gpu 2D") : tr("3D acceleration failed at the last power-on, virtio-gpu 2D was used"));
            flatLine->setText(failed["why"].toString());
            flatMore->setText(st.on ? tr("3D acceleration is tried again at the next power-on.") : QString());
            flatMore->setVisible(st.on);
            try3d->setVisible(!st.on);
            try3d->setEnabled(st.kind != shell::State::Wait);
        }
        note->setText(st.more);
        note->setVisible(!st.more.isEmpty());

        // of the host's: threads, RAM
        const int mine = set["cpus"].toString().toInt(), all = QThread::idealThreadCount();
        cpus->setText(set.isEmpty() ? QString() : tr("%1 of %2").arg(mine).arg(all));
        cpuBar->set(all > 0 ? double(mine) / all : 0);
        const double gb = shell::gigabytes(set["memory"].toString()), host = shell::HostMeters::hostRam();
        ram->setText(set.isEmpty() ? QString() : host > 0 ? tr("%1 of %2 GB").arg(QLocale().toString(gb, 'f', std::abs(gb - std::round(gb)) < 0.05 ? 0 : 1)).arg(qRound(host)) : shell::gbWords(gb));
        ramBar->set(host > 0 ? gb / host : 0);
        QList<QStringList> rows;
        if (!set.isEmpty()) {
            rows << QStringList{tr("CPU model"), set["cpu"].toString().section(',', 0, 0), QString(), set["cpu"].toString()};
            rows << QStringList{tr("Input"), names::choice("input", set["input"].toString())};
            if (s["laptop"].isObject())
                rows << QStringList{tr("Profile"), tr("Laptop (ACPI)")};
        }
        fill(system, systemRows, rows);

        // its devices
        const QJsonObject d = s["disk"].toObject();
        const double used = d["bytes"].toDouble(), whole = d["virtual_bytes"].toDouble();
        disk->setText(s.isEmpty() ? QString() : whole > 0 ? tr("%1 of %2 GB").arg(QLocale().toString(used / 1073741824.0, 'f', used < 10737418240.0 ? 1 : 0)).arg(qRound(whole / 1073741824.0)) : used > 0 ? shell::human(used) : QString());
        disk->setToolTip(whole > 0 ? tr("Allocated on the host of the virtual size") : QString());
        diskBar->set(whole > 0 ? used / whole : 0);
        rows.clear();
        if (!set.isEmpty()) {
            const auto named = [&set](const char *key) { return names::choice(QLatin1String(key), set[QLatin1String(key)].toString()); };
            rows << QStringList{tr("Controller"), named("disk_bus") + (set["disk_writes"].toString() == "discard" ? tr(", non-persistent") : QString())};
            const int n = set["displays"].toString().toInt();
            rows << QStringList{tr("Display"), names::adapter(s) + (n > 1 ? tr(", %1 displays").arg(n) : QString())};
            const bool net = set["network"].toString() != "none", wifi = set["wifi"].toString() != "off" && !set["wifi"].toString().isEmpty();
            rows << QStringList{tr("Network"), net ? tr("%1, %2").arg(named("network"), named("nic")) : named("network")};
            if (wifi)
                rows << QStringList{tr("Wi-Fi"), named("wifi")};
            rows << QStringList{tr("Audio"), named("sound")};
            if (!set["share"].toString().isEmpty())
                rows << QStringList{tr("Shared folder"), set["share"].toString(), QStringLiteral("path")};
        }
        fill(devices, deviceRows, rows);

        // Where it comes from: a file by its name, where it is in its tip
        rows.clear();
        if (!s.isEmpty()) {
            const QJsonObject k = s["stick"].toObject();
            const QString from = d["from"].toString(), base = d["base"].toString(), file = d["file"].toString();
            const QString last = shell::whenShort(s["started"].toDouble());
            rows << QStringList{tr("Last power-on"), last.isEmpty() ? tr("Never") : last};
            rows << QStringList{tr("Created"), shell::whenShort(s["created"].toDouble())};
            rows << QStringList{tr("Disk image"), from == "overlay" ? tr("Overlay on %1").arg(QFileInfo(base).fileName()) : from == "link" ? tr("Linked: %1").arg(QFileInfo(base).fileName()) : QFileInfo(file).fileName(),
                                QString(), base.isEmpty() ? file : tr("%1\non %2").arg(file, base)};
            if (!k["file"].toString().isEmpty())
                rows << QStringList{tr("Boot image"), QFileInfo(k["file"].toString()).fileName(), QString(), k["file"].toString()};
            // (the boot image is of another build of macOS than the disk)
            const QJsonObject mac = s["macos"].toObject();
            if (mac["match"].isBool() && !mac["match"].toBool())
                rows << QStringList{tr("Boot image OS"), tr("%1, differs from the disk").arg(mac["stick_label"].toString()), QStringLiteral("wrap")};
            rows << QStringList{tr("Folder"), s["folder"].toString(), QStringLiteral("path")};
        }
        fill(what, whatRows, rows);

        // Reach it: adb and the run's sockets - while it runs
        rows.clear();
        const QJsonObject adb = s["adb"].toObject(), socks = s["sockets"].toObject();
        const bool hasAdb = st.on && !adb.isEmpty() && adb["port"].toInt() > 0;
        if (hasAdb) {
            rows << QStringList{tr("adb"), adb["connect"].toString(), QStringLiteral("copy")};
            // (the link to the guest's adb service, where the library says how it stands: "up: connected")
            const QJsonObject link = adb["link"].toObject();
            if (!link["line"].toString().isEmpty())
                rows << QStringList{tr("adb link"), link["phase"].toString().isEmpty() ? link["line"].toString()
                                                    : QStringLiteral("%1: %2").arg(link["line"].toString(), link["phase"].toString()), QStringLiteral("wrap")};
        }
        if (st.on) {
            for (const auto &[key, name] : {std::pair<const char *, QString>{"qmp", tr("QMP")}, {"vnc", tr("VNC")}, {"serial", tr("Serial console")}, {"gdb", tr("GDB stub")}})
                if (!socks[QLatin1String(key)].toString().isEmpty())
                    rows << QStringList{name, socks[QLatin1String(key)].toString(), QStringLiteral("copy")};
            if (s["vsock_cid"].isDouble())
                rows << QStringList{tr("vsock CID"), QString::number(s["vsock_cid"].toInt()), QStringLiteral("copy")};
            const QJsonObject lg = s["logs"].toObject();
            for (const auto &[key, name] : {std::pair<const char *, QString>{"serial", tr("Serial log")}, {"qemu", tr("QEMU log")}})
                if (!lg[QLatin1String(key)].toString().isEmpty())
                    rows << QStringList{name, lg[QLatin1String(key)].toString(), QStringLiteral("copy")};
        }
        fill(reach, reachRows, rows);
        adbNote->setVisible(hasAdb);
        if (connections->isHidden() == !rows.isEmpty()) {
            connections->setVisible(!rows.isEmpty());
            columns = 0;
            place();
        }
    }

protected:
    void resizeEvent(QResizeEvent *e) override
    {
        QScrollArea::resizeEvent(e);
        place();
    }

private:
    QLabel *words(const QString &text, const QColor &color, int weight = QFont::Normal, double scale = 1)
    {
        auto *w = new QLabel(text);
        w->setWordWrap(true);
        w->setTextFormat(Qt::PlainText);
        w->setTextInteractionFlags(Qt::TextSelectableByMouse);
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

    // "RAM   12 of 32 GB" over a bar; the label its value is said in
    QLabel *amount(QVBoxLayout *to, const QString &name, shell::Meter **bar)
    {
        auto *h = new QHBoxLayout;
        h->addWidget(new QLabel(name));
        h->addStretch(1);
        QLabel *value = words(QString(), shell::look().text);
        value->setWordWrap(false);
        h->addWidget(value);
        to->addLayout(h);
        to->addWidget(*bar = new shell::Meter);
        return value;
    }

    QVBoxLayout *card(const QString &title)
    {
        const shell::Look l = shell::look();
        auto *f = new QFrame;
        f->setObjectName(QStringLiteral("shellCard"));
        auto *v = new QVBoxLayout(f);
        v->setContentsMargins(l.px(18), l.px(16), l.px(18), l.px(16));
        v->setSpacing(l.px(8));
        QLabel *t = words(title, l.text, QFont::DemiBold);
        v->addWidget(t);
        cards << f;
        return v;
    }

    // the boxes side by side as the width allows: three in a row, two, or one; the connections, with their
    // long lines, take a row of their own
    void place()
    {
        const shell::Look l = shell::look();
        const int w = viewport()->width() - 2 * l.px(28), one = l.px(270);
        const int cols = w >= 3 * one + 2 * l.px(14) ? 3 : w >= 2 * one + l.px(14) ? 2 : 1;
        if (cols == columns)
            return;
        columns = cols;
        for (QFrame *c : std::as_const(cards))
            grid->removeWidget(c);
        for (int i = 0; i < 3; i++)
            grid->setColumnStretch(i, i < cols ? 1 : 0);
        int at = 0;
        for (QFrame *c : std::as_const(cards)) {
            const bool wide = c == connections || (cols == 2 && at == 2);
            grid->addWidget(c, at / cols, wide ? 0 : at % cols, 1, wide ? cols : 1);
            at = wide ? (at / cols + 1) * cols : at + 1;
        }
    }

    static void clear(QLayout *l)
    {
        while (QLayoutItem *it = l->takeAt(0)) {
            if (it->widget()) {
                it->widget()->hide();       // (at once: a menu that is open holds the deleting up)
                it->widget()->deleteLater();
            }
            if (it->layout())
                clear(it->layout());
            delete it;
        }
    }

    // rows of "what   value"; r[2] says how the value is shown: "path" (cut in its middle where it does not
    // fit), "wrap" (as many lines as it takes), "copy" (in fixed-width letters, with a Copy button), else one
    // line; r[3]: its tip (where a file is, said by its name). Made again only when they changed.
    void fill(QVBoxLayout *to, QList<QStringList> &had, const QList<QStringList> &rows)
    {
        if (rows == had)
            return;
        had = rows;
        clear(to);
        const shell::Look l = shell::look();
        // the names in a column as wide as the longest of them (not under a width that keeps the boxes' columns alike)
        int column = qRound(l.base * 4.5);
        for (const QStringList &r : rows)
            column = qMax(column, fontMetrics().horizontalAdvance(r[0]) + 6);
        for (const QStringList &r : rows) {
            const QString how = r.value(2);
            auto *h = new QHBoxLayout;
            h->setSpacing(12);
            auto *k = new shell::OneLine(r[0]);
            k->setColor(l.soft);
            k->setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Fixed);
            k->setFixedWidth(column);
            h->addWidget(k, 0, how == "wrap" ? Qt::AlignTop : Qt::AlignVCenter);      // (beside the first of several lines)
            if (how == "wrap") {
                h->addWidget(words(r[1], l.text), 1);
            } else {
                auto *v = new shell::OneLine(r[1]);
                // (a path is cut in its middle: both of its ends say something)
                if (how == "path" || r[1].startsWith('/'))
                    v->setElide(Qt::ElideMiddle);
                if (how == "copy")
                    v->setFont(QFontDatabase::systemFont(QFontDatabase::FixedFont));
                if (!r.value(3).isEmpty()) {
                    v->setFixed(true);
                    v->setToolTip(r.value(3));
                }
                h->addWidget(v, 1);
            }
            if (how == "copy") {
                auto *b = new QPushButton(tr("Copy"));
                b->setProperty("shell", "small");
                b->setAccessibleName(tr("Copy %1").arg(r[0]));
                const QString text = r[1];
                connect(b, &QPushButton::clicked, b, [b, text] {
                    QGuiApplication::clipboard()->setText(text);
                    b->setText(tr("Copied"));
                    QTimer::singleShot(1500, b, [b] { b->setText(tr("Copy")); });
                });
                h->addWidget(b);
            }
            to->addLayout(h);
        }
    }

    QFrame *panic, *flat, *connections;
    QLabel *flatTitle, *flatLine, *flatMore;
    QPushButton *only2d, *try3d;
    QLabel *panicTitle, *panicLine, *panicMore, *note, *adbNote, *cpus, *ram, *disk;
    shell::Meter *cpuBar, *ramBar, *diskBar;
    QGridLayout *grid;
    QVBoxLayout *system, *devices, *what, *reach;
    QList<QFrame *> cards;
    QList<QStringList> systemRows, deviceRows, whatRows, reachRows;
    int columns = 0;
};
