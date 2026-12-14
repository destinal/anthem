// The launcher's Overview page for the marked machine: a red note when its kernel panicked, and
// boxes - what it is doing now, what it is, its disk and stick, and while it runs how to reach it
// (adb, its sockets) and where its logs are. All of it is read from the machine's status
// (anthem_status_json).
//
// The layout is scribbler's overview.h (same author, GPL-2.0-or-later); what the boxes say is new.
#pragma once
#include "shell.h"

class OverviewPage : public QScrollArea
{
public:
    std::function<void(const QString &)> onLogs;        // the Logs tab, with that log in front ("serial" ...)

    OverviewPage()
    {
        const shell::Look l = shell::look();
        setWidgetResizable(true);
        setFrameShape(QFrame::NoFrame);
        setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        auto *page = new QWidget;
        page->setStyleSheet(shell::sheet(l));
        auto *v = new QVBoxLayout(page);
        v->setContentsMargins(28, 22, 28, 22);
        v->setSpacing(18);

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
        auto *console = new QPushButton(tr("Kernel console"));
        console->setProperty("shell", "bad");
        console->setCursor(Qt::PointingHandCursor);
        console->setToolTip(tr("The kernel's console in the Logs tab: the panic's whole text"));
        connect(console, &QPushButton::clicked, this, [this] { if (onLogs) onLogs(QStringLiteral("serial")); });
        nl->addWidget(console, 0, Qt::AlignVCenter);
        panic->hide();
        v->addWidget(panic);

        grid = new QGridLayout;
        grid->setSpacing(16);
        v->addLayout(grid);
        v->addStretch(1);

        // Now
        QVBoxLayout *c = card(tr("Now"));
        now = words(QString(), l.text, QFont::DemiBold, 1.45);
        c->addWidget(now);
        nowMore = words(QString(), l.soft);
        c->addWidget(nowMore);
        c->addStretch(1);

        // What it is
        c = card(tr("About"));
        what = new QVBoxLayout;
        what->setSpacing(8);
        c->addLayout(what);
        c->addStretch(1);

        // What it starts from
        c = card(tr("Disk and stick"));
        disk = new QVBoxLayout;
        disk->setSpacing(8);
        c->addLayout(disk);
        c->addStretch(1);

        // Reach it
        c = card(tr("Connect"));
        reach = new QVBoxLayout;
        reach->setSpacing(8);
        c->addLayout(reach);
        adbNote = words(tr("adb has no authentication: whoever reaches that port is root in the guest. It listens on 127.0.0.1 only."), l.waitText);
        c->addWidget(adbNote);
        reachNote = words(QString(), l.softer);
        c->addWidget(reachNote);
        c->addStretch(1);

        // Its logs
        c = card(tr("Logs"));
        logs = new QVBoxLayout;
        logs->setSpacing(8);
        c->addLayout(logs);
        logsNote = words(QString(), l.softer);
        c->addWidget(logsNote);
        c->addStretch(1);
        c->addWidget(link(tr("Read them"), [this] { if (onLogs) onLogs(QString()); }), 0, Qt::AlignLeft);

        setWidget(page);
        place();
    }

    // status: anthem_status_json's answer (empty: not read yet); st: shell::describe's words for it
    void show(const QJsonObject &s, const shell::State &st)
    {
        const QJsonObject set = s["settings"].toObject(), run = s["run"].toObject();

        // the panic: while its run lives
        const QJsonObject p = run["panic"].toObject();
        panic->setVisible(st.on && !p.isEmpty());
        if (!p.isEmpty()) {
            const QString at = p["at"].toDouble() > 0 ? QDateTime::fromSecsSinceEpoch(qint64(p["at"].toDouble())).toString(QStringLiteral("HH:mm:ss")) : QString();
            panicTitle->setText(at.isEmpty() ? tr("The kernel panicked") : tr("The kernel panicked at %1").arg(at));
            panicLine->setText(p["line"].toString());
            const QString then = set["on_panic"].toString();
            panicMore->setText(s["state"].toString() == "panicked" ? tr("The guest is held still for a look at it. Resume lets it go on; Stop switches the machine off.")
                               : then == "none" ? tr("The guest goes on (the setting \"After a kernel panic\"): the kernel's own debugger may be waiting.") : QString());
            panicMore->setVisible(!panicMore->text().isEmpty());
        }

        now->setText(s.isEmpty() ? QString() : st.now);
        nowMore->setText(st.more);
        nowMore->setVisible(!st.more.isEmpty());

        // What it is
        QList<QStringList> rows;
        if (!s.isEmpty()) {
            const QString kind = s["kind"].toString();
            rows << QStringList{tr("Starts into"), kind == "desktop" ? tr("the macOS desktop") : kind == "headless" ? tr("no desktop (headless)") : kind.isEmpty() ? tr("not known") : kind};
            rows << QStringList{tr("Processors"), set["cpus"].toString()};
            rows << QStringList{tr("Memory"), set["memory"].toString()};
            rows << QStringList{tr("Created"), shell::whenShort(s["created"].toDouble())};
            const QString last = shell::whenShort(s["started"].toDouble());
            rows << QStringList{tr("Last started"), last.isEmpty() ? tr("never") : last};
            rows << QStringList{tr("Folder"), s["folder"].toString(), QStringLiteral("path")};
        }
        fill(what, whatRows, rows);

        // Its disk and its stick
        rows.clear();
        if (!s.isEmpty()) {
            const QJsonObject d = s["disk"].toObject(), k = s["stick"].toObject();
            const QString from = d["from"].toString(), base = d["base"].toString();
            rows << QStringList{tr("Disk"), d["file"].toString(), QStringLiteral("path")};
            if (d["bytes"].isDouble())
                rows << QStringList{tr("Its size"), tr("%1 on this computer").arg(shell::human(d["bytes"].toDouble()))};
            if (!from.isEmpty())
                rows << QStringList{tr("Made as"), from == "overlay" ? tr("an overlay: it keeps only what differs from its base image, which is never written to")
                                                   : from == "copy" ? tr("a copy of its own")
                                                   : from == "link" ? tr("a link: the image itself, in its place, written to") : from, QStringLiteral("wrap")};
            if (!base.isEmpty())
                rows << QStringList{from == "copy" ? tr("Copied from") : tr("Base image"), base, QStringLiteral("path")};
            if (set["disk_writes"].toString() == "discard")
                rows << QStringList{tr("Writes"), tr("thrown away when the machine is switched off (the setting \"What the guest writes\")"), QStringLiteral("wrap")};
            rows << QStringList{tr("Stick"), k["file"].toString(), QStringLiteral("path")};
            if (k["bytes"].isDouble())
                rows << QStringList{tr("Its size"), shell::human(k["bytes"].toDouble())};
        }
        fill(disk, diskRows, rows);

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
            for (const auto &[key, name] : {std::pair<const char *, QString>{"qmp", tr("QEMU (QMP)")}, {"vnc", tr("Display (VNC)")},
                                            {"serial", tr("Kernel console")}, {"gdb", tr("Debugger (gdb)")}})
                if (!socks[QLatin1String(key)].toString().isEmpty())
                    rows << QStringList{name, socks[QLatin1String(key)].toString(), QStringLiteral("copy")};
            if (s["vsock_cid"].isDouble())
                rows << QStringList{tr("vsock CID"), QString::number(s["vsock_cid"].toInt()), QStringLiteral("copy")};
        }
        fill(reach, reachRows, rows);
        adbNote->setVisible(hasAdb);
        reachNote->setText(s.isEmpty() ? QString() : !st.on ? tr("Available once the machine is running.") : rows.isEmpty() ? tr("Nothing to connect to.") : QString());
        reachNote->setVisible(!reachNote->text().isEmpty());

        // Its logs: where the files are - while it runs
        rows.clear();
        const QJsonObject lg = s["logs"].toObject();
        for (const auto &[key, name] : {std::pair<const char *, QString>{"serial", tr("Kernel console")}, {"qemu", tr("QEMU")}, {"launch", tr("Last start")}})
            if (!lg[QLatin1String(key)].toString().isEmpty())
                rows << QStringList{name, lg[QLatin1String(key)].toString(), QStringLiteral("copy")};
        fill(logs, logRows, rows);
        logsNote->setText(s.isEmpty() || !rows.isEmpty() ? QString() : tr("The files' places are shown here while the machine runs."));
        logsNote->setVisible(!logsNote->text().isEmpty());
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

    QPushButton *link(const QString &text, std::function<void()> go)
    {
        auto *b = new QPushButton(text);
        b->setProperty("shell", "link");
        b->setCursor(Qt::PointingHandCursor);
        connect(b, &QPushButton::clicked, this, go);
        return b;
    }

    QVBoxLayout *card(const QString &title)
    {
        const shell::Look l = shell::look();
        auto *f = new QFrame;
        f->setObjectName(QStringLiteral("shellCard"));
        auto *v = new QVBoxLayout(f);
        v->setContentsMargins(18, 16, 18, 16);
        v->setSpacing(10);
        QLabel *t = words(title, l.softer, QFont::Medium);
        QFont tf = t->font();
        tf.setPixelSize(l.small());
        t->setFont(tf);
        v->addWidget(t);
        cards << f;
        return v;
    }

    // the boxes side by side as the width allows: two in a row, or one
    void place()
    {
        const int w = viewport()->width() - 56;
        const int cols = w >= 2 * 360 + 16 ? 2 : 1;
        if (cols == columns)
            return;
        columns = cols;
        for (QFrame *c : std::as_const(cards))
            grid->removeWidget(c);
        for (int i = 0; i < 2; i++)
            grid->setColumnStretch(i, i < cols ? 1 : 0);
        for (int i = 0; i < cards.size(); i++)
            grid->addWidget(cards[i], i / cols, i % cols);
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
    // line. Made again only when they changed.
    void fill(QVBoxLayout *to, QList<QStringList> &had, const QList<QStringList> &rows)
    {
        if (rows == had)
            return;
        had = rows;
        clear(to);
        const shell::Look l = shell::look();
        // the names in a column as wide as the longest of them (not under a width that keeps the boxes' columns alike)
        int names = qRound(l.base * 6.0);
        for (const QStringList &r : rows)
            names = qMax(names, fontMetrics().horizontalAdvance(r[0]) + 6);
        for (const QStringList &r : rows) {
            const QString how = r.value(2);
            auto *h = new QHBoxLayout;
            h->setSpacing(12);
            auto *k = new shell::OneLine(r[0]);
            k->setColor(l.soft);
            k->setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Fixed);
            k->setFixedWidth(names);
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

    QFrame *panic;
    QLabel *panicTitle, *panicLine, *panicMore, *now, *nowMore, *adbNote, *reachNote, *logsNote;
    QGridLayout *grid;
    QVBoxLayout *what, *disk, *reach, *logs;
    QList<QFrame *> cards;
    QList<QStringList> whatRows, diskRows, reachRows, logRows;
    int columns = 0;
};
