// A machine's screen as a part of a window (ScreenPane: the live picture, the choice among its
// displays, what is said while there is no picture), and the machine's own window (MachineWindow):
// the screen in its middle and panes around it - the kernel's console, a root shell through adb,
// the guest's files beside this computer's, the logs, the machine's state, a laptop's battery and lid
// (laptop.h), the network, the kernel debugger, the graphics (console.h) - each of which can be
// shown, hidden, put elsewhere, made a tab of another, or popped out: then it is a window like any other,
// which can lie behind the console or on another monitor. The layouts for the usual kinds of work
// come with the program, any other can be saved under a name, and each machine's window comes
// back as it was left (window-layout.json in the machine's folder). Above the screen the header (console.h),
// below it the hardware in a line and whether the keys go to the machine.
// Closing the window does not stop the machine.
//
// The panes and their arrangements are scribbler's printer window (main.cpp: addPage, addTerminals,
// addShellTab, showPage, chooseLayout and what goes with it, closeEvent; same author,
// GPL-2.0-or-later), with the screen in the middle instead of among the tabs.
#pragma once
#include "widgets.h"
#include "shell.h"
#include "actions.h"
#include "terminal.h"
#include "files.h"
#include "logview.h"
#include "laptop.h"
#include "console.h"

// The screen of one machine: one of its displays at a time (ScreenView), in a frame that scrolls
// where the picture is shown larger than there is room for.
class ScreenPane : public QScrollArea
{
public:
    std::function<void(bool)> onKeyboard;       // the keys go to the machine from now on, or no longer
    std::function<void()> onDisplays;           // the machine's displays are others now (how many, or which is shown)
    std::function<void()> onOpenLid;            // the button over the screen of a machine whose lid is closed

    explicit ScreenPane(const QString &id, QWidget *parent = nullptr) : QScrollArea(parent), id(id)
    {
        lidButton = new QPushButton(tr("Open lid"), this);
        lidButton->setStyleSheet(shell::sheet(shell::look()));
        lidButton->setProperty("shell", "plain");
        lidButton->setCursor(Qt::PointingHandCursor);
        lidButton->hide();
        connect(lidButton, &QPushButton::clicked, this, [this] { if (onOpenLid) onOpenLid(); });
        setWidgetResizable(true);
        setFrameShape(QFrame::NoFrame);
        setAlignment(Qt::AlignCenter);
        setFocusPolicy(Qt::NoFocus);
        open(0);
    }

    ScreenView *view() const { return screen; }
    int displayCount() const { return int(names.size()); }
    int display() const { return shownDisplay; }
    // 0: the picture as large as fits; 1: a pixel of the guest's for each of ours
    void setZoom(double z)
    {
        zoom = z;
        screen->setZoom(z);
    }
    double zoomNow() const { return zoom; }
    // the machine's lid is closed
    void setShut(bool on)
    {
        shut = on;
        screen->setShut(on);
        lidButton->setVisible(on && onOpenLid);
        placeLid();
    }
    void setBright(int percent)
    {
        bright = percent;
        screen->setBright(percent);
    }

    // the display of that number (its place in the status's run.displays) in front
    void setDisplay(int n)
    {
        if (n == shownDisplay || n < 0)
            return;
        open(n);
        if (onDisplays)
            onDisplays();
    }

    // The machine's status (anthem_status_json) and its words (shell::describe): what the pane says while
    // there is no picture, and which displays there are
    void setStatus(const QJsonObject &status, const shell::State &st)
    {
        on = st.on;
        say();
        const QJsonObject laptop = status["laptop"].toObject();
        setShut(st.on && laptop["lid"] == "closed");
        setBright(st.on ? laptop["brightness"].toInt(100) : 100);
        QStringList now;
        for (const auto &v : status["run"].toObject()["displays"].toArray())
            now << v.toString();
        if (!st.on)
            now.clear();
        if (now != names) {
            names = now;
            if (shownDisplay >= qMax(1, int(names.size())))
                open(0);
            if (onDisplays)
                onDisplays();
        }
    }

protected:
    void resizeEvent(QResizeEvent *e) override
    {
        QScrollArea::resizeEvent(e);
        placeLid();
    }

private:
    // under the words "The lid is closed", which are in the middle of the screen
    void placeLid()
    {
        lidButton->adjustSize();
        lidButton->move((width() - lidButton->width()) / 2, height() / 2 + shell::look().px(34));
        lidButton->raise();
    }
    void open(int n)
    {
        const bool keys = screen && screen->hasKeyboard();
        shownDisplay = n;
        // (the old one goes first: its keys and buttons are let go in the guest)
        delete takeWidget();
        screen = new ScreenView(id, n);
        screen->setZoom(zoom);
        screen->setShut(shut);
        screen->setBright(bright);
        screen->onKeyboard = [this](bool here) {
            if (onKeyboard)
                onKeyboard(here);
        };
        setWidget(screen);
        lidButton->raise();
        say();
        if (keys)
            screen->takeKeyboard();
    }
    void say() { screen->setNote(on ? tr("Waiting for the display") : tr("The VM is powered off")); }

    QString id;
    ScreenView *screen = nullptr;
    QPushButton *lidButton;
    QStringList names;          // the run's displays, as its status names them
    int shownDisplay = 0;
    double zoom = 0;
    bool on = false, shut = false;
    int bright = 100;           // a laptop's backlight level (setBright)
};

// A box to choose among a machine's displays, kept in step with a ScreenPane; hidden while there is one only
class DisplayChooser : public QComboBox
{
public:
    explicit DisplayChooser(ScreenPane *pane, QWidget *parent = nullptr) : QComboBox(parent), pane(pane)
    {
        setAccessibleName(tr("Display"));
        setToolTip(tr("Which of the VM's displays is shown"));
        connect(this, &QComboBox::activated, this, [this](int n) { this->pane->setDisplay(n); });
        follow();
    }
    void follow()
    {
        QSignalBlocker b(this);
        if (count() != pane->displayCount()) {
            clear();
            for (int n = 0; n < pane->displayCount(); n++)
                addItem(tr("Display %1").arg(n + 1));
        }
        setCurrentIndex(pane->display());
        setVisible(pane->displayCount() > 1);
    }

private:
    ScreenPane *pane;
};

// What is said in the place of a pane the machine has nothing for (no adb)
inline QWidget *paneNote(const QString &text)
{
    auto *l = new QLabel(text);
    l->setWordWrap(true);
    l->setAlignment(Qt::AlignCenter);
    l->setContentsMargins(24, 24, 24, 24);
    l->setEnabled(false);       // (a note: in the theme's colour for one)
    return l;
}
inline QString noAdbWords()
{
    return QObject::tr("No adb: the setting \"adb over a VirtIO console\" is disabled.");
}

// The machine in a few lines, for beside its screen: its state, the adb line, its sockets, what was
// done in the guest after it started, a kernel panic. From its status (anthem_status_json).
class MachinePane : public QScrollArea
{
public:
    MachinePane()
    {
        const shell::Look l = shell::look();
        setWidgetResizable(true);
        setFrameShape(QFrame::NoFrame);
        setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        auto *page = new QWidget;
        page->setStyleSheet(shell::sheet(l));
        auto *v = new QVBoxLayout(page);
        v->setContentsMargins(l.px(16), l.px(14), l.px(16), l.px(14));
        v->setSpacing(l.px(10));
        auto *top = new QHBoxLayout;
        pill = new QLabel;
        pill->setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Fixed);
        top->addWidget(pill);
        what = new shell::OneLine;
        what->setColor(l.softer);
        top->addWidget(what, 1);
        v->addLayout(top);
        panic = new QLabel;
        panic->setWordWrap(true);
        panic->setTextFormat(Qt::PlainText);
        panic->setTextInteractionFlags(Qt::TextSelectableByMouse);
        panic->setStyleSheet(QStringLiteral("QLabel { background: %1; color: %2; border: 1px solid %3; border-radius: 6px; padding: 6px 8px; }").arg(l.badBack.name(), l.badText.name(), l.badLine.name()));
        panic->hide();
        v->addWidget(panic);
        v->addWidget(facts = new console::Facts);
        note = new QLabel;
        note->setWordWrap(true);
        QPalette np = note->palette();
        np.setColor(QPalette::WindowText, l.waitText);
        note->setPalette(np);
        QFont nf = note->font();
        nf.setPixelSize(l.small());
        note->setFont(nf);
        note->hide();
        v->addWidget(note);
        v->addStretch(1);
        setWidget(page);
    }
    QSize sizeHint() const override { return QSize(340, 220); }

    void show(const QJsonObject &s, const shell::State &st)
    {
        const shell::Look l = shell::look();
        const QString css = QStringLiteral("background: %1; color: %2; border-radius: 10px; padding: 3px 10px; font-size: %3px; font-weight: 600;")
                                .arg(shell::pillBack(l, st.kind).name(), shell::pillText(l, st.kind).name()).arg(l.small());
        if (css != pill->styleSheet())
            pill->setStyleSheet(css);
        pill->setText(st.pill);
        const QJsonObject set = s["settings"].toObject(), run = s["run"].toObject(), adb = s["adb"].toObject(), socks = s["sockets"].toObject();
        what->setText(set.isEmpty() ? QString() : tr("%1 vCPUs, %2 RAM").arg(set["cpus"].toString(), names::size(set["memory"].toString())));
        const QJsonObject p = run["panic"].toObject();
        panic->setVisible(st.on && !p.isEmpty());
        if (!p.isEmpty())
            panic->setText(tr("Kernel panic at %1:\n%2").arg(QDateTime::fromSecsSinceEpoch(qint64(p["at"].toDouble())).toString(QStringLiteral("HH:mm:ss")), p["line"].toString()));
        // rows of "what  value [Copy]"; made again only when they changed
        QList<QStringList> now;
        const bool hasAdb = st.on && adb["port"].toInt() > 0;
        if (hasAdb) {
            now << QStringList{tr("adb"), adb["connect"].toString(), QStringLiteral("copy")};
            const QJsonObject link = adb["link"].toObject();
            if (!link["line"].toString().isEmpty())
                now << QStringList{tr("adb link"), link["phase"].toString().isEmpty() ? link["line"].toString() : QStringLiteral("%1: %2").arg(link["line"].toString(), link["phase"].toString())};
        }
        if (st.on) {
            for (const auto &[key, name] : {std::pair<const char *, QString>{"qmp", tr("QMP")}, {"vnc", tr("VNC")}, {"serial", tr("Serial console")}, {"gdb", tr("GDB stub")}})
                if (!socks[QLatin1String(key)].toString().isEmpty())
                    now << QStringList{name, socks[QLatin1String(key)].toString(), QStringLiteral("copy")};
            if (s["vsock_cid"].isDouble())
                now << QStringList{tr("vsock CID"), QString::number(s["vsock_cid"].toInt()), QStringLiteral("copy")};
            // what was done in the guest after it started (the library's guest.rs: a shared folder mounted ...)
            const QJsonObject guest = s["guest"].toObject();
            if (!guest["error"].toString().isEmpty())
                now << QStringList{tr("In the guest"), guest["error"].toString(), QStringLiteral("wrap")};
            for (const auto &f : guest["fixes"].toArray()) {
                const QJsonObject fix = f.toObject();
                const QString said = fix["said"].toString();
                now << QStringList{tr("In the guest"), fix["ok"].toBool() ? (said.isEmpty() ? tr("%1: done").arg(fix["what"].toString()) : tr("%1: done (%2)").arg(fix["what"].toString(), said))
                                                                       : tr("%1: failed - %2").arg(fix["what"].toString(), said), QStringLiteral("wrap")};
            }
        } else if (!s.isEmpty()) {
            const QString last = shell::whenShort(s["started"].toDouble());
            now << QStringList{tr("Last power-on"), last.isEmpty() ? tr("Never") : last};
        }
        note->setText(hasAdb ? tr("adb has no authentication (127.0.0.1 only).") : QString());
        note->setVisible(hasAdb);
        facts->set(now);
    }

private:
    QLabel *pill, *panic, *note;
    shell::OneLine *what;
    console::Facts *facts;
};

class MachineWindow : public QMainWindow
{
public:
    // changed: something was done to the machine here (the launcher's list is to be read again)
    // settings: the launcher's Settings page of this machine, at that setting ("": as it is)
    MachineWindow(const QString &id, std::function<void()> changed, std::function<void(const QString &)> settings = {})
        : id(id), changed(std::move(changed)), openSettings(std::move(settings))
    {
        setAttribute(Qt::WA_DeleteOnClose);
        setWindowTitle(tr("Anthem"));
        resize(1360, 900);
        setDockNestingEnabled(true);
        setDockOptions(QMainWindow::AnimatedDocks | QMainWindow::AllowNestedDocks | QMainWindow::AllowTabbedDocks | QMainWindow::GroupedDragging);
        // (a pane at the right is as high as the window: it is a page to read; those under the screen have the rest)
        setCorner(Qt::BottomRightCorner, Qt::RightDockWidgetArea);
        setCorner(Qt::BottomLeftCorner, Qt::BottomDockWidgetArea);

        const shell::Look l = shell::look();
        startAct = new QAction(tr("&Start"), this);
        pauseAct = new QAction(this);
        suspendAct = new QAction(tr("S&uspend"), this);
        suspendAct->setToolTip(tr("Save the VM state to disk and end QEMU: no CPU and RAM used until it is resumed"));
        acpiAct = new QAction(tr("Shut down &guest (ACPI)"), this);
        acpiAct->setToolTip(tr("macOS does not handle the ACPI power button in this version of Anathema yet. Shut down in the guest: Apple menu > Shut Down."));
        acpiAct->setEnabled(false);
        resetAct = new QAction(tr("&Reset…"), this);
        resetAct->setToolTip(tr("System reset, without asking the guest"));
        stopAct = new QAction(tr("&Power off…"), this);
        stopAct->setToolTip(tr("End QEMU, without asking the guest"));
        shotAct = new QAction(tr("Take s&creenshot…"), this);
        fitAct = new QAction(tr("Scale to &fit"), this);
        fitAct->setCheckable(true);
        oneAct = new QAction(tr("&1:1 pixels"), this);
        oneAct->setCheckable(true);
        auto *sizes = new QActionGroup(this);
        sizes->addAction(fitAct);
        sizes->addAction(oneAct);
        keysAct = new QAction(tr("&Grab keyboard"), this);
        keysAct->setCheckable(true);
        keysAct->setToolTip(tr("Send every key to the guest. %1 releases the keyboard").arg(ScreenView::wayOut()));
        fullAct = new QAction(tr("F&ull screen"), this);
        fullAct->setToolTip(tr("Full screen (%1)").arg(ScreenView::fullScreenKeys()));
        fullAct->setShortcut(QKeySequence(ScreenView::fullScreenKeys()));
        settingsAct = new QAction(tr("S&ettings"), this);
        settingsAct->setToolTip(tr("The VM's settings"));
        settingsAct->setEnabled(bool(openSettings));
        apartAct = new QAction(tr("Open tools as separate &windows"), this);
        apartAct->setCheckable(true);
        apartAct->setChecked(QSettings().value("window/apart").toBool());
        apartAct->setToolTip(tr("Layouts and the Tools menu open each tool in a window of its own instead of docking it"));
        addAction(fullAct);

        pane = new ScreenPane(id);
        setCentralWidget(pane);
        const bool one = QSettings().value("window/zoom").toString() == "1";
        (one ? oneAct : fitAct)->setChecked(true);
        pane->setZoom(one ? 1 : 0);
        displays = new DisplayChooser(pane);
        displays->setMinimumHeight(l.px(42));

        layoutMenu = new QMenu(this);
        layoutMenu->setToolTipsVisible(true);
        toolsMenu = new QMenu(this);
        toolsMenu->setToolTipsVisible(true);
        panesEnd = toolsMenu->addSeparator();
        toolsMenu->addAction(apartAct);
        toolsMenu->addMenu(layoutMenu)->setText(tr("&Layout"));
        toolsMenu->addSeparator();
        toolsMenu->addActions({fitAct, oneAct});
        toolsMenu->addSeparator();
        toolsMenu->addActions({keysAct, shotAct});
        powerMenu = new QMenu(this);
        powerMenu->setToolTipsVisible(true);
        powerMenu->addActions({pauseAct, suspendAct});
        powerMenu->addSeparator();
        powerMenu->addActions({acpiAct, resetAct, stopAct});

        head = new console::Header(comesWith(), layoutMenu, toolsMenu, powerMenu, startAct, settingsAct, fullAct, displays);
        head->onLayout = [this](const QString &key) { chooseLayout(key); };
        // (a toolbar of one part, not the window's menu widget: the Breeze style asks a main window for its menu
        // bar, and Qt then makes an empty one and deletes a menu widget that is not a QMenuBar)
        headBar = new QToolBar(tr("Console"));
        headBar->setObjectName(QStringLiteral("console-header"));
        headBar->setMovable(false);
        headBar->setFloatable(false);
        headBar->setStyleSheet(QStringLiteral("QToolBar { border: 0; padding: 0; margin: 0; spacing: 0; background: %1; }").arg(l.side.name()));
        headBar->toggleViewAction()->setVisible(false);
        headBar->addWidget(head);
        headBar->layout()->setContentsMargins(0, 0, 0, 0);
        addToolBar(Qt::TopToolBarArea, headBar);
        displays->follow();

        // the footer: the hardware in a line, and where the keys go
        auto *foot = new QStatusBar;
        foot->setSizeGripEnabled(false);
        foot->setStyleSheet(QStringLiteral("QStatusBar { background: %1; border-top: 1px solid %2; } QStatusBar::item { border: 0; } QLabel { color: %3; font-size: %4px; padding: 0 %5px; }")
                                .arg(l.side.name(), l.line.name(), l.soft.name()).arg(l.px(14)).arg(l.px(9)));
        foot->setMinimumHeight(l.px(34));
        setStatusBar(foot);
        stateLine = new shell::OneLine;
        stateLine->setColor(l.soft);
        foot->setContentsMargins(l.px(14), 0, l.px(6), 0);
        foot->addWidget(stateLine, 1);
        keysLine = new QLabel;
        foot->addPermanentWidget(keysLine);
        // (in full screen, at the screen's upper edge: the way out)
        leave = new QPushButton(tr("Exit full screen (%1)").arg(ScreenView::fullScreenKeys()), this);
        leave->setStyleSheet(shell::sheet(l));
        leave->setProperty("shell", "plain");
        leave->hide();
        connect(leave, &QPushButton::clicked, fullAct, &QAction::trigger);
        edge = new QTimer(this);
        connect(edge, &QTimer::timeout, this, [this] { showLeave(); });

        connect(fullAct, &QAction::triggered, this, [this] { fullScreen(!isFullScreen()); });
        connect(settingsAct, &QAction::triggered, this, [this] { if (openSettings) openSettings(QString()); });
        connect(resetAct, &QAction::triggered, this, [this] { resetMachine(this, this->id, name, [this] { done(); }); });
        connect(apartAct, &QAction::triggered, this, [this](bool on) { QSettings().setValue("window/apart", on); });
        connect(startAct, &QAction::triggered, this, [this] { start(); });
        connect(pauseAct, &QAction::triggered, this, [this] {
            pauseMachine(this, this->id, !(state.paused || stateWord == "panicked"), [this] { done(); });
        });
        connect(stopAct, &QAction::triggered, this, [this] {
            if (state.suspended)
                discardMachine(this, this->id, name, [this] { done(); });
            else
                stopMachine(this, this->id, name, [this] { done(); });
        });
        connect(suspendAct, &QAction::triggered, this, [this] { suspendMachine(this, this->id, [this] { done(); }); });
        connect(shotAct, &QAction::triggered, this, [this] { screenshot(); });
        connect(fitAct, &QAction::triggered, this, [this] { zoom(0); });
        connect(oneAct, &QAction::triggered, this, [this] { zoom(1); });
        connect(keysAct, &QAction::triggered, this, [this](bool on) { on ? pane->view()->takeKeyboard() : pane->view()->giveKeyboardBack(); });
        pane->onKeyboard = [this](bool here) { sayKeys(here); };
        pane->onDisplays = [this] { displays->follow(); head->setLayout(layout, layoutName); hook(); };
        hook();

        addPanes();

        // what this machine's window was like when it was left: its arrangement, its size and place
        const QJsonObject first = take(anthem_status_json(id.toUtf8().constData()));
        layoutFile = first["folder"].toString();
        if (!layoutFile.isEmpty())
            layoutFile += QStringLiteral("/window-layout.json");
        QFile f(layoutFile);
        const QJsonObject kept = !layoutFile.isEmpty() && f.open(QIODevice::ReadOnly) ? QJsonDocument::fromJson(f.readAll()).object() : QJsonObject();
        custom = QByteArray::fromBase64(kept["custom"].toString().toLatin1());
        if (!kept["geometry"].toString().isEmpty())
            restoreGeometry(QByteArray::fromBase64(kept["geometry"].toString().toLatin1()));
        isLaptop = first["laptop"].isObject();
        base = kept["base"].toString();
        chooseLayout(kept["layout"].toString(QStringLiteral("screen")));

        auto *t = new QTimer(this);
        connect(t, &QTimer::timeout, this, [this] { refresh(); });
        t->start(1500);
        showStatus(first["ok"].toBool() ? first : QJsonObject());
    }

    ScreenPane *screenPane() const { return pane; }

    // The pane of that name in front: "console", "adb", "files", "logs", "machine", "laptop", "adb2" ...
    void showPage(const QString &page)
    {
        QDockWidget *d = byName.value(page);
        if (!d)
            return;
        d->show();
        d->raise();
        front = page;
        if (termOf.contains(page))
            termOf[page]->setFocus();
    }

    // For pictures and tests. Of the window: "page NAME"; "layout screen|laptop|appdev|driver|kernel|network|graphics|developer|custom|named:NAME",
    // "layout save NAME"; "layout reset"; "panel NAME on|off|float|dock|tab OTHER"; "keep" (what the window keeps with the
    // machine, written now); "closewindow"; "grab FILE.png"; "display N"; "zoom 0|1".
    // Of the terminal last in front: "type TEXT" (\r Enter, \e Escape, \cX Ctrl+X), "size" (tell the far end
    // the window's size), "scroll LINES", "attach" / "detach" (the console's buttons), "connect" / "disconnect"
    // (adb's), "newshell" (another shell tab). Of the Files pane: "files WHAT ARG" (files.h; "files connect").
    // "laptop WHAT ARG": the Laptop pane (laptop.h). Anything else is done to the screen (ScreenView::play).
    void play(const QString &what, QString arg)
    {
        TerminalView *t = termOf.value(front);
        if (what == "page") {
            showPage(arg);
        } else if (what == "layout") {
            if (arg.startsWith("save ")) {
                QSettings().setValue("layouts/" + arg.mid(5), saveState(2));
                layout = "named:" + arg.mid(5);
                fillLayouts();
            } else if (arg == "reset") {
                resetLayout();
            } else {
                chooseLayout(arg);
            }
        } else if (what == "panel") {
            const QString how = arg.section(' ', 1, 1);
            QDockWidget *d = byName.value(arg.section(' ', 0, 0)), *other = byName.value(arg.section(' ', 2, 2));
            if (d && other && how == "tab") {       // (as dropping it on the other's tabs does)
                d->setFloating(false);
                tabifyDockWidget(other, d);
                d->show();
                d->raise();
                changedByHand();
            } else if (d && (how == "float" || how == "dock")) {
                floatView(d, how == "float");
            } else if (d) {
                d->setVisible(how != "off");
                changedByHand();
            }
        } else if (what == "keep") {
            keepLayout();
        } else if (what == "apart") {
            apartAct->setChecked(arg != "off");     // (for this run: not kept)
        } else if (what == "full") {
            fullScreen(arg != "off");
        } else if (what == "action") {              // an entry of the Tools or Power menu, by its words
            for (QAction *a : {startAct, pauseAct, suspendAct, resetAct, stopAct, shotAct, settingsAct})
                if (QString(a->text()).remove('&') == arg && a->isEnabled())
                    return a->trigger();
        } else if (what == "powermenu") {           // open, for a picture of what is greyed out in it
            powerMenu->popup(mapToGlobal(QPoint(width() - 260, 50)));
        } else if (what == "network" || what == "debug" || what == "graphics") {
            const QHash<QString, console::ToolPane *> which{{"network", networkPane}, {"debug", debugPane}, {"graphics", graphicsPane}};
            which[what]->play(arg.section(' ', 0, 0), arg.section(' ', 1));
        } else if (what == "closewindow") {
            close();
        } else if (what == "grab") {
            // (from the screen where the platform allows it: grab() loses the words drawn over a guest's picture)
            raise();
            QTimer::singleShot(300, this, [this, arg] {
                const QPixmap seen = screen()->grabWindow(winId());
                (seen.isNull() ? grab() : seen).save(arg);
            });
        } else if (what == "grabpane") {            // "grabpane NAME FILE.png": one pane alone (a window of its own, too)
            if (QDockWidget *d = byName.value(arg.section(' ', 0, 0)))
                d->grab().save(arg.section(' ', 1));
        } else if (what == "display") {
            pane->setDisplay(arg.toInt());
        } else if (what == "zoom") {
            pane->setZoom(arg.toDouble());
        } else if (t && what == "type") {
            arg.replace("\\r", "\r").replace("\\e", QString(QChar(0x1b)));
            for (qsizetype at = arg.indexOf("\\c"); at >= 0 && at + 2 < arg.size(); at = arg.indexOf("\\c", at + 1))
                arg.replace(at, 3, QChar(arg[at + 2].unicode() & 0x1f));
            t->typeWhenConnected(arg);
        } else if (t && what == "size") {
            t->tellSize();
        } else if (t && what == "scroll") {
            t->scrollBy(arg.toInt());
        } else if (what == "attach" || what == "detach") {
            if (consolePage)
                what == "attach" ? consolePage->attach() : consolePage->detach();
        } else if (what == "connect" || what == "disconnect") {
            if (adbPage)
                what == "connect" ? adbPage->connectNow() : adbPage->disconnect();
        } else if (what == "newshell") {
            if (adbPage)
                addShellTab();
        } else if (what == "files") {
            if (filesPage && arg.section(' ', 0, 0) == "connect")
                filesPage->connectAsked();
            else if (filesPage)
                filesPage->play(arg.section(' ', 0, 0), arg.section(' ', 1));
        } else if (what == "laptop") {
            laptopPane->play(arg.section(' ', 0, 0), arg.section(' ', 1));
        } else if (what == "log") {
            if (arg.section(' ', 0, 0) == "choose")
                logView->choose(arg.section(' ', 1));
            else if (arg.section(' ', 0, 0) == "find")
                logView->findField()->setText(arg.section(' ', 1));
        } else {
            pane->view()->play(what, arg);
        }
    }

protected:
    // (the machine goes on as it is: a window is only a look at it. What the window had of it - the
    // console, if it was attached - is let go, so that anthem console and scripts can have it.)
    void closeEvent(QCloseEvent *e) override
    {
        // (before full screen is left: the window's own size comes back later; and once: Qt closes a hidden
        // window again when the program ends, which kept the screen's size as the window's)
        if (isVisible())
            keepLayout();
        if (isFullScreen())
            fullScreen(false);
        if (consolePage)
            consolePage->detach();
        e->accept();
        // (the popped-out panes are part of this window: they go with it)
        for (QDockWidget *d : std::as_const(panes))
            if (d->isFloating())
                d->hide();
    }

    void resizeEvent(QResizeEvent *e) override
    {
        QMainWindow::resizeEvent(e);
        showLeave();
    }

    // A right click on a group of tabs: the panes, each with a tick where it is shown (on a pane's title and
    // on the toolbar Qt has its own menu of them)
    void contextMenuEvent(QContextMenuEvent *e) override
    {
        if (QDockWidget *group = tabGroupAt(e->pos()))
            viewsMenu(group, e->globalPos());
        else
            QMainWindow::contextMenuEvent(e);
    }

private:
    // ---- the panes

    // A pane: a panel of the window under a name ("console", "adb", "files", "logs", "machine") by which
    // showPage, the arrangements and the tests know it
    QDockWidget *addPane(const QString &name, const QString &title, QWidget *w, const QString &tip)
    {
        auto *d = new QDockWidget(title, this);
        d->setObjectName("pane-" + name);
        d->setWidget(w);
        d->toggleViewAction()->setToolTip(tip);
        addDockWidget(Qt::BottomDockWidgetArea, d);
        panes << d;
        byName.insert(name, d);
        toolsMenu->insertAction(panesEnd, d->toggleViewAction());
        d->setTitleBarWidget(new console::PaneTitle(d, [this, d](bool out) { floatView(d, out); }));
        connect(d, &QDockWidget::visibilityChanged, this, [this, name](bool on) {
            if (!on || !settled)
                return;
            front = name;       // (the pane last come to the front)
            if (termOf.contains(name))
                termOf[name]->setFocus();
            if (name == "logs")
                logView->load(this->id);
        });
        watch(d);
        return d;
    }

    void addPanes()
    {
        const QJsonArray have = take(anthem_terminals_json(id.toUtf8().constData()))["terminals"].toArray();
        bool adb = false;
        for (const auto &v : have)
            adb = adb || v.toObject()["id"].toString() == "adb";
        // the kernel's serial console: attached only when asked; until then its log
        consolePage = new SerialPage(id, QStringLiteral("console"));
        termOf.insert("console", consolePage->terminal);
        addPane("console", tr("Serial console"), consolePage, tr("The kernel's serial console"));
        // a root shell in the guest through its adb daemon: connected when asked, not by itself
        if (adb) {
            adbPage = new AdbPage(id);
            adbPage->openTab = [this] { addShellTab(); };
            termOf.insert("adb", adbPage->terminal);
        }
        addPane("adb", tr("adb shell"), adb ? static_cast<QWidget *>(adbPage) : paneNote(noAdbWords()), tr("A root shell in the guest"));
        // the guest's files beside this computer's, over the same connection as the adb pane's shell
        if (adb) {
            filesPage = new FilesPage(id);
            filesPage->setMinimumHeight(220);
        }
        addPane("files", tr("Files"), adb ? static_cast<QWidget *>(filesPage) : paneNote(noAdbWords()), tr("File transfer between host and guest"));
        // the machine's logs, as the launcher's Logs tab shows them; read when the pane comes to the front, and followed there
        logView = new LogView;
        logView->running = [this] { return state.on; };
        addPane("logs", tr("Logs"), shell::framed(logView), tr("Serial console, QEMU and launch logs"));
        machinePane = new MachinePane;
        addPane("machine", tr("VM details"), machinePane, tr("State, adb, sockets"));
        networkPane = new console::NetworkPane(id);
        networkPane->onSettings = [this] { if (openSettings) openSettings(QStringLiteral("nic")); };
        addPane("network", tr("Network"), networkPane, tr("Adapter, link state, port forwarding"));
        debugPane = new console::DebugPane(id);
        debugPane->onSettings = [this] { if (openSettings) openSettings(QStringLiteral("gdb")); };
        debugPane->onBreak = [this](bool on) { pauseMachine(this, this->id, on, [this] { done(); }); };
        addPane("debug", tr("Kernel debugger"), debugPane, tr("GDB stub, break and continue, kernel panics"));
        graphicsPane = new console::GraphicsPane;
        graphicsPane->onSettings = [this] { if (openSettings) openSettings(QStringLiteral("gpu")); };
        graphicsPane->onScreenshot = [this] { screenshot(); };
        graphicsPane->view = [this] { return pane->view(); };
        addPane("graphics", tr("Graphics"), graphicsPane, tr("Graphics adapter, scanout, frame rate"));
        // a laptop's battery, lid and the rest: there only for a machine with laptop mode (showLaptop)
        laptopPane = new LaptopPane(id);
        laptopPane->onLid = [this](bool closed) { pane->setShut(closed && state.on); };
        laptopPane->onBright = [this](int percent) { pane->setBright(state.on ? percent : 100); };
        pane->onOpenLid = [this] { laptopPane->openLid(); };
        addPane("laptop", tr("Laptop"), laptopPane, tr("Battery, AC adapter, lid, backlight level, touchpad"));
    }

    // laptop mode was switched on or off, as the machine's status has it
    void showLaptop(bool on)
    {
        byName["laptop"]->toggleViewAction()->setVisible(on);
        head->allow(QStringLiteral("laptop"), on, tr("Laptop mode is disabled in the VM's settings"));
        if (on == isLaptop)
            return;
        isLaptop = on;
        if (!on)
            byName["laptop"]->hide();
        else if (layout == "laptop" || layout == "developer")
            chooseLayout(layout);
    }

    // One more shell through the adb daemon, in a pane of its own ("adb 2", "adb 3", ...) that can be closed:
    // its own stream on the connection the adb pane keeps. A terminal has one shell.
    void addShellTab()
    {
        auto *p = new AdbPage(id, true);
        p->openTab = [this] { addShellTab(); };
        p->setRunning(state.on);
        const QString key = QStringLiteral("adb%1").arg(++shellTabs + 1);
        QDockWidget *d = addPane(key, tr("adb shell %1").arg(shellTabs + 1), p, tr("Another root shell in the guest"));
        termOf.insert(key, p->terminal);
        shells << p;
        // (beside the adb pane, or the last shell added)
        d->setFloating(false);
        tabifyDockWidget(byName.value(shellTabs > 1 ? QStringLiteral("adb%1").arg(shellTabs) : QStringLiteral("adb")), d);
        d->show();
        QTimer::singleShot(0, d, [this, d, p, key] {
            d->raise();
            front = key;
            p->terminal->setFocus();
        });
        changedByHand();
    }

    // ---- the arrangements

    // The layouts' menu, made again when the saved ones change: the chosen one ticked
    void fillLayouts()
    {
        layoutMenu->clear();
        auto *group = new QActionGroup(layoutMenu);
        QString shown;
        auto entry = [&](const QString &key, const QString &label, const QString &tip) {
            auto *a = layoutMenu->addAction(label);
            a->setCheckable(true);
            a->setChecked(key == layout);
            a->setToolTip(tip);
            group->addAction(a);
            connect(a, &QAction::triggered, this, [this, key] { chooseLayout(key); });
            if (key == layout)
                shown = label;
        };
        for (const auto &[key, label] : comesWith())
            if (key != "laptop" || isLaptop)
                entry(key, label, QString());
        entry("developer", tr("All tools"), QString());
        if (layout == "custom" || !custom.isEmpty())
            entry("custom", tr("Custom"), tr("This VM's own layout"));
        QSettings set;
        set.beginGroup("layouts");
        const QStringList names = set.childKeys();
        set.endGroup();
        if (!names.isEmpty())
            layoutMenu->addSeparator();
        for (const QString &n : names)
            entry("named:" + n, n, tr("Saved layout, available for every VM"));
        layoutMenu->addSeparator();
        connect(layoutMenu->addAction(tr("Reset layout")), &QAction::triggered, this, [this] { resetLayout(); });
        auto *save = layoutMenu->addAction(tr("Save layout as…"));
        save->setToolTip(tr("Available for every VM"));
        connect(save, &QAction::triggered, this, [this] { saveLayoutAs(); });
        if (!names.isEmpty()) {
            QMenu *del = layoutMenu->addMenu(tr("Delete"));
            for (const QString &n : names)
                connect(del->addAction(n), &QAction::triggered, this, [this, n] { deleteLayout(n); });
        }
        layoutName = shown;
        head->setLayout(layout, shown);
    }

    // the layouts that come with the program: key and name, in the header's order
    static QList<QPair<QString, QString>> comesWith()
    {
        return {{"screen", tr("Console only")}, {"laptop", tr("Laptop")}, {"appdev", tr("App dev")}, {"driver", tr("Driver dev")},
                {"kernel", tr("Kernel debug")}, {"network", tr("Network")}, {"graphics", tr("Graphics")}};
    }
    // Back to how the layout in use comes; this machine's own arrangement goes back to the one it was made from
    void resetLayout()
    {
        const QString to = layout == "custom" ? (base.isEmpty() ? QStringLiteral("screen") : base) : layout;
        custom.clear();
        layout.clear();
        chooseLayout(to);
    }

    // Choose a layout: one that comes with the program, this machine's own, or a saved one
    // ("named:NAME": for every machine's window)
    void chooseLayout(QString key)
    {
        if (layout == "custom" && settled)
            custom = saveState(2);      // (kept for coming back to)
        settled = false;
        if (key == "console")       // (its name in windows kept by an earlier version)
            key = QStringLiteral("driver");
        const auto ours = [](const QString &k) {
            for (const auto &[key, label] : comesWith())
                if (key == k)
                    return true;
            return k == "developer";
        };
        if (key == "laptop" && !isLaptop)
            key = QStringLiteral("screen");
        if (key.startsWith("named:")) {
            const QByteArray kept = QSettings().value("layouts/" + key.mid(6)).toByteArray();
            if (kept.isEmpty() || !restoreState(kept, 2))
                key = QStringLiteral("screen");
        } else if (key == "custom") {
            if (custom.isEmpty() || !restoreState(custom, 2))
                key = QStringLiteral("screen");
        } else if (!ours(key)) {
            key = QStringLiteral("screen");
        }
        headBar->setVisible(!isFullScreen());       // (whatever the arrangement kept says of it)
        if (ours(key)) {
            applyLayout(key);
            base = key;
        } else if (!isLaptop) {     // (an arrangement of a machine that is another kind than this one)
            byName["laptop"]->hide();
        }
        layout = key;
        fillLayouts();
        tidySoon();
        // (changes are the user's again once the panes are in their places; the logs, if they are in view, are read)
        QTimer::singleShot(400, this, [this] {
            settled = true;
            if (QDockWidget *logs = byName.value("logs"); logs && logs->isVisible() && !logs->visibleRegion().isEmpty())
                logView->load(this->id);
        });
    }

    // Something in the window was moved, shown, hidden, resized or pulled out by hand: the
    // arrangement is this machine's own from now on
    void changedByHand()
    {
        if (!settled || layout == "custom")
            return;
        layout = QStringLiteral("custom");
        fillLayouts();
    }

    // One of the layouts that come with the program: its panes at the right (pages to read) and under the
    // screen (terminals, files, logs: they need the width), each side's as tabs, the first one in front.
    void applyLayout(const QString &name)
    {
        QStringList right, under;
        if (name == "laptop")
            right << "laptop";
        else if (name == "appdev")
            under << "adb" << "files";
        else if (name == "driver")
            under << "console";
        else if (name == "kernel") {
            right << "debug";
            under << "console";
        } else if (name == "network") {
            right << "network";
        } else if (name == "graphics") {
            right << "graphics";
        } else if (name == "developer") {
            right << "machine" << "network" << "debug" << "graphics" << (isLaptop ? QStringList{"laptop"} : QStringList());
            under << "console" << "adb" << "files" << "logs";
        }
        for (QDockWidget *d : std::as_const(panes)) {
            d->setFloating(false);
            removeDockWidget(d);
        }
        // every pane has its place, also those that are not shown: opened from Tools it comes in there
        const auto place = [this](Qt::DockWidgetArea area, QStringList all, const QStringList &shown) {
            QDockWidget *last = nullptr;
            for (const QString &n : shown + all) {
                QDockWidget *d = byName.value(n);
                if (!d || dockWidgetArea(d) == area)
                    continue;
                addDockWidget(area, d);
                if (last)
                    tabifyDockWidget(last, d);
                last = d;
            }
            for (const QString &n : all)
                if (QDockWidget *d = byName.value(n))
                    d->setVisible(shown.contains(n));
        };
        QStringList below{"console", "adb"};
        for (int i = 1; i <= shellTabs; i++)        // (the shells added; closed ones too)
            below << QStringLiteral("adb%1").arg(i + 1);
        place(Qt::BottomDockWidgetArea, below << "files" << "logs", under);
        place(Qt::RightDockWidgetArea, {"machine", "network", "debug", "graphics", "laptop"}, right);
        if (apartAct->isChecked()) {
            int n = 0;
            for (const QString &p : right + under)
                popOut(byName[p], n++);
            return;
        }
        // (the sizes, and the tab in front, once the panes are in their places)
        QTimer::singleShot(0, this, [this, right, under] {
            const shell::Look l = shell::look();
            if (!under.isEmpty())
                resizeDocks({byName[under[0]]}, {qBound(l.px(180), height() * 32 / 100, l.px(420))}, Qt::Vertical);
            if (!right.isEmpty()) {
                resizeDocks({byName[right[0]]}, {qMin(l.px(440), width() * 42 / 100)}, Qt::Horizontal);
                byName[right[0]]->raise();
            }
            if (!under.isEmpty()) {
                byName[under[0]]->raise();
                front = under[0];
            }
        });
    }

    // A pane that is one of a group of tabs keeps its title bar under them: Pop out is there. The bars say
    // what their button does now, and a pane that is out is a window like any other.
    void tidyTitles()
    {
        for (QDockWidget *d : std::as_const(panes)) {
            static_cast<console::PaneTitle *>(d->titleBarWidget())->follow();
            if (!d->isFloating())
                continue;
            realWindow(d);
            // (the window's title alone: the dock's own is also its tab and its line under Tools)
            if (d->windowHandle())
                d->windowHandle()->setTitle(tr("%1 - %2 - Anthem").arg(d->windowTitle(), name));
        }
    }
    // Qt floats a pane as a tool window: always above the console, without a place in the task bar, on its
    // virtual desktop. Popped out it is to be a window of its own. (Not while it is being dragged: the drag
    // would end with the window it began in.)
    void realWindow(QDockWidget *d)
    {
        if (!d->isFloating() || d->windowType() == Qt::Window)
            return;
        if (QGuiApplication::mouseButtons() != Qt::NoButton) {
            QTimer::singleShot(120, d, [this, d] { realWindow(d); });
            return;
        }
        const bool was = std::exchange(settled, false), shown = d->isVisible();
        const QRect g = d->geometry();
        d->setWindowFlags(Qt::Window);
        d->setGeometry(g);
        d->winId();
        if (d->windowHandle())
            d->windowHandle()->setTransientParent(nullptr);
        if (shown)
            d->show();
        settled = was;
    }
    void tidySoon()
    {
        if (tidying)
            return;
        tidying = true;
        QTimer::singleShot(0, this, [this] {
            tidying = false;
            tidyTitles();
        });
    }

    void watch(QDockWidget *d)
    {
        connect(d, &QDockWidget::topLevelChanged, this, [this] { changedByHand(); tidySoon(); });
        connect(d, &QDockWidget::dockLocationChanged, this, [this] { changedByHand(); tidySoon(); });
        connect(d, &QDockWidget::visibilityChanged, this, [this] { tidySoon(); });
        // shown from View: back where it was when it was hidden (Qt keeps its place), and in
        // front there if that is a group of tabs
        connect(d->toggleViewAction(), &QAction::triggered, this, [this, d](bool on) {
            if (on && apartAct->isChecked())
                popOut(d, 0);
            else if (on)
                QTimer::singleShot(0, d, [d] { d->raise(); });
            changedByHand();
        });
        // (closed by its own button)
        connect(d->toggleViewAction(), &QAction::toggled, this, [this] { changedByHand(); });
    }

    // The pane a right click at `at` (the window's own coordinates) is on: a tab of a group of
    // tabs, or the group's strip beside its tabs (then the tab in front)
    QDockWidget *tabGroupAt(const QPoint &at)
    {
        auto *bar = qobject_cast<QTabBar *>(childAt(at));
        if (!bar || bar->parentWidget() != this || bar->count() == 0)
            return nullptr;
        int i = bar->tabAt(bar->mapFrom(this, at));
        if (i < 0)
            i = bar->currentIndex();
        // (Qt keeps each tab's panel in its data; else it is known by its title)
        const quintptr data = bar->tabData(i).value<quintptr>();
        for (QDockWidget *d : std::as_const(panes))
            if (quintptr(d) == data)
                return d;
        for (QDockWidget *d : std::as_const(panes))
            if (d->windowTitle() == bar->tabText(i) && !d->isFloating() && d->toggleViewAction()->isChecked())
                return d;
        return nullptr;
    }

    // A right click on a group of tabs: every pane with a tick where it is shown. Ticked here, a hidden
    // pane comes in as one more tab of that group; one shown elsewhere stays where it is, and unticked
    // it is hidden, as in View.
    void viewsMenu(QDockWidget *group, const QPoint &at)
    {
        QMenu m(this);
        m.setToolTipsVisible(true);
        for (QDockWidget *d : std::as_const(panes)) {
            if (!d->toggleViewAction()->isVisible())
                continue;
            QAction *a = m.addAction(d->windowTitle());
            a->setCheckable(true);
            a->setChecked(d->toggleViewAction()->isChecked());
            a->setToolTip(d->toggleViewAction()->toolTip());
            connect(a, &QAction::triggered, this, [this, d, group](bool on) {
                if (!on || group->isFloating()) {
                    d->toggleViewAction()->trigger();       // (hidden; or, beside a window of its own, back where it was)
                    return;
                }
                d->setFloating(false);
                tabifyDockWidget(group, d);
                d->show();
                QTimer::singleShot(0, d, [d] { d->raise(); });
                changedByHand();
            });
        }
        m.exec(at);
    }

    // A pane pulled out as a window of its own, or put back, from code. (A pane that is a tab
    // behind another is hidden by the tabs: Qt keeps it hidden when it becomes a window, so it
    // is shown again here, at a size and a place that can be seen.)
    void floatView(QDockWidget *d, bool on)
    {
        if (on) {
            popOut(d, 0);
        } else {
            d->setFloating(false);
            d->show();
            QTimer::singleShot(0, d, [d] { d->raise(); });
        }
        changedByHand();
    }
    // nth: of several popped out at once, so that they do not lie on each other
    void popOut(QDockWidget *d, int nth)
    {
        d->show();
        d->setFloating(true);
        QTimer::singleShot(0, d, [this, d, nth] {
            if (!d->isFloating())
                return;
            const shell::Look l = shell::look();
            const QRect all = QWidget::screen() ? QWidget::screen()->availableGeometry() : QRect(0, 0, 1280, 800);
            // (a pane's own hint is small where it scrolls: room enough to use it)
            const bool page = dynamic_cast<console::ToolPane *>(d->widget()) || d->widget() == laptopPane || d->widget() == machinePane;
            QSize size = (page ? QSize(l.px(460), l.px(520)) : QSize(l.px(760), l.px(460))).boundedTo(all.size() * 9 / 10);
            // beside the console where there is room, else over its corner
            const QRect here = frameGeometry();
            QPoint at = here.right() + size.width() + 8 < all.right() ? QPoint(here.right() + 8, here.top()) : here.topLeft() + QPoint(l.px(60), l.px(90));
            at += QPoint(l.px(44), l.px(56)) * nth;
            at.setX(qBound(all.left(), at.x(), all.right() - size.width()));
            at.setY(qBound(all.top(), at.y(), all.bottom() - size.height()));
            d->setGeometry(QRect(at, size));
            realWindow(d);
            d->show();
            d->raise();
        });
    }

    // ---- full screen: the guest's picture alone
    void fullScreen(bool on)
    {
        if (on == isFullScreen())
            return;
        if (on) {
            wasMaximized = isMaximized();
            asWindow = saveGeometry();
        }
        headBar->setVisible(!on);
        statusBar()->setVisible(!on);
        on ? showFullScreen() : wasMaximized ? showMaximized() : showNormal();
        fullAct->setText(on ? tr("Exit f&ull screen") : tr("F&ull screen"));
        leaveUntil = QDateTime::currentMSecsSinceEpoch() + 4000;
        on ? edge->start(150) : edge->stop();
        showLeave();
        if (on && pane->view()->live())
            pane->view()->takeKeyboard();
    }
    // the way out: for some seconds at first, then whenever the pointer is at the upper edge
    void showLeave()
    {
        const QPoint at = mapFromGlobal(QCursor::pos());
        const bool there = isFullScreen() && (QDateTime::currentMSecsSinceEpoch() < leaveUntil || (rect().contains(at) && at.y() < (leave->isVisible() ? leave->height() + 24 : 4)));
        if (there) {
            leave->adjustSize();
            leave->move((width() - leave->width()) / 2, 12);
            leave->raise();
        }
        leave->setVisible(there);
    }
    // (a display chosen makes a new view)
    void hook()
    {
        pane->view()->onFullScreen = [this] { fullAct->trigger(); };
    }

    void saveLayoutAs()
    {
        bool ok = false;
        const QString as = QInputDialog::getText(this, tr("Save layout as"), tr("Name:"),
                                                 QLineEdit::Normal, layout.startsWith("named:") ? layout.mid(6) : QString(), &ok).trimmed().remove('/');
        if (!ok || as.isEmpty())
            return;
        QSettings set;
        if (set.contains("layouts/" + as) && !sure(this, windowTitle(), tr("Replace the layout \"%1\"?").arg(as), tr("A layout with that name already exists."), tr("Replace it")))
            return;
        set.setValue("layouts/" + as, saveState(2));
        if (layout == "custom")
            custom = saveState(2);
        layout = "named:" + as;
        fillLayouts();
    }

    void deleteLayout(const QString &which)
    {
        if (!sure(this, windowTitle(), tr("Delete the layout \"%1\"?").arg(which), QString(), tr("Delete the layout")))
            return;
        QSettings().remove("layouts/" + which);
        if (layout == "named:" + which) {
            custom = saveState(2);
            layout = QStringLiteral("custom");
        }
        fillLayouts();
    }

    // what is kept with the machine of its window
    void keepLayout()
    {
        if (layoutFile.isEmpty())
            return;
        if (layout == "custom")
            custom = saveState(2);
        QSaveFile f(layoutFile);
        if (!f.open(QIODevice::WriteOnly))
            return;
        f.write(QJsonDocument(QJsonObject{{"layout", layout}, {"base", base}, {"laptop", isLaptop}, {"custom", QString::fromLatin1(custom.toBase64())},
                                          {"geometry", QString::fromLatin1((isFullScreen() ? asWindow : saveGeometry()).toBase64())}}).toJson());
        f.commit();
    }

    // ---- the machine

    void refresh()
    {
        if (busy)
            return;
        busy = true;
        const QByteArray i = id.toUtf8();
        async(this, [i] { return take(anthem_status_json(i.constData())); }, [this](const QJsonObject &s) {
            busy = false;
            if (s["ok"].toBool())
                showStatus(s);
            else if (s["error"].toString().contains(QLatin1String("there is no machine")))
                close();        // (deleted elsewhere: nothing left to look at)
        });
    }

    // something was done to the machine here: read again, here and in the launcher's list
    void done()
    {
        refresh();
        if (changed)
            changed();
    }

    void showStatus(const QJsonObject &s)
    {
        if (!s.isEmpty()) {
            name = s["name"].toString();
            stateWord = s["state"].toString();
        }
        state = shell::describe(stateWord, s, starting);
        setWindowTitle(name.isEmpty() ? tr("Anthem") : tr("%1 - Anthem").arg(name));
        if (name != titled) {
            titled = name;
            tidySoon();
        }
        const bool known = !s.isEmpty();
        const bool held = state.paused || stateWord == "panicked";
        startAct->setVisible(!state.on);
        startAct->setEnabled(known && !starting);
        startAct->setText(state.suspended ? tr("&Resume") : tr("&Start"));
        startAct->setToolTip(state.suspended ? tr("Restore the saved VM state") : tr("Power on"));
        const QString noSuspend = names::noSuspend(s);
        suspendAct->setEnabled((stateWord == "running" || stateWord == "paused" || stateWord == "panicked") && noSuspend.isEmpty());
        suspendAct->setToolTip(noSuspend.isEmpty() ? tr("Save the VM state to disk and end QEMU: no CPU and RAM used until it is resumed") : noSuspend);
        suspendAct->setVisible(state.on);
        pauseAct->setVisible(state.on);
        acpiAct->setVisible(state.on);
        resetAct->setVisible(state.on);
        pauseAct->setText(held ? tr("&Continue") : tr("&Pause"));
        pauseAct->setToolTip(held ? tr("Let the vCPUs run") : tr("Stop the vCPUs; the VM stays in RAM"));
        stopAct->setText(state.suspended ? tr("&Discard saved state…") : tr("&Power off…"));
        stopAct->setToolTip(state.suspended ? tr("Delete the saved VM state: the next start boots macOS") : tr("End QEMU, without asking the guest"));
        head->show(name, state, state.on || state.suspended);
        if (known && !std::exchange(focused, true)) {
            if (state.on)
                pane->view()->setFocus();
            else
                head->focusStart();
        }
        shotAct->setEnabled(pane->view()->live());
        pane->setStatus(s, state);
        // the panes: whether the machine runs is what they say while they are not connected
        consolePage->terminal->setRunning(state.on);
        if (adbPage)
            adbPage->setRunning(state.on);
        for (AdbPage *p : std::as_const(shells))
            p->setRunning(state.on);
        if (filesPage)
            filesPage->setRunning(state.on);
        if (known) {
            machinePane->show(s, state);
            networkPane->show(s, state);
            debugPane->show(s, state, held);
            graphicsPane->show(s, state);
            showLaptop(s["laptop"].isObject());
        }
        // the hardware in a line; a panic's first line instead of it, or that the host has too little CPU time for the VM
        const QString panic = state.on ? s["run"].toObject()["panic"].toObject()["line"].toString() : QString();
        if (known) {
            const QJsonObject set = s["settings"].toObject();
            QStringList hw{tr("%1 vCPUs").arg(set["cpus"].toString()), tr("%1 RAM").arg(names::size(set["memory"].toString())), names::adapter(s)};
            hw << (set["network"].toString() == "none" ? tr("No network") : tr("%1, %2").arg(names::choice("network", set["network"].toString()), names::choice("nic", set["nic"].toString())));
            const QString busy = state.on ? names::contention(s) : QString();
            if (!panic.isEmpty()) {
                stateLine->setText(tr("Kernel panic: %1").arg(panic));
                stateLine->setToolTip(panic);
            } else if (!busy.isEmpty()) {
                stateLine->setText(busy);
                stateLine->setToolTip(tr("Ready time: how long the vCPUs waited for a host CPU, of the time they had work, over the last 10 s. "
                                         "The guest can stand still for seconds. End other work on the host, or lower its priority."));
            } else {
                stateLine->setText(hw.join(QStringLiteral("      ")));
                stateLine->setToolTip(names::adapterWhy(s));
            }
        }
        sayKeys(keysAct->isChecked());
    }

    void start()
    {
        if (starting)
            return;
        starting = true;
        showStatus(QJsonObject());
        startMachine(this, id, [this](bool) {
            starting = false;
            done();
        });
    }

    void zoom(double z)
    {
        pane->setZoom(z);
        QSettings().setValue("window/zoom", z > 0 ? "1" : "fit");
    }

    // The screen as it is now, to a PNG file (the picture this window has of it: nothing is asked of the machine)
    void screenshot()
    {
        const QImage picture = pane->view()->image();
        if (picture.isNull())
            return;
        const QString folder = QSettings().value("window/screenshots", QStandardPaths::writableLocation(QStandardPaths::PicturesLocation)).toString();
        const QString suggested = QStringLiteral("%1/%2 %3.png").arg(folder, name.isEmpty() ? id : name, QDateTime::currentDateTime().toString(QStringLiteral("yyyy-MM-dd HH.mm.ss")));
        const QString file = QFileDialog::getSaveFileName(this, tr("Save screenshot"), suggested, tr("PNG images (*.png)"));
        if (file.isEmpty())
            return;
        QSettings().setValue("window/screenshots", QFileInfo(file).absolutePath());
        if (picture.save(file, "PNG"))
            statusBar()->showMessage(tr("Saved to %1").arg(QDir::toNativeSeparators(file)), 5000);
        else
            QMessageBox::warning(this, tr("Anthem"), tr("Cannot write the screenshot to %1.").arg(QDir::toNativeSeparators(file)));
    }

    void sayKeys(bool here)
    {
        QSignalBlocker b(keysAct);
        keysAct->setChecked(here);
        const QString words = here ? tr("%1 releases the keyboard").arg(ScreenView::wayOut()) : pane->view()->live() ? tr("Click inside the console to send keyboard input") : QString();
        if (words != keysLine->text())
            keysLine->setText(words);
    }

    QString id, name, stateWord;
    shell::State state;
    std::function<void()> changed;
    std::function<void(const QString &)> openSettings;
    ScreenPane *pane;
    console::Header *head;
    QToolBar *headBar;
    QString titled;             // (the name the popped-out windows show)
    bool focused = false;       // (the keyboard has its first place)
    DisplayChooser *displays;
    QAction *startAct, *pauseAct, *suspendAct, *acpiAct, *resetAct, *stopAct, *shotAct, *fitAct, *oneAct, *keysAct, *fullAct, *settingsAct, *apartAct;
    QMenu *powerMenu = nullptr;
    QByteArray asWindow;                            // its size and place before full screen
    shell::OneLine *stateLine;
    QLabel *keysLine;
    QPushButton *leave;                         // full screen: the way out
    QTimer *edge;
    qint64 leaveUntil = 0;
    bool wasMaximized = false;
    bool busy = false, starting = false;

    // the panes
    QList<QDockWidget *> panes;
    QHash<QString, QDockWidget *> byName;
    QHash<QString, TerminalView *> termOf;      // the panes that are terminals
    SerialPage *consolePage = nullptr;
    AdbPage *adbPage = nullptr;                 // (none: the machine has no adb)
    QList<AdbPage *> shells;                    // the shells added in tabs of their own
    FilesPage *filesPage = nullptr;
    LogView *logView = nullptr;
    MachinePane *machinePane = nullptr;
    LaptopPane *laptopPane = nullptr;
    bool isLaptop = false;                      // the machine has laptop mode: that pane is there
    console::NetworkPane *networkPane = nullptr;
    console::DebugPane *debugPane = nullptr;
    console::GraphicsPane *graphicsPane = nullptr;
    int shellTabs = 0;
    QString front;                              // the pane last come to the front

    // their arrangement
    QMenu *layoutMenu, *toolsMenu;
    QAction *panesEnd;                          // in toolsMenu: the panes come before it
    QString layout, layoutName;                 // one of comesWith(), "developer", "custom" or "named:NAME"
    QString base;                               // the one of ours last chosen: what the machine's own began as
    QByteArray custom;                          // this machine's own arrangement (saveState)
    QString layoutFile;                         // ... kept in this file of its folder
    bool settled = false;                       // the panes are in their places: what changes now is changed by hand
    bool tidying = false;
};
