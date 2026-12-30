// A machine's screen as a part of a window (ScreenPane: the live picture, the choice among its
// displays, what is said while there is no picture), and the machine's own window (MachineWindow):
// the screen in its middle and panes around it - the kernel's console, a root shell through adb,
// the guest's files beside this computer's, the logs, the machine's state, a laptop's battery and lid
// (laptop.h) - each of which can be
// shown, hidden, put elsewhere, made a tab of another or a window of its own. Three arrangements
// come with the program, any other can be saved under a name, and each machine's window comes
// back as it was left (window-layout.json in the machine's folder). A small toolbar: Start, Pause,
// Stop, a picture of the screen to a file, the picture's size, whether the keys go to the machine.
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

// The screen of one machine: one of its displays at a time (ScreenView), in a frame that scrolls
// where the picture is shown larger than there is room for.
class ScreenPane : public QScrollArea
{
public:
    std::function<void(bool)> onKeyboard;       // the keys go to the machine from now on, or no longer
    std::function<void()> onDisplays;           // the machine's displays are others now (how many, or which is shown)

    explicit ScreenPane(const QString &id, QWidget *parent = nullptr) : QScrollArea(parent), id(id)
    {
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

private:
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
        say();
        if (keys)
            screen->takeKeyboard();
    }
    void say() { screen->setNote(on ? tr("Waiting for the machine's display") : tr("The machine is off")); }

    QString id;
    ScreenView *screen = nullptr;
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
        setToolTip(tr("Which of the machine's displays is shown"));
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
        // (in a toolbar the box is shown through an action of the toolbar's)
        if (shownBy)
            shownBy->setVisible(pane->displayCount() > 1);
    }
    QAction *shownBy = nullptr;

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
    return QObject::tr("No adb: the setting \"adb over a VirtIO console\" is off.");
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
        v->setContentsMargins(12, 10, 12, 10);
        v->setSpacing(8);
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
        rows = new QVBoxLayout;
        rows->setSpacing(6);
        v->addLayout(rows);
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
        what->setText(set.isEmpty() ? QString() : tr("%1 processors · %2 memory").arg(set["cpus"].toString(), set["memory"].toString()));
        const QJsonObject p = run["panic"].toObject();
        panic->setVisible(st.on && !p.isEmpty());
        if (!p.isEmpty())
            panic->setText(tr("The kernel panicked at %1:\n%2").arg(QDateTime::fromSecsSinceEpoch(qint64(p["at"].toDouble())).toString(QStringLiteral("HH:mm:ss")), p["line"].toString()));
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
            for (const auto &[key, name] : {std::pair<const char *, QString>{"qmp", tr("QMP")}, {"vnc", tr("Display")}, {"serial", tr("Console")}, {"gdb", tr("gdb")}})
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
            now << QStringList{tr("Last started"), last.isEmpty() ? tr("never") : last};
        }
        note->setText(hasAdb ? tr("adb has no authentication (127.0.0.1 only).") : QString());
        note->setVisible(hasAdb);
        if (now == had)
            return;
        had = now;
        while (QLayoutItem *it = rows->takeAt(0)) {
            if (it->layout())
                while (QLayoutItem *in = it->layout()->takeAt(0)) {
                    if (in->widget())
                        in->widget()->deleteLater();
                    delete in;
                }
            delete it;
        }
        int names = 0;
        for (const QStringList &r : std::as_const(now))
            names = qMax(names, fontMetrics().horizontalAdvance(r[0]) + 6);
        for (const QStringList &r : std::as_const(now)) {
            const QString how = r.value(2);
            auto *h = new QHBoxLayout;
            h->setSpacing(10);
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
                if (r[1].startsWith('/'))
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
            rows->addLayout(h);
        }
    }

private:
    QLabel *pill, *panic, *note;
    shell::OneLine *what;
    QVBoxLayout *rows;
    QList<QStringList> had;
};

class MachineWindow : public QMainWindow
{
public:
    // changed: something was done to the machine here (the launcher's list is to be read again)
    MachineWindow(const QString &id, std::function<void()> changed) : id(id), changed(std::move(changed))
    {
        setAttribute(Qt::WA_DeleteOnClose);
        setWindowTitle(tr("Anthem"));
        resize(1360, 900);
        setDockNestingEnabled(true);
        setDockOptions(QMainWindow::AnimatedDocks | QMainWindow::AllowNestedDocks | QMainWindow::AllowTabbedDocks | QMainWindow::GroupedDragging);
        // (the panes under the screen as wide as the window; one beside the screen as high as the screen)
        setCorner(Qt::BottomRightCorner, Qt::BottomDockWidgetArea);
        setCorner(Qt::BottomLeftCorner, Qt::BottomDockWidgetArea);

        startAct = new QAction(themed("media-playback-start", QStyle::SP_MediaPlay), tr("&Start"), this);
        startAct->setToolTip(tr("Switch the machine on"));
        pauseAct = new QAction(themed("media-playback-pause", QStyle::SP_MediaPause), tr("&Pause"), this);
        stopAct = new QAction(themed("media-playback-stop", QStyle::SP_MediaStop), tr("S&top…"), this);
        stopAct->setToolTip(tr("Switch the machine off, as by pulling its plug"));
        suspendAct = new QAction(themed("system-suspend", QStyle::SP_DialogSaveButton), tr("S&uspend"), this);
        suspendAct->setToolTip(tr("Save the guest's whole state and end its QEMU: no processor and no memory taken. Resume brings it back where it was"));
        shotAct = new QAction(themed("camera-photo", QStyle::SP_DialogSaveButton), tr("Sc&reenshot…"), this);
        shotAct->setToolTip(tr("Save the screen as it is now to a picture file"));
        fitAct = new QAction(themed("zoom-fit-best", QStyle::SP_TitleBarMaxButton), tr("&Fit"), this);
        fitAct->setToolTip(tr("The screen as large as its place allows"));
        fitAct->setCheckable(true);
        oneAct = new QAction(themed("zoom-original", QStyle::SP_TitleBarNormalButton), tr("&1:1"), this);
        oneAct->setToolTip(tr("One pixel of the window for each pixel of the screen"));
        oneAct->setCheckable(true);
        auto *sizes = new QActionGroup(this);
        sizes->addAction(fitAct);
        sizes->addAction(oneAct);
        keysAct = new QAction(themed("input-keyboard", QStyle::SP_ComputerIcon), tr("&Grab keyboard"), this);
        keysAct->setCheckable(true);
        keysAct->setToolTip(tr("Every key to the machine's screen; %1 gives the keyboard back").arg(ScreenView::wayOut()));

        pane = new ScreenPane(id);
        setCentralWidget(pane);
        const bool one = QSettings().value("window/zoom").toString() == "1";
        (one ? oneAct : fitAct)->setChecked(true);
        pane->setZoom(one ? 1 : 0);

        auto *mm = menuBar()->addMenu(tr("&Machine"));
        mm->addActions({startAct, pauseAct, suspendAct, stopAct});
        mm->addSeparator();
        mm->addAction(shotAct);
        mm->addSeparator();
        connect(mm->addAction(tr("&Close window")), &QAction::triggered, this, &QWidget::close);
        auto *vm = menuBar()->addMenu(tr("&View"));
        layoutMenu = vm->addMenu(tr("&Layout"));
        layoutMenu->setToolTipsVisible(true);
        panelMenu = vm->addMenu(tr("&Panes"));
        panelMenu->setToolTipsVisible(true);
        vm->addSeparator();
        vm->addActions({fitAct, oneAct});
        vm->addSeparator();
        vm->addAction(keysAct);

        auto *bar = addToolBar(tr("Machine"));
        bar->setObjectName("machine-bar");
        bar->setMovable(false);
        bar->setToolButtonStyle(Qt::ToolButtonTextBesideIcon);
        bar->addActions({startAct, pauseAct, suspendAct, stopAct});
        bar->addSeparator();
        bar->addAction(shotAct);
        bar->addSeparator();
        bar->addActions({fitAct, oneAct});
        bar->addSeparator();
        bar->addAction(keysAct);
        displays = new DisplayChooser(pane);
        bar->addSeparator();
        displays->shownBy = bar->addWidget(displays);
        displays->follow();
        // the arrangements, one click away
        auto *spring = new QWidget;
        spring->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Preferred);
        bar->addWidget(spring);
        layoutButton = new QToolButton;
        layoutButton->setPopupMode(QToolButton::InstantPopup);
        layoutButton->setMenu(layoutMenu);
        layoutButton->setToolTip(tr("Which panes are around the screen, and where"));
        bar->addWidget(layoutButton);

        stateLine = new QLabel;
        statusBar()->addWidget(stateLine, 1);
        keysLine = new QLabel;
        statusBar()->addPermanentWidget(keysLine);
        sayKeys(false);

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
        pane->onDisplays = [this] { displays->follow(); };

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
        laptopNew = !kept["laptop"].toBool();
        // (a window not seen before: with everything around the screen - what there is to find is in view)
        chooseLayout(kept["layout"].toString(QStringLiteral("developer")));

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

    // For pictures and tests. Of the window: "page NAME"; "layout screen|console|developer|custom|named:NAME",
    // "layout save NAME"; "panel NAME on|off|float|dock|tab OTHER"; "keep" (what the window keeps with the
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
        } else if (what == "closewindow") {
            close();
        } else if (what == "grab") {
            grab().save(arg);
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
        keepLayout();
        if (consolePage)
            consolePage->detach();
        e->accept();
    }

    void resizeEvent(QResizeEvent *e) override
    {
        QMainWindow::resizeEvent(e);
        changedByHand();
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
        panelMenu->addAction(d->toggleViewAction());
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
        addPane("console", tr("Console"), consolePage, tr("The kernel's serial console"));
        // a root shell in the guest through its adb daemon: connected when asked, not by itself
        if (adb) {
            adbPage = new AdbPage(id);
            adbPage->openTab = [this] { addShellTab(); };
            termOf.insert("adb", adbPage->terminal);
        }
        addPane("adb", tr("adb"), adb ? static_cast<QWidget *>(adbPage) : paneNote(noAdbWords()), tr("A root shell in the guest"));
        // the guest's files beside this computer's, over the same connection as the adb pane's shell
        if (adb) {
            filesPage = new FilesPage(id);
            filesPage->setMinimumHeight(220);
        }
        addPane("files", tr("Files"), adb ? static_cast<QWidget *>(filesPage) : paneNote(noAdbWords()), tr("This computer's files beside the guest's"));
        // the machine's logs, as the launcher's Logs tab shows them; read when the pane comes to the front, and followed there
        logView = new LogView;
        logView->running = [this] { return state.on; };
        addPane("logs", tr("Logs"), shell::framed(logView), tr("The kernel's console, QEMU, the last start"));
        machinePane = new MachinePane;
        addPane("machine", tr("Machine"), machinePane, tr("State, adb, sockets"));
        // a laptop's battery, lid and the rest: there only for a machine with laptop mode (showLaptop)
        laptopPane = new LaptopPane(id);
        laptopPane->onLid = [this](bool closed) { pane->setShut(closed && state.on); };
        laptopPane->onBright = [this](int percent) { pane->setBright(state.on ? percent : 100); };
        addPane("laptop", tr("Laptop"), laptopPane, tr("Battery, power adapter, lid, brightness, touchpad"));
    }

    // Beside the machine's state, in front of it; or not there at all, for a machine that is no laptop
    void placeLaptop()
    {
        QDockWidget *d = byName["laptop"], *machine = byName["machine"];
        d->setFloating(false);
        if (!isLaptop)
            return d->hide();
        addDockWidget(Qt::RightDockWidgetArea, d);
        if (dockWidgetArea(machine) == Qt::RightDockWidgetArea && !machine->isFloating() && !machine->isHidden())
            tabifyDockWidget(machine, d);
        d->show();
        QTimer::singleShot(0, d, [this, d] {
            resizeDocks({d}, {qBound(300, width() * 26 / 100, 400)}, Qt::Horizontal);
            d->raise();
        });
    }
    // laptop mode was switched on or off, as the machine's status has it
    void showLaptop(bool on)
    {
        byName["laptop"]->toggleViewAction()->setVisible(on);
        if (on == isLaptop)
            return;
        isLaptop = on;
        if (layout == "screen")
            return;
        const bool was = std::exchange(settled, false);
        placeLaptop();
        QTimer::singleShot(400, this, [this, was] { settled = settled || was; });
    }

    // One more shell through the adb daemon, in a pane of its own ("adb 2", "adb 3", ...) that can be closed:
    // its own stream on the connection the adb pane keeps. A terminal has one shell.
    void addShellTab()
    {
        auto *p = new AdbPage(id, true);
        p->openTab = [this] { addShellTab(); };
        p->setRunning(state.on);
        const QString key = QStringLiteral("adb%1").arg(++shellTabs + 1);
        QDockWidget *d = addPane(key, tr("adb %1").arg(shellTabs + 1), p, tr("Another root shell through the guest's adb daemon"));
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
        entry("screen", tr("Screen only"), tr("The machine's screen, and nothing around it"));
        entry("console", tr("Screen and console"), tr("The kernel's console under the screen"));
        entry("developer", tr("Developer"), tr("Console, adb, files and logs under the screen; the machine's state beside it"));
        if (layout == "custom" || !custom.isEmpty())
            entry("custom", tr("Custom"), tr("This machine's own arrangement"));
        QSettings set;
        set.beginGroup("layouts");
        const QStringList names = set.childKeys();
        set.endGroup();
        if (!names.isEmpty())
            layoutMenu->addSeparator();
        for (const QString &n : names)
            entry("named:" + n, n, tr("A saved layout, there in every machine's window"));
        layoutMenu->addSeparator();
        auto *save = layoutMenu->addAction(tr("Save as…"));
        save->setToolTip(tr("For every machine's window"));
        connect(save, &QAction::triggered, this, [this] { saveLayoutAs(); });
        if (!names.isEmpty()) {
            QMenu *del = layoutMenu->addMenu(tr("Delete"));
            for (const QString &n : names)
                connect(del->addAction(n), &QAction::triggered, this, [this, n] { deleteLayout(n); });
        }
        layoutButton->setText(tr("Layout: %1").arg(shown));
    }

    // Choose a layout: one that comes with the program, this machine's own, or a saved one
    // ("named:NAME": for every machine's window)
    void chooseLayout(QString key)
    {
        if (layout == "custom" && settled)
            custom = saveState(2);      // (kept for coming back to)
        settled = false;
        const auto ours = [](const QString &k) { return k == "screen" || k == "console" || k == "developer"; };
        if (key.startsWith("named:")) {
            const QByteArray kept = QSettings().value("layouts/" + key.mid(6)).toByteArray();
            if (kept.isEmpty() || !restoreState(kept, 2))
                key = QStringLiteral("developer");
        } else if (key == "custom") {
            if (custom.isEmpty() || !restoreState(custom, 2))
                key = QStringLiteral("developer");
        } else if (!ours(key)) {
            key = QStringLiteral("developer");
        }
        if (ours(key))
            applyLayout(key);
        // (an arrangement kept without the Laptop pane, or of a machine that is another kind than this one)
        else if (!isLaptop || laptopNew)
            placeLaptop();
        laptopNew = false;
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

    // One of the layouts: which panes there are and where. "screen": the screen alone; "console": with the
    // console under it; "developer": the console, adb, the files and the logs under it as tabs, the machine's
    // state at the right.
    void applyLayout(const QString &name)
    {
        const bool all = name == "developer", some = name != "screen";
        for (QDockWidget *d : std::as_const(panes)) {
            d->setFloating(false);
            removeDockWidget(d);
        }
        QDockWidget *console = byName["console"], *adb = byName["adb"], *logs = byName["logs"], *files = byName["files"], *machine = byName["machine"], *laptop = byName["laptop"];
        addDockWidget(Qt::BottomDockWidgetArea, console);
        addDockWidget(Qt::BottomDockWidgetArea, adb);
        tabifyDockWidget(console, adb);
        QDockWidget *last = adb;
        for (QDockWidget *d : std::as_const(panes))
            if (d->objectName().startsWith("pane-adb") && d != adb) {      // (the shells added)
                addDockWidget(Qt::BottomDockWidgetArea, d);
                tabifyDockWidget(last, d);
                last = d;
            }
        // (the files' two sides need the width: with the terminals under the screen, not beside it)
        addDockWidget(Qt::BottomDockWidgetArea, files);
        tabifyDockWidget(last, files);
        addDockWidget(Qt::BottomDockWidgetArea, logs);
        tabifyDockWidget(files, logs);
        addDockWidget(Qt::RightDockWidgetArea, machine);
        for (QDockWidget *d : std::as_const(panes))
            d->setVisible(d != laptop && (all || (some && d == console)));
        if (all)
            placeLaptop();
        // (the sizes, and the tab in front, once the panes are in their places)
        QTimer::singleShot(0, this, [this, all, some, console, machine] {
            const int w = width(), h = height();
            if (some)
                resizeDocks({console}, {h * (all ? 42 : 34) / 100}, Qt::Vertical);
            if (all)
                resizeDocks({machine}, {qBound(260, w * 24 / 100, 380)}, Qt::Horizontal);
            console->raise();
            front = QStringLiteral("console");
        });
    }

    // A pane that is one of a group of tabs has its tab for a title, and no title bar under the
    // tabs as well; it is dragged by its tab, and closed in View or a right click's menu. Alone in its
    // place, or a window of its own, it has the title bar (with the buttons to pull it out and to
    // close it; a double click on it puts a window back).
    void tidyTitles()
    {
        for (QDockWidget *d : std::as_const(panes)) {
            bool tab = false;
            if (!d->isFloating())
                for (QDockWidget *o : tabifiedDockWidgets(d))
                    tab = tab || o->toggleViewAction()->isChecked();
            QWidget *bar = d->titleBarWidget();
            if (tab == (bar != nullptr))
                continue;
            d->setTitleBarWidget(tab ? new QWidget(d) : nullptr);
            delete bar;
        }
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
            if (on)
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
        d->show();
        d->setFloating(on);
        changedByHand();
        if (!on)
            return;
        QTimer::singleShot(0, d, [this, d] {
            if (!d->isFloating())
                return;
            const QRect all = QWidget::screen() ? QWidget::screen()->availableGeometry() : QRect(0, 0, 1280, 800);
            QRect g = d->geometry();
            // (a pane's own hint is small where it scrolls: room enough to use it)
            g.setSize(g.size().expandedTo(d->sizeHint()).expandedTo(QSize(640, 460)).boundedTo(all.size()));
            if (!all.contains(g.topLeft()) || !all.intersects(g))
                g.moveTopLeft(geometry().topLeft() + QPoint(60, 90));
            d->setGeometry(g);
            d->show();
            d->raise();
        });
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
        f.write(QJsonDocument(QJsonObject{{"layout", layout}, {"laptop", isLaptop}, {"custom", QString::fromLatin1(custom.toBase64())},
                                          {"geometry", QString::fromLatin1(saveGeometry().toBase64())}}).toJson());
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
        const bool known = !s.isEmpty();
        const bool held = state.paused || stateWord == "panicked";
        startAct->setVisible(!state.on);
        startAct->setEnabled(known && !starting);
        startAct->setText(state.suspended ? tr("&Resume") : tr("&Start"));
        suspendAct->setVisible(state.on);
        suspendAct->setEnabled(stateWord == "running" || stateWord == "paused" || stateWord == "panicked");
        pauseAct->setVisible(state.on);
        pauseAct->setText(held ? tr("&Resume") : tr("&Pause"));
        pauseAct->setIcon(held ? themed("media-playback-start", QStyle::SP_MediaPlay) : themed("media-playback-pause", QStyle::SP_MediaPause));
        pauseAct->setToolTip(held ? tr("Let the guest go on") : tr("Hold the guest still"));
        stopAct->setVisible(state.on || state.suspended);
        stopAct->setText(state.suspended ? tr("&Discard saved state…") : tr("S&top…"));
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
            showLaptop(s["laptop"].isObject());
        }
        // the state, and a panic's first line beside it
        const QString panic = s["run"].toObject()["panic"].toObject()["line"].toString();
        stateLine->setText(panic.isEmpty() || !state.on ? state.pill : QStringLiteral("%1: %2").arg(state.pill, panic));
        stateLine->setToolTip(panic);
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
        const QString file = QFileDialog::getSaveFileName(this, tr("Save the screen"), suggested, tr("PNG pictures (*.png)"));
        if (file.isEmpty())
            return;
        QSettings().setValue("window/screenshots", QFileInfo(file).absolutePath());
        if (picture.save(file, "PNG"))
            statusBar()->showMessage(tr("Saved %1").arg(QDir::toNativeSeparators(file)), 5000);
        else
            QMessageBox::warning(this, tr("Anthem"), tr("The picture could not be written to %1.").arg(QDir::toNativeSeparators(file)));
    }

    void sayKeys(bool here)
    {
        QSignalBlocker b(keysAct);
        keysAct->setChecked(here);
        // (said only while there is something to do about it)
        keysLine->setText(here ? tr("%1 gives the keyboard back").arg(ScreenView::wayOut()) : QString());
    }

    QString id, name, stateWord;
    shell::State state;
    std::function<void()> changed;
    ScreenPane *pane;
    DisplayChooser *displays;
    QAction *startAct, *pauseAct, *suspendAct, *stopAct, *shotAct, *fitAct, *oneAct, *keysAct;
    QLabel *stateLine, *keysLine;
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
    bool laptopNew = false;                     // ... which the arrangement kept for this machine does not know
    int shellTabs = 0;
    QString front;                              // the pane last come to the front

    // their arrangement
    QMenu *layoutMenu, *panelMenu;
    QToolButton *layoutButton;
    QString layout;                             // "screen", "console", "developer", "custom" or "named:NAME"
    QByteArray custom;                          // this machine's own arrangement (saveState)
    QString layoutFile;                         // ... kept in this file of its folder
    bool settled = false;                       // the panes are in their places: what changes now is changed by hand
    bool tidying = false;
};
