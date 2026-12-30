// The parts of a machine's console window around its screen (machinewindow.h puts them together): the header
// (name, state, the layouts, Tools, Settings, Full screen, Power), the title bar of a pane with Pop out and
// Dock, and the panes that are not terminals: Network, Kernel debugger, Graphics.
#pragma once
#include "names.h"
#include "shell.h"
#include "widgets.h"

namespace console {

// ---------------------------------------------------------------------------------------------
// A pane's title bar. Docked: the title, Pop out, close. As a window of its own the pane has the desktop's
// title bar, and here is only the way back. (Presses go on to the dock widget: it is dragged by this bar.)
class PaneTitle : public QWidget
{
public:
    explicit PaneTitle(QDockWidget *d, std::function<void(bool)> pop) : dock(d)
    {
        const shell::Look l = shell::look();
        setObjectName(QStringLiteral("paneTitle"));
        setStyleSheet(shell::sheet(l));
        auto *h = new QHBoxLayout(this);
        h->setContentsMargins(l.px(16), l.px(5), l.px(8), l.px(5));
        h->setSpacing(l.px(4));
        title = new shell::OneLine(d->windowTitle());
        QFont f = font();
        f.setWeight(QFont::DemiBold);
        title->setFont(f);
        h->addWidget(title, 1);
        out = new QPushButton;
        out->setProperty("shell", "bar");
        out->setCursor(Qt::PointingHandCursor);
        connect(out, &QPushButton::clicked, d, [this, pop] { pop(!dock->isFloating()); });
        h->addWidget(out);
        shut = new QPushButton;
        shut->setProperty("shell", "bar");
        shut->setIcon(shell::glyph("close"));
        shut->setCursor(Qt::PointingHandCursor);
        shut->setToolTip(tr("Close"));
        shut->setAccessibleName(tr("Close %1").arg(d->windowTitle()));
        connect(shut, &QPushButton::clicked, d, [d] { d->toggleViewAction()->trigger(); });
        h->addWidget(shut);
        follow();
    }
    void follow()
    {
        const bool window = dock->isFloating();
        out->setText(window ? tr("Dock") : tr("Pop out"));
        out->setToolTip(window ? tr("Put the pane back into the console window") : tr("Show the pane in a window of its own"));
        out->setAccessibleName((window ? tr("Dock %1") : tr("Pop out %1")).arg(dock->windowTitle()));
        title->setVisible(true);
        shut->setVisible(!window);
    }
    QSize minimumSizeHint() const override { return QSize(shell::look().px(160), layout()->minimumSize().height()); }

protected:
    void paintEvent(QPaintEvent *) override
    {
        const shell::Look l = shell::look();
        QPainter p(this);
        p.fillRect(rect(), l.side);
        p.fillRect(0, height() - 1, width(), 1, l.line);
    }

private:
    QDockWidget *dock;
    shell::OneLine *title;
    QPushButton *out, *shut;
};

// ---------------------------------------------------------------------------------------------
// The window's header. What does not fit goes into a menu, the layouts first; then the buttons lose their words.
class Header : public QWidget
{
public:
    std::function<void(const QString &)> onLayout;      // a layout's chip was pressed

    // layouts: key and name, in their order; more: the menu with all of them (also the saved ones)
    Header(const QList<QPair<QString, QString>> &layouts, QMenu *more, QMenu *tools, QMenu *powerMenu, QAction *start, QAction *settings, QAction *full, QWidget *displays)
        : start(start)
    {
        const shell::Look l = shell::look();
        setStyleSheet(shell::sheet(l));
        auto *h = new QHBoxLayout(this);
        h->setSizeConstraint(QLayout::SetNoConstraint);
        h->setContentsMargins(l.px(18), l.px(10), l.px(14), l.px(11));
        h->setSpacing(l.px(8));
        name = new QLabel;
        name->setTextFormat(Qt::PlainText);
        QFont f = font();
        f.setPixelSize(l.px(20));
        f.setWeight(QFont::DemiBold);
        name->setFont(f);
        name->setStyleSheet(QStringLiteral("font-size: %1px; font-weight: 700;").arg(l.px(20)));    // (the style's font for toolbars would win)
        name->setSizePolicy(QSizePolicy::Maximum, QSizePolicy::Preferred);
        h->addWidget(name);
        pill = new QLabel;
        pill->setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Fixed);
        h->addWidget(pill);
        // the layouts, one click each
        chips = new QWidget;
        auto *c = new QHBoxLayout(chips);
        c->setContentsMargins(l.px(8), 0, 0, 0);
        c->setSpacing(l.px(6));
        auto *word = new QLabel(tr("Layout"));
        QPalette wp = word->palette();
        wp.setColor(QPalette::WindowText, l.soft);
        word->setPalette(wp);
        c->addWidget(word);
        for (const auto &[key, label] : layouts) {
            auto *b = new QPushButton(label);
            b->setProperty("shell", "chip");
            b->setCheckable(true);
            b->setFocusPolicy(Qt::TabFocus);     // (a click leaves the keyboard where it is: with the guest)
            b->setCursor(Qt::PointingHandCursor);
            connect(b, &QPushButton::clicked, this, [this, key = key] {
                setLayout(shown, shownName);        // (what is pressed is the window's to say)
                if (onLayout)
                    onLayout(key);
            });
            c->addWidget(b);
            byKey.insert(key, b);
        }
        h->addWidget(chips);
        all = tool(nullptr, tr("Layout"), tr("Window layout"));
        all->setMenu(more);
        h->addWidget(all);
        h->addStretch(1);
        h->addWidget(displays);
        toolsB = tool("panes", tr("Tools"), tr("Tool panes, view and screenshot"));
        toolsB->setMenu(tools);
        h->addWidget(toolsB);
        h->addWidget(iconOnly("sliders", settings));
        h->addWidget(iconOnly("full", full));
        startB = new QPushButton;
        startB->setProperty("shell", "main");
        startB->setIcon(shell::glyph("play", Qt::white, l.px(20)));
        startB->setIconSize(QSize(l.px(20), l.px(20)));
        startB->setCursor(Qt::PointingHandCursor);
        connect(startB, &QPushButton::clicked, start, &QAction::trigger);
        h->addWidget(startB);
        powerB = tool("power", tr("Power"), tr("Power"));
        powerB->setMenu(powerMenu);
        h->addWidget(powerB);
    }

    void show(const QString &machine, const shell::State &st, bool hasPower)
    {
        const shell::Look l = shell::look();
        name->setText(machine);
        const QString css = QStringLiteral("background: %1; color: %2; border-radius: %3px; padding: %4px %5px; font-size: %6px; font-weight: 600;")
                                .arg(shell::pillBack(l, st.kind).name(), shell::pillText(l, st.kind).name()).arg(l.px(10)).arg(l.px(3)).arg(l.px(12)).arg(l.px(13));
        if (css != pill->styleSheet())
            pill->setStyleSheet(css);
        pill->setText(st.pill);
        pill->setVisible(!st.pill.isEmpty());
        startB->setText(QString(start->text()).remove('&'));
        startB->setToolTip(start->toolTip());
        startB->setEnabled(start->isEnabled());
        startB->setVisible(start->isVisible());
        powerB->setVisible(hasPower);
        fit();
    }
    // Where the keyboard starts: at the button that powers the machine on, while it is off
    void focusStart() { startB->setFocus(Qt::OtherFocusReason); }

    // the layout in use; one that has no chip (the machine's own, a saved one) is named on the menu's button
    void setLayout(const QString &key, const QString &label)
    {
        shown = key;
        shownName = label;
        for (auto i = byKey.begin(); i != byKey.end(); ++i)
            i.value()->setChecked(i.key() == key);
        fit();
    }
    // a layout this machine has nothing for: there, but not to be chosen, and why
    void allow(const QString &key, bool on, const QString &why)
    {
        byKey[key]->setEnabled(on);
        byKey[key]->setToolTip(on ? QString() : why);
    }
    QSize sizeHint() const override { return QSize(shell::look().px(1200), layout()->sizeHint().height()); }
    QSize minimumSizeHint() const override { return QSize(shell::look().px(420), layout()->sizeHint().height()); }

protected:
    void resizeEvent(QResizeEvent *e) override
    {
        QWidget::resizeEvent(e);
        fit();
    }
    void paintEvent(QPaintEvent *) override
    {
        const shell::Look l = shell::look();
        QPainter p(this);
        p.fillRect(rect(), l.side);
        p.fillRect(0, height() - 1, width(), 1, l.line);
    }

private:
    QToolButton *tool(const char *icon, const QString &text, const QString &tip)
    {
        const shell::Look l = shell::look();
        auto *b = new QToolButton;
        b->setProperty("shell", "plain");
        b->setPopupMode(QToolButton::InstantPopup);
        b->setFocusPolicy(Qt::StrongFocus);
        b->setText(text);
        b->setAccessibleName(text);
        b->setToolTip(tip);
        if (icon) {
            b->setIcon(shell::glyph(icon));
            b->setIconSize(QSize(l.px(20), l.px(20)));
        }
        b->setToolButtonStyle(icon ? Qt::ToolButtonTextBesideIcon : Qt::ToolButtonTextOnly);
        return b;
    }
    QToolButton *iconOnly(const char *icon, QAction *a)
    {
        auto *b = tool(icon, QString(a->text()).remove('&'), a->toolTip());
        b->setToolButtonStyle(Qt::ToolButtonIconOnly);
        connect(b, &QToolButton::clicked, a, &QAction::trigger);
        return b;
    }
    // what fits this width
    void fit()
    {
        const shell::Look l = shell::look();
        const bool own = !byKey.contains(shown);
        all->setText(own && !shownName.isEmpty() ? shownName : tr("Layout"));
        for (int step = 0; step < 3; step++) {
            chips->setVisible(step == 0);
            all->setVisible(step > 0 || own);
            const auto style = step < 2 ? Qt::ToolButtonTextBesideIcon : Qt::ToolButtonIconOnly;
            toolsB->setToolButtonStyle(style);
            powerB->setToolButtonStyle(style);
            int need = l.px(18) + l.px(14);
            for (int i = 0; i < layout()->count(); i++)
                if (QWidget *w = layout()->itemAt(i)->widget(); w && !w->isHidden())
                    need += w->sizeHint().width() + l.px(8);
            if (need <= width())
                break;
        }
    }

    QAction *start;
    QLabel *name, *pill;
    QWidget *chips;
    QHash<QString, QPushButton *> byKey;
    QToolButton *all, *toolsB, *powerB;
    QPushButton *startB;
    QString shown, shownName;
};

// ---------------------------------------------------------------------------------------------
// Rows of "what  value [Copy]": {name, value, "copy" (a value to paste elsewhere) | "wrap" (a sentence) | ""}
class Facts : public QWidget
{
public:
    Facts()
    {
        rows = new QVBoxLayout(this);
        rows->setContentsMargins(0, 0, 0, 0);
        rows->setSpacing(shell::look().px(8));
    }
    void set(const QList<QStringList> &now)
    {
        if (now == had)
            return;
        had = now;
        const shell::Look l = shell::look();
        qDeleteAll(findChildren<QWidget *>(QString(), Qt::FindDirectChildrenOnly));
        while (QLayoutItem *it = rows->takeAt(0))
            delete it;
        int names = 0;
        for (const QStringList &r : now)
            names = qMax(names, fontMetrics().horizontalAdvance(r[0]) + l.px(6));
        for (const QStringList &r : now) {
            const QString how = r.value(2);
            auto *row = new QWidget;
            auto *h = new QHBoxLayout(row);
            h->setContentsMargins(0, 0, 0, 0);
            h->setSpacing(l.px(10));
            auto *k = new shell::OneLine(r[0]);
            k->setColor(l.soft);
            k->setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Fixed);
            k->setFixedWidth(names);
            h->addWidget(k, 0, how == "wrap" ? Qt::AlignTop : Qt::AlignVCenter);
            if (how == "wrap") {
                auto *w = new QLabel(r[1]);
                w->setWordWrap(true);
                w->setTextFormat(Qt::PlainText);
                w->setTextInteractionFlags(Qt::TextSelectableByMouse);
                h->addWidget(w, 1);
            } else {
                auto *val = new shell::OneLine(r[1]);
                if (r[1].contains('/'))
                    val->setElide(Qt::ElideMiddle);
                if (how == "copy")
                    val->setFont(QFontDatabase::systemFont(QFontDatabase::FixedFont));
                h->addWidget(val, 1);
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
            rows->addWidget(row);
        }
    }

private:
    QVBoxLayout *rows;
    QList<QStringList> had;
};

// A pane that is a page of rows and buttons, scrolling where it does not fit
class ToolPane : public QScrollArea
{
public:
    ToolPane()
    {
        const shell::Look l = shell::look();
        setWidgetResizable(true);
        setFrameShape(QFrame::NoFrame);
        setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        auto *page = new QWidget;
        page->setStyleSheet(shell::sheet(l));
        v = new QVBoxLayout(page);
        v->setContentsMargins(l.px(16), l.px(14), l.px(16), l.px(14));
        v->setSpacing(l.px(14));
        setWidget(page);
    }
    QSize sizeHint() const override { return QSize(shell::look().px(440), shell::look().px(420)); }
    // For pictures and tests: "press BUTTON" (by its words)
    void play(const QString &what, const QString &arg)
    {
        if (what == "press")
            for (QAbstractButton *b : findChildren<QAbstractButton *>())
                if (b->text() == arg && b->isEnabled())
                    return b->click();
    }

protected:
    QLabel *words(const QString &text, const QColor &color)
    {
        auto *w = new QLabel(text);
        w->setWordWrap(true);
        w->setTextFormat(Qt::PlainText);
        w->setTextInteractionFlags(Qt::TextSelectableByMouse);
        QPalette p = w->palette();
        p.setColor(QPalette::WindowText, color);
        w->setPalette(p);
        v->addWidget(w);
        return w;
    }
    // buttons side by side
    QList<QPushButton *> buttons(const QList<QPair<QString, std::function<void()>>> &which)
    {
        auto *h = new QHBoxLayout;
        h->setSpacing(shell::look().px(8));
        QList<QPushButton *> made;
        for (const auto &[text, go] : which) {
            auto *b = new QPushButton(text);
            b->setProperty("shell", "plain");
            b->setCursor(Qt::PointingHandCursor);
            connect(b, &QPushButton::clicked, this, go);
            h->addWidget(b);
            made << b;
        }
        h->addStretch(1);
        v->addLayout(h);
        return made;
    }
    QVBoxLayout *v;
};

// ---- Network: what the machine is attached to, its forwarded ports, and the virtual cable
class NetworkPane : public ToolPane
{
public:
    std::function<void()> onSettings;

    explicit NetworkPane(const QString &id) : id(id)
    {
        const shell::Look l = shell::look();
        v->addWidget(facts = new Facts);
        cable = buttons({{QString(), [this] { plug(!link); }}, {tr("Network settings…"), [this] { if (onSettings) onSettings(); }}})[0];
        note = words(QString(), l.soft);
        v->addStretch(1);
        say();
    }
    void show(const QJsonObject &s, const shell::State &st)
    {
        const QJsonObject set = s["settings"].toObject(), adb = s["adb"].toObject();
        // (a new QEMU has its cable in)
        if (const double began = s["started"].toDouble(); began != started || !st.on) {
            started = began;
            link = true;
        }
        on = st.on;
        nic = set["network"].toString() != "none";
        QList<QStringList> now{{tr("Attached to"), names::choice("network", set["network"].toString())}};
        if (nic) {
            now << QStringList{tr("Adapter"), names::choice("nic", set["nic"].toString())};
            now << QStringList{tr("Link"), !on ? tr("Down (powered off)") : link ? tr("Up") : tr("Down (cable disconnected)")};
        }
        if (set["wifi"].toString() != "off" && !set["wifi"].toString().isEmpty())
            now << QStringList{tr("Wi-Fi adapter"), names::choice("wifi", set["wifi"].toString())};
        // tcp:2222:22 -> 127.0.0.1:2222, guest port 22
        for (const QString &f : set["forward"].toString().split(',', Qt::SkipEmptyParts)) {
            const QStringList p = f.trimmed().split(':');
            if (p.size() == 3)
                now << QStringList{tr("%1 port %2").arg(p[0].toUpper(), p[2]), QStringLiteral("127.0.0.1:%1").arg(p[1]), QStringLiteral("copy")};
        }
        if (on && adb["port"].toInt() > 0)
            now << QStringList{tr("adb"), QStringLiteral("127.0.0.1:%1").arg(adb["port"].toInt()), QStringLiteral("copy")};
        facts->set(now);
        say();
    }

private:
    void plug(bool in)
    {
        const QByteArray i = id.toUtf8(), args = QJsonDocument(QJsonObject{{"name", "n0"}, {"up", in}}).toJson(QJsonDocument::Compact);
        cable->setEnabled(false);
        async(this, [i, args] { return take(anthem_qmp_json(i.constData(), "set_link", args.constData())); }, [this, in](const QJsonObject &r) {
            wrong = r["ok"].toBool() ? QString() : r["error"].toString();
            if (wrong.isEmpty())
                link = in;
            say();
        });
    }
    void say()
    {
        cable->setText(link ? tr("Disconnect cable") : tr("Connect cable"));
        cable->setEnabled(on && nic);
        note->setText(!wrong.isEmpty() ? wrong : !nic ? tr("The VM has no network adapter.") : !on ? tr("The cable can be disconnected while the VM is running.") : QString());
        note->setVisible(!note->text().isEmpty());
    }
    QString id, wrong;
    Facts *facts;
    QPushButton *cable;
    QLabel *note;
    double started = -1;
    bool link = true, on = false, nic = true;
};

// ---- Kernel debugger: QEMU's GDB stub, breaking in, and what a kernel panic left
class DebugPane : public ToolPane
{
public:
    std::function<void()> onSettings;
    std::function<void(bool)> onBreak;      // stop the vCPUs (true), let them go on

    explicit DebugPane(const QString &id) : id(id)
    {
        const shell::Look l = shell::look();
        lead = words(QString(), l.text);
        v->addWidget(facts = new Facts);
        const auto b = buttons({{tr("Break"), [this] { if (onBreak) onBreak(!held); }},
                                {tr("Save panic report…"), [this] { save(); }}});
        stop = b[0];
        report = b[1];
        note = words(QString(), l.soft);
        settings = buttons({{tr("Debugging settings…"), [this] { if (onSettings) onSettings(); }}})[0];
        v->addStretch(1);
    }
    void show(const QJsonObject &s, const shell::State &st, bool stopped)
    {
        const QJsonObject set = s["settings"].toObject(), panic = s["run"].toObject()["panic"].toObject();
        const QString gdb = s["sockets"].toObject()["gdb"].toString();
        held = stopped;
        name = s["name"].toString();
        line = st.on ? panic["line"].toString() : QString();
        const QString then = names::choice("on_panic", set["on_panic"].toString());
        lead->setText(!st.on ? tr("The VM is powered off.") : !line.isEmpty() ? tr("Kernel panic: %1").arg(line) : held ? tr("vCPUs stopped.") : tr("Running."));
        QList<QStringList> now;
        if (!gdb.isEmpty()) {
            now << QStringList{tr("GDB stub"), gdb, QStringLiteral("copy")};
            now << QStringList{tr("Attach"), QStringLiteral("gdb -ex 'target remote %1'").arg(gdb), QStringLiteral("copy")};
        }
        now << QStringList{tr("On kernel panic"), then};
        facts->set(now);
        stop->setText(held ? tr("Continue") : tr("Break"));
        stop->setToolTip(held ? tr("Let the vCPUs run") : tr("Stop all vCPUs"));
        stop->setEnabled(st.on);
        report->setEnabled(!line.isEmpty());
        const bool off = set["gdb"].toString() != "on";
        note->setText(off ? tr("The GDB stub is disabled. Enable it in the settings; it takes effect at the next power-on.")
                          : gdb.isEmpty() ? tr("The GDB stub listens on a UNIX socket while the VM is running.") : QString());
        note->setVisible(!note->text().isEmpty());
    }

private:
    // the serial console's log from the panic's line on, into a file
    void save()
    {
        const QByteArray i = id.toUtf8();
        const QString first = line, title = name;
        async(this, [i] { return take(anthem_log_json(i.constData(), "serial", 4 << 20)); }, [this, first, title](const QJsonObject &r) {
            const QString log = r["text"].toString();
            const qsizetype at = log.lastIndexOf(first);
            if (!r["ok"].toBool() || at < 0) {
                QMessageBox::warning(this, tr("Anthem"), r["ok"].toBool() ? tr("The panic is no longer in the serial console's log.") : r["error"].toString());
                return;
            }
            const QString file = QFileDialog::getSaveFileName(this, tr("Save panic report"), QStringLiteral("%1/%2 panic.txt").arg(QStandardPaths::writableLocation(QStandardPaths::DocumentsLocation), title));
            if (file.isEmpty())
                return;
            QSaveFile f(file);
            const QByteArray text = log.mid(log.lastIndexOf('\n', at) + 1).toUtf8();
            if (!f.open(QIODevice::WriteOnly) || f.write(text) != text.size() || !f.commit())
                QMessageBox::warning(this, tr("Anthem"), tr("Cannot write %1: %2").arg(QDir::toNativeSeparators(file), f.errorString()));
        });
    }
    QString id, name, line;
    QLabel *lead, *note;
    Facts *facts;
    QPushButton *stop, *report, *settings;
    bool held = false;
};

// ---- Graphics: the adapter, and how its picture gets here
class GraphicsPane : public ToolPane
{
public:
    std::function<void()> onSettings, onScreenshot;
    std::function<ScreenView *()> view;

    GraphicsPane()
    {
        v->addWidget(facts = new Facts);
        shot = buttons({{tr("Take screenshot…"), [this] { if (onScreenshot) onScreenshot(); }}, {tr("Display settings…"), [this] { if (onSettings) onSettings(); }}})[0];
        v->addStretch(1);
        auto *t = new QTimer(this);
        connect(t, &QTimer::timeout, this, [this] { if (isVisible()) say(); });
        t->start(1000);
    }
    void show(const QJsonObject &s, const shell::State &st)
    {
        set = s["settings"].toObject();
        adapter = names::adapter(s);
        why = names::adapterWhy(s);
        on = st.on;
        say();
    }

private:
    void say()
    {
        const ScreenView *screen = view ? view() : nullptr;
        const bool live = on && screen && screen->live();
        QList<QStringList> now{{tr("Adapter"), adapter, QStringLiteral("wrap")}};
        if (!why.isEmpty())
            now << QStringList{tr("3D acceleration"), why, QStringLiteral("wrap")};
        now << QStringList{tr("Displays"), set["displays"].toString()};
        if (live) {
            now << QStringList{tr("Scanout"), QStringLiteral("%1 x %2").arg(screen->screenSize().width()).arg(screen->screenSize().height())};
            const int rate = screen->rate();
            now << QStringList{tr("Frame rate"), rate < 0 ? tr("Not measured over VNC") : tr("%1 fps").arg(rate)};
            now << QStringList{tr("Zero-copy scanout"), screen->onGpu() ? tr("Yes (dma-buf)") : tr("No (pixels copied)")};
        } else {
            now << QStringList{tr("Resolution"), set["resolution"].toString()};
        }
        facts->set(now);
        shot->setEnabled(live);
    }
    Facts *facts;
    QPushButton *shot;
    QJsonObject set;
    QString adapter, why;
    bool on = false;
};

} // namespace console
