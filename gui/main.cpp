// Anthem's window: macOS virtual machines on QEMU with KVM. A launcher window with the machines,
// and for each machine a window of its own with its screen. Everything that knows about machines
// is in the Rust library (host/core) behind host/ffi.
//
// The launcher's frame, the single launcher for a work folder, the requests handed to it
// (--show, --start) and the picture-taking modes (--selftest...) are scribbler's (same author,
// GPL-2.0-or-later).
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <thread>
#include "widgets.h"
#include "env.h"
#include "shell.h"
#include "appearance.h"
#include "actions.h"
#include "quit.h"
#include "overview.h"
#include "settings.h"
#include "logview.h"
#include "newmachine.h"
#include "machinewindow.h"
#include "wizard.h"
#include "icon.h"

// ANTHEM_STATUS_FIXTURE=FILE.json, for the self-test's pictures of what cannot be had on demand (a kernel
// panic): an object laid over every machine's status - its members replace the status's, those of its "run"
// are added to the status's "run" - and its "state" over every machine's in the list.
static QJsonObject statusFixture()
{
    static const QJsonObject f = [] {
        QFile file(envValue("STATUS_FIXTURE"));
        if (!envSet("STATUS_FIXTURE") || !file.open(QIODevice::ReadOnly))
            return QJsonObject();
        return QJsonDocument::fromJson(file.readAll()).object();
    }();
    return f;
}
static QJsonObject withFixture(QJsonObject s)
{
    const QJsonObject f = statusFixture();
    for (auto it = f.begin(); it != f.end(); ++it) {
        if (it.key() == QLatin1String("run")) {
            QJsonObject run = s["run"].toObject();
            const QJsonObject more = it.value().toObject();
            for (auto m = more.begin(); m != more.end(); ++m)
                run[m.key()] = m.value();
            s["run"] = run;
        } else {
            s[it.key()] = it.value();
        }
    }
    return s;
}

// ---------------------------------------------------------------------------------------------
// Preferences: the program's own settings, kept on this computer

class PreferencesDialog : public QDialog
{
public:
    explicit PreferencesDialog(QWidget *parent) : QDialog(parent)
    {
        setWindowTitle(tr("Preferences"));
        auto *l = new QVBoxLayout(this);

        // light or dark: the desktop's, or a set of the program's own (appearance.h); every open window follows at once
        auto *looks = section(l, tr("Appearance"));
        auto *scheme = new QComboBox;
        scheme->setObjectName("appearance");
        scheme->addItem(tr("Follow the system"), "system");
        scheme->addItem(tr("Light"), "light");
        scheme->addItem(tr("Dark"), "dark");
        appearance::Controller *ap = appearance::Controller::get();
        scheme->setCurrentIndex(qMax(0, scheme->findData(appearance::modeName(ap->mode()))));
        looks->addRow(tr("Colours:"), scheme);
        auto *shown = note(looks, QString());
        // (said only where this run's colours are not the kept choice)
        auto say = [shown, ap] {
            shown->setText(ap->oneOffSource().isEmpty() ? QString() : tr("Set by %1 for this run.").arg(ap->oneOffSource()));
            shown->setVisible(!shown->text().isEmpty());
        };
        say();
        ap->onApplied = say;
        connect(this, &QObject::destroyed, ap, [ap] { ap->onApplied = nullptr; });
        connect(scheme, &QComboBox::currentIndexChanged, this, [scheme, ap, say] {
            appearance::Mode m = appearance::Mode::System;
            appearance::parseMode(scheme->currentData().toString(), &m);
            ap->choose(m);
            say();
        });

        // the keys while a machine's screen has the keyboard (widgets.h ScreenView)
        auto *keys = section(l, tr("Machines' screens"));
        auto *desktopKeys = new QCheckBox(tr("Send the desktop's own shortcuts to the machine too"));
        desktopKeys->setObjectName("desktop-keys");
        desktopKeys->setChecked(ScreenView::takesDesktopKeys());
        keys->addRow(desktopKeys);
        desktopKeys->setToolTip(tr("Super and Alt+Tab too, where the desktop allows it"));
        note(keys, tr("%1 gives the keyboard back.").arg(ScreenView::wayOut()));
        connect(desktopKeys, &QCheckBox::toggled, this, [](bool on) { ScreenView::setTakesDesktopKeys(on); });

        // the kernel's console in a machine's window and in the launcher's tab: attached when asked, or when its tab is opened
        auto *ports = section(l, tr("Machines' consoles"));
        auto *autoAttach = new QCheckBox(tr("Attach the console when its tab or pane is opened"));
        autoAttach->setObjectName("terminal-attach-on-open");
        autoAttach->setChecked(QSettings().value("preferences/terminal-attach-on-open", false).toBool());
        ports->addRow(autoAttach);
        autoAttach->setToolTip(tr("The console serves one program at a time: attached, anthem console and scripts cannot have it"));
        connect(autoAttach, &QCheckBox::toggled, this, [](bool on) { QSettings().setValue("preferences/terminal-attach-on-open", on); });

        // what becomes of the running machines when the launcher quits (quit.h); "Always do this" in its question sets it too
        auto *quit = section(l, tr("Quitting Anthem"));
        auto *onQuit = new QComboBox;
        onQuit->setObjectName("on-quit");
        onQuit->addItem(tr("Ask"), int(quitting::Choice::Ask));
        onQuit->addItem(tr("Leave them running"), int(quitting::Choice::Leave));
        onQuit->addItem(tr("Switch them off"), int(quitting::Choice::Stop));
        onQuit->setCurrentIndex(qMax(0, onQuit->findData(int(quitting::remembered()))));
        quit->addRow(tr("Machines still running:"), onQuit);
        onQuit->setToolTip(tr("With nobody to ask (the session ends, SIGTERM), Ask leaves them running"));
        connect(onQuit, &QComboBox::currentIndexChanged, this, [onQuit] { quitting::remember(quitting::Choice(onQuit->currentData().toInt())); });

        l->addStretch(1);
        auto *bb = new QDialogButtonBox(QDialogButtonBox::Close);
        connect(bb, &QDialogButtonBox::rejected, this, &QDialog::accept);
        l->addWidget(bb);
        // (as high as its notes are at this width: a dialog is not asked how high its wrapped lines come out)
        setMinimumWidth(480);
        resize(560, l->totalHeightForWidth(560));
    }

private:
    // a titled section of the dialog, its settings in a form
    static QFormLayout *section(QVBoxLayout *l, const QString &title)
    {
        auto *box = new QGroupBox(title);
        auto *form = new QFormLayout(box);
        l->addWidget(box);
        return form;
    }
    // a section's small print
    static QLabel *note(QFormLayout *form, const QString &text)
    {
        auto *n = new QLabel(text);
        n->setWordWrap(true);
        n->setEnabled(false);
        form->addRow(n);
        return n;
    }
};

// ---------------------------------------------------------------------------------------------
// The launcher

class Manager : public QMainWindow
{
public:
    Manager()
    {
        setWindowTitle(tr("Anthem"));
        resize(1180, 760);

        newAct = new QAction(themed("list-add", QStyle::SP_FileDialogNewFolder), tr("&New machine…"), this);
        newAct->setShortcut(QKeySequence::New);
        newAct->setToolTip(tr("Create a machine from a system disk and a stick"));
        startAct = new QAction(themed("media-playback-start", QStyle::SP_MediaPlay), tr("&Start"), this);
        startAct->setShortcut(QKeySequence(tr("Ctrl+R")));
        startAct->setToolTip(tr("Switch the machine on: it keeps running in the background"));
        pauseAct = new QAction(themed("media-playback-pause", QStyle::SP_MediaPause), tr("&Pause"), this);
        stopAct = new QAction(themed("media-playback-stop", QStyle::SP_MediaStop), tr("S&top…"), this);
        stopAct->setToolTip(tr("Switch the machine off, as by pulling its plug"));
        suspendAct = new QAction(themed("system-suspend", QStyle::SP_DialogSaveButton), tr("S&uspend"), this);
        suspendAct->setToolTip(tr("Save the guest's whole state to the machine's folder and end its QEMU: no processor and no memory taken. Resume brings it back where it was"));
        showAct = new QAction(themed("video-display", QStyle::SP_ComputerIcon), tr("&Open window"), this);
        showAct->setShortcut(QKeySequence(tr("Ctrl+O")));
        showAct->setToolTip(tr("The machine's own window, with its screen"));
        renameAct = new QAction(tr("Re&name…"), this);
        renameAct->setShortcut(QKeySequence(Qt::Key_F2));
        removeAct = new QAction(themed("edit-delete", QStyle::SP_TrashIcon), tr("&Delete…"), this);
        connect(newAct, &QAction::triggered, this, [this] { newMachine(); });
        connect(startAct, &QAction::triggered, this, [this] { start(); });
        connect(pauseAct, &QAction::triggered, this, [this] { pauseMachine(this, current, !held(), [this] { refreshList(); refreshStatus(); }); });
        connect(stopAct, &QAction::triggered, this, [this] {
            if (state.suspended)
                discardMachine(this, current, currentName, [this] { refreshList(); refreshStatus(); });
            else
                stopMachine(this, current, currentName, [this] { refreshList(); refreshStatus(); });
        });
        connect(suspendAct, &QAction::triggered, this, [this] {
            statusBar()->showMessage(tr("Suspending \"%1\"…").arg(currentName));
            suspendMachine(this, current, [this] { statusBar()->clearMessage(); refreshList(); refreshStatus(); });
        });
        connect(showAct, &QAction::triggered, this, [this] { openWindow(current); });
        connect(renameAct, &QAction::triggered, this, [this] { renameMachine(); });
        connect(removeAct, &QAction::triggered, this, [this] { removeMachine(); });
        // (the line at the bottom is there only while it says something: a machine being started)
        statusBar()->setSizeGripEnabled(false);
        statusBar()->hide();
        connect(statusBar(), &QStatusBar::messageChanged, this, [this](const QString &m) { statusBar()->setVisible(!m.isEmpty()); });

        auto *file = menuBar()->addMenu(tr("&File"));
        file->addAction(newAct);
        // set-up, step by step (wizard.h): also when there are machines
        setupAct = file->addAction(tr("&Set up macOS…"));
        setupAct->setToolTip(tr("From nothing to a system disk"));
        connect(setupAct, &QAction::triggered, this, [this] { wiz->begin(); });
        file->addSeparator();
        auto *prefs = file->addAction(themed("preferences-system", QStyle::SP_FileDialogDetailedView), tr("&Preferences…"));
        prefs->setShortcut(QKeySequence::Preferences);
        connect(prefs, &QAction::triggered, this, [this] {
            PreferencesDialog d(this);
            d.exec();
        });
        file->addSeparator();
        auto *quit = file->addAction(tr("&Quit"));
        quit->setShortcut(QKeySequence::Quit);
        connect(quit, &QAction::triggered, this, &QWidget::close);
        auto *mm = menuBar()->addMenu(tr("&Machine"));
        mm->addActions({startAct, pauseAct, suspendAct, stopAct, showAct});
        mm->addSeparator();
        mm->addAction(renameAct);
        mm->addAction(removeAct);
        auto *help = menuBar()->addMenu(tr("&Help"));
        aboutAct = help->addAction(tr("&About Anthem"));
        connect(aboutAct, &QAction::triggered, this, [this] { about(); });

        auto *split = new QSplitter;
        // the left side: a field to find a machine, New, the machines by name (shell.h)
        side = new shell::MachineSide(newAct);
        list = side->list;
        auto *find = new QShortcut(QKeySequence::Find, this);
        connect(find, &QShortcut::activated, this, [this] {
            // (in a log: its own field; else the list's)
            QLineEdit *field = shell::inner(tabs->currentWidget()) == logView && stack->currentIndex() == 1 ? logView->findField() : side->filter;
            field->setFocus();
            field->selectAll();
        });
        split->addWidget(side);
        // the keyboard on the list: Enter starts the machine or shows its window, Delete asks to delete it
        for (int key : {int(Qt::Key_Return), int(Qt::Key_Enter)}) {
            auto *k = new QShortcut(QKeySequence(key), list);
            k->setContext(Qt::WidgetShortcut);
            connect(k, &QShortcut::activated, this, [this] { state.on ? (void)openWindow(current) : start(); });
        }
        auto *del = new QShortcut(QKeySequence(Qt::Key_Delete), list);
        del->setContext(Qt::WidgetShortcut);
        connect(del, &QShortcut::activated, this, [this] { if (removeAct->isEnabled()) removeMachine(); });
        // ... and a right click on it: the Machine menu's actions
        auto *sep = new QAction(this);
        sep->setSeparator(true);
        list->addActions({startAct, pauseAct, suspendAct, stopAct, showAct, sep, renameAct, removeAct});
        list->setContextMenuPolicy(Qt::ActionsContextMenu);

        stack = new QStackedWidget;
        stack->addWidget(buildNone());
        // the marked machine: its header with what can be done with it, and the tabs under it
        header = new shell::MachineHeader(startAct, pauseAct, stopAct, showAct);
        tabs = new QTabWidget;
        shell::styleTabs(tabs);
        auto *machineSide = new QWidget;
        auto *msl = new QVBoxLayout(machineSide);
        msl->setContentsMargins(0, 0, 0, 0);
        msl->setSpacing(0);
        msl->addWidget(header);
        msl->addWidget(tabs, 1);
        stack->addWidget(machineSide);
        // set-up (wizard.h): in front when asked for, and by itself while there is nothing to make a machine from
        wiz = new wizard::Page;
        wiz->onActive = [this](bool on) {
            wizardUp = on;
            showSide();
        };
        wiz->onNewMachine = [this] { newAct->trigger(); };
        wiz->selectMachine = [this](const QString &id) { selectId(id); };
        wiz->startMachineOf = [this](const QString &id) {
            wizardUp = false;
            if (current == id) {
                showSide();
                start();
            } else {
                selectId(id);
                QTimer::singleShot(900, this, [this] { start(); });
            }
        };
        wiz->onChanged = [this] { followSetup(); };
        stack->addWidget(wiz);
        // ... and how far it is, under the list, while another page is in front
        setupLine = new wizard::Brief;
        setupLine->clicked = [this] { wiz->showBuild(); };
        setupLine->hide();
        side->foot->addWidget(setupLine);
        split->addWidget(stack);
        split->setStretchFactor(1, 1);
        split->setHandleWidth(1);
        split->setChildrenCollapsible(false);
        split->setSizes({270, 910});
        setCentralWidget(split);

        buildOverview();
        buildScreen();
        buildLaptop();
        buildPanes();
        buildSettings();
        buildLogs();
        // behind the header's "···": what is not asked for every day
        header->menu->addAction(renameAct);
        connect(header->menu->addAction(tr("Open its &folder")), &QAction::triggered, this, [this] {
            if (!status["folder"].toString().isEmpty())
                QDesktopServices::openUrl(QUrl::fromLocalFile(status["folder"].toString()));
        });
        header->menu->addSeparator();
        header->menu->addAction(removeAct);

        connect(list, &QListWidget::currentItemChanged, this, [this](QListWidgetItem *it) {
            wizardUp = false;       // (a machine marked by hand: set-up steps aside; the File menu and its line bring it back)
            select(it ? it->data(shell::IdRole).toString() : QString());
        });
        connect(list, &QListWidget::itemClicked, this, [this] {
            if (wizardUp) {
                wizardUp = false;
                showSide();
            }
        });
        connect(list, &QListWidget::itemDoubleClicked, this, [this] { state.on ? (void)openWindow(current) : start(); });
        connect(tabs, &QTabWidget::currentChanged, this, [this] { loadTab(); });

        auto *t = new QTimer(this);
        connect(t, &QTimer::timeout, this, [this] { refreshList(); refreshStatus(); });
        t->start(1500);
        refreshList();
        select(QString());
        restoreGeometry(QSettings().value("manager/geometry").toByteArray());
    }

    void selectId(const QString &id) { wanted = id; refreshList(); }

    // Another start of the program asked this one to show itself: out of the taskbar if it was put there,
    // in front as far as the desktop lets a window put itself (on Wayland it decides: the token the other
    // start passed along is its leave), and marked as wanting attention where it does not.
    void comeForward()
    {
        setWindowState((windowState() & ~Qt::WindowMinimized) | Qt::WindowActive);
        show();
        raise();
        activateWindow();
        if (windowHandle())
            windowHandle()->requestActivate();
        QApplication::alert(this);
        QTimer::singleShot(700, this, [this] {
            fprintf(stderr, "anthem-gui: asked to show itself by another start: %s\n", isActiveWindow() ? "in front" : "shown; the desktop did not put it in front");
        });
    }
    void showTab(int i) { tabs->setCurrentIndex(i); }
    void showTab(const QString &name)       // (by its name, whatever the tabs' order)
    {
        for (int i = 0; i < tabs->count(); i++)
            if (tabs->isTabVisible(i) && !tabs->tabText(i).compare(name, Qt::CaseInsensitive))
                tabs->setCurrentIndex(i);
    }
    // the tests' hooks
    void startSelected() { start(); }
    void stopSelected() { stopAct->trigger(); }
    void pauseSelected() { pauseAct->trigger(); }
    void suspendSelected() { suspendAct->trigger(); }
    void renameSelected() { renameAct->trigger(); }
    void deleteSelected() { removeAct->trigger(); }
    void playSettings(const QString &what, const QString &arg) { settingsPage->play(what, arg); }
    void playScreen(const QString &what, const QString &arg) { if (inTab) inTab->view()->play(what, arg); }
    void playLog(const QString &what, const QString &arg)
    {
        if (what == "choose")
            logView->choose(arg);
        else if (what == "find")
            logView->findField()->setText(arg);
    }
    void playAbout() { aboutAct->trigger(); }
    // "term type TEXT" (\r Enter, \e Escape, \cX Ctrl+X), "term size", "term scroll LINES", "term attach" / "term detach"
    // (the Console tab), "term connect" / "term disconnect" / "term newshell" (the adb tab): the terminal of the tab in front
    void playTerm(const QString &what, QString arg)
    {
        QWidget *w = shell::inner(tabs->currentWidget());
        TerminalView *t = w == consoleTab && consolePage ? consolePage->terminal
                          : w == adbTab && adbShells ? static_cast<AdbPage *>(adbShells->currentWidget())->terminal : nullptr;
        if (what == "attach" && consolePage)
            consolePage->attach();
        else if (what == "detach" && consolePage)
            consolePage->detach();
        else if (what == "connect" && adbPage)
            adbPage->connectNow();
        else if (what == "disconnect" && adbPage)
            adbPage->disconnect();
        else if (what == "newshell" && adbPage)
            addShell();
        else if (t && what == "type") {
            arg.replace("\\r", "\r").replace("\\e", QString(QChar(0x1b)));
            for (qsizetype at = arg.indexOf("\\c"); at >= 0 && at + 2 < arg.size(); at = arg.indexOf("\\c", at + 1))
                arg.replace(at, 3, QChar(arg[at + 2].unicode() & 0x1f));
            t->typeWhenConnected(arg);
        } else if (t && what == "size")
            t->tellSize();
        else if (t && what == "scroll")
            t->scrollBy(arg.toInt());
    }
    // "files connect", and files.h's own: "files remote FOLDER", "files select NAME", "files upload" ...
    void playFiles(const QString &what, const QString &arg)
    {
        if (!filesPage)
            return;
        what == "connect" ? filesPage->connectAsked() : (void)filesPage->play(what, arg);
    }
    void playLaptop(const QString &what, const QString &arg)     // (laptop.h)
    {
        if (laptopPane)
            laptopPane->play(what, arg);
    }
    void playWizard(const QString &what, const QString &arg) { wiz->play(what, arg); }
    void playNew() { newAct->trigger(); }
    void playPreferences(const QString &file)
    {
        PreferencesDialog p(this);
        p.show();
        QApplication::processEvents();
        p.grab().save(file);
    }

    MachineWindow *openWindow(const QString &id)
    {
        if (id.isEmpty())
            return nullptr;
        MachineWindow *w = windows.value(id);
        if (!w) {
            w = new MachineWindow(id, [this] { refreshList(); refreshStatus(); });
            windows.insert(id, w);
        }
        w->show();
        w->raise();
        w->activateWindow();
        return w;
    }

protected:
    void closeEvent(QCloseEvent *e) override
    {
        QSettings().setValue("manager/geometry", saveGeometry());
        if (!settleQuit(QString()))
            return e->ignore();
        for (const QPointer<MachineWindow> &w : std::as_const(windows))
            if (w)
                w->close();
        e->accept();
        QApplication::quit();
    }

public:
    // What becomes of the running machines as the launcher quits (quit.h). `unattended`: why it
    // ends with nobody to ask (a signal, the session's end) - the kept choice is followed, and
    // with none they are left running; empty: a person closed it - asked, unless a choice is kept.
    // false: the person cancelled.
    bool settleQuit(const QString &unattended)
    {
        if (quiet || quitSettled)
            return true;
        const QList<quitting::Machine> on = quitting::runningNow();
        quitting::Choice c = unattended.isEmpty() ? quitting::remembered() : quitting::unattended();
        if (!on.isEmpty() && c == quitting::Choice::Ask) {
            quitting::QuitDialog d(on, this);
            if (d.exec() != QDialog::Accepted)
                return false;
            c = d.choice();
            if (d.everyTime())
                quitting::remember(c);
        }
        quitSettled = true;
        // (said however it ends)
        const QString how = unattended.isEmpty() ? QStringLiteral("closed from its window") : QStringLiteral("ending (%1)").arg(unattended);
        fprintf(stderr, "anthem-gui: %s: launcher %s with %d machine(s) running: %s\n", qPrintable(QDateTime::currentDateTime().toString(Qt::ISODate)),
                qPrintable(how), int(on.size()),
                on.isEmpty() ? "nothing to do"
                : c == quitting::Choice::Stop ? (unattended.isEmpty() ? "switching them off" : "switching them off, as Preferences say")
                                              : "leaving them running");
        if (!on.isEmpty() && c == quitting::Choice::Stop)
            // (unattended: within a service manager's patience - systemd's is 10 s for a desktop's app; the stops go on in the runs)
            quitting::stopAll(on, unattended.isEmpty() ? 60000 : 7000, unattended.isEmpty() ? this : nullptr);
        else
            anthem_keep_running();
        return true;
    }

    bool quiet = false;     // (the picture-taking modes: nothing is asked at the end)

    // The launcher ends with nobody to ask (SIGTERM / SIGINT / SIGHUP, the session's end): no question
    void endUnattended(const QString &why)
    {
        settleQuit(why);
        close();
        QApplication::quit();
    }

private:
    // the machine is held still: Pause is Resume then
    bool held() const { return state.paused || stateWord == "panicked"; }

    void refreshList()
    {
        if (listBusy)
            return;
        listBusy = true;
        async(this, [] { return take(anthem_machines_json()); }, [this](const QJsonObject &r) {
            listBusy = false;
            if (!r["ok"].toBool()) {
                noneText->setText(r["error"].toString());
                return;
            }
            QJsonArray ms = r["machines"].toArray();
            if (statusFixture().contains("state"))      // (the self-test's pictures)
                for (qsizetype n = 0; n < ms.size(); n++) {
                    QJsonObject m = ms[n].toObject();
                    m["state"] = statusFixture()["state"];
                    ms[n] = m;
                }
            const QString keep = wanted.isEmpty() ? current : wanted;
            wanted.clear();
            side->setMachines(ms, starting ? startingId : QString(), keep);
            listKnown = true;
            noneText->setText(ms.isEmpty() ? tr("There are no machines yet.") : QString());
            showSide();
            const QString id = side->currentId();
            if (id != current) {
                select(id);
            } else if (QListWidgetItem *it = list->currentItem()) {
                // (the list's word for its state is newer than a status read before)
                if (it->data(shell::StateRole).toString() != stateWord) {
                    stateWord = it->data(shell::StateRole).toString();
                    refreshStatus();
                    showOverview();
                    loadTab();
                }
            }
        });
    }

    void select(const QString &id)
    {
        current = id;
        showSide();
        dropScreen();
        dropPanes();
        status = QJsonObject();
        loaded.clear();
        const QListWidgetItem *it = list->currentItem();
        currentName = it ? it->data(shell::NameRole).toString() : QString();
        stateWord = it ? it->data(shell::StateRole).toString() : QString();
        showOverview();
        refreshStatus();
        loadTab();
    }

    void refreshStatus()
    {
        if (current.isEmpty() || statusBusy)
            return;
        statusBusy = true;
        const QByteArray i = current.toUtf8();
        const QString asked = current;
        async(this, [i] { return take(anthem_status_json(i.constData())); }, [this, asked](const QJsonObject &s) {
            statusBusy = false;
            if (asked != current)
                return refreshStatus();
            if (s["ok"].toBool()) {
                const bool was = state.on;
                status = withFixture(s);
                stateWord = status["state"].toString();
                showOverview();
                if (was != state.on)
                    loadTab();
            }
        });
    }

    // The right side: set-up where it was asked for, and by itself while there is neither a machine nor a system
    // to make one from; else the marked machine, or that there is none
    void showSide()
    {
        const bool nothing = listKnown && current.isEmpty() && wiz->nothingYet();
        stack->setCurrentIndex(wizardUp || nothing ? 2 : current.isEmpty() ? 0 : 1);
        followSetup();
    }

    // How far set-up is, under the list, while its own page is not the one in front
    void followSetup()
    {
        // (the plan became known, or a system ready: the right side may be another)
        const bool nothing = listKnown && current.isEmpty() && wiz->nothingYet();
        const int want = wizardUp || nothing ? 2 : current.isEmpty() ? 0 : 1;
        if (stack->currentIndex() != want)
            stack->setCurrentIndex(want);
        QString level;
        const QString words = wiz->brief(&level);
        setupLine->setVisible(!words.isEmpty() && !(stack->currentIndex() == 2 && wiz->stepsInFront()));
        if (!words.isEmpty())
            setupLine->say(words, level);
    }

    // ---- no machine

    // What the right side shows while no machine is marked: there is none yet
    QWidget *buildNone()
    {
        const shell::Look l = shell::look();
        auto *page = new QWidget;
        page->setStyleSheet(shell::sheet(l));
        auto *v = new QVBoxLayout(page);
        v->addStretch(2);
        auto *title = new QLabel(tr("Anthem"));
        QFont f = title->font();
        f.setPixelSize(qRound(l.base * 1.7));
        f.setWeight(QFont::DemiBold);
        title->setFont(f);
        title->setAlignment(Qt::AlignHCenter);
        v->addWidget(title);
        noneText = new QLabel;
        noneText->setAlignment(Qt::AlignHCenter);
        noneText->setWordWrap(true);
        v->addWidget(noneText);
        v->addSpacing(10);
        auto *add = new QPushButton(tr("New machine…"));
        add->setProperty("shell", "main");
        add->setCursor(Qt::PointingHandCursor);
        connect(add, &QPushButton::clicked, newAct, &QAction::trigger);
        v->addWidget(add, 0, Qt::AlignHCenter);
        v->addStretch(3);
        return page;
    }

    // ---- Overview

    void buildOverview()
    {
        overview = new OverviewPage;
        overview->onLogs = [this](const QString &log) {
            if (!log.isEmpty())
                logView->choose(log);
            showTab(tr("Logs"));
        };
        tabs->addTab(overview, tr("Overview"));
    }

    // What is known of the marked machine, said everywhere it is said: the header, its row, the Overview,
    // and what can be done with it now
    void showOverview()
    {
        const QJsonObject s = status;
        if (!s.isEmpty())
            currentName = s["name"].toString();
        state = shell::describe(stateWord, s, starting && current == startingId);
        const QListWidgetItem *it = list->currentItem();
        const QString kind = shell::kindName(s.isEmpty() ? (it ? it->data(shell::WhatRole).toString() : QString()) : s["kind"].toString());
        const QJsonObject set = s["settings"].toObject();
        QStringList what;
        if (!kind.isEmpty())
            what << kind;
        if (const QString mac = s["macos"].toObject()["label"].toString(); !mac.isEmpty())
            what << mac;
        if (!set.isEmpty())
            what << (set["cpus"].toString() == "1" ? tr("1 processor") : tr("%1 processors").arg(set["cpus"].toString())) << tr("%1 memory").arg(set["memory"].toString());
        header->show(currentName, state, what.join(QStringLiteral(" · ")), current);
        if (!s.isEmpty())
            side->say(current, stateWord, state);
        overview->show(s, state);
        settingsPage->setRunning(state.on);
        if (consolePage)
            consolePage->terminal->setRunning(state.on);
        if (adbShells)
            for (int i = 0; i < adbShells->count(); i++)
                static_cast<AdbPage *>(adbShells->widget(i))->setRunning(state.on);
        if (filesPage)
            filesPage->setRunning(state.on);
        if (!s.isEmpty() || current.isEmpty())
            tabs->setTabVisible(tabs->indexOf(laptopTab), s["laptop"].isObject());
        if (inTab) {
            inTab->setStatus(s, state);
            screenChooser->follow();
        }
        const bool some = !current.isEmpty();
        startAct->setEnabled(some && !state.on && !starting);
        startAct->setText(state.suspended ? tr("&Resume") : tr("&Start"));
        startAct->setToolTip(state.suspended ? tr("Bring the suspended machine back where it was") : tr("Switch the machine on: it keeps running in the background"));
        pauseAct->setEnabled(some && state.on);
        suspendAct->setEnabled(some && state.on && (stateWord == "running" || stateWord == "paused" || stateWord == "panicked"));
        pauseAct->setText(held() ? tr("&Resume") : tr("&Pause"));
        pauseAct->setIcon(held() ? themed("media-playback-start", QStyle::SP_MediaPlay) : themed("media-playback-pause", QStyle::SP_MediaPause));
        pauseAct->setToolTip(held() ? tr("Let the guest go on") : tr("Hold the guest still"));
        stopAct->setEnabled(some && (state.on || state.suspended));
        stopAct->setText(state.suspended ? tr("&Discard saved state…") : tr("S&top…"));
        showAct->setEnabled(some);
        renameAct->setEnabled(some);
        removeAct->setEnabled(some && !state.on && !starting);
        removeAct->setToolTip(state.on ? tr("Switch the machine off first") : QString());
    }

    // ---- Screen

    // The machine's screen, live, made while the tab is in front; under it which display, what the
    // keyboard does, and the way to the machine's own window
    void buildScreen()
    {
        screenPage = new QWidget;
        auto *l = new QVBoxLayout(screenPage);
        l->setContentsMargins(0, 0, 0, 0);
        l->setSpacing(0);
        screenHolder = new QVBoxLayout;
        l->addLayout(screenHolder, 1);
        screenRow = new QHBoxLayout;
        screenRow->setContentsMargins(12, 4, 12, 6);
        screenLead = new shell::OneLine;
        screenLead->setColor(shell::look().softer);
        screenRow->addWidget(screenLead, 1);
        auto *own = new QPushButton(tr("Open its window"));
        connect(own, &QPushButton::clicked, showAct, &QAction::trigger);
        screenRow->addWidget(own);
        l->addLayout(screenRow);
        sayScreenKeys(false);
        tabs->addTab(screenPage, tr("Screen"));
    }
    // the Screen tab's content goes (another machine, another tab in front): its screen is watched no longer
    void dropScreen()
    {
        if (!inTab)
            return;
        delete screenChooser;
        screenChooser = nullptr;
        delete inTab;
        inTab = nullptr;
        sayScreenKeys(false);
    }
    void sayScreenKeys(bool here)
    {
        screenLead->setText(here ? tr("%1 gives the keyboard back.").arg(ScreenView::wayOut()) : tr("Click the screen to type into it."));
    }

    // ---- Laptop

    // A laptop's battery, lid and the rest (laptop.h): a tab that is there only for a machine with laptop mode,
    // made when it first comes to the front
    void buildLaptop()
    {
        laptopTab = new QWidget;
        laptopHolder = new QVBoxLayout(laptopTab);
        laptopHolder->setContentsMargins(0, 0, 0, 0);
        tabs->addTab(laptopTab, tr("Laptop"));
        tabs->setTabVisible(tabs->indexOf(laptopTab), false);
    }

    // ---- Console, adb, Files

    // The machine window's panes as tabs here, for the marked machine: the kernel's console, a root shell
    // through adb (more shells as tabs under it), the guest's files beside this computer's. Each is made when
    // its tab first comes to the front, and stays - attached, connected, with what was typed - until another
    // machine is marked.
    void buildPanes()
    {
        const auto holder = [this](const QString &title, QVBoxLayout **l) {
            auto *w = new QWidget;
            *l = new QVBoxLayout(w);
            (*l)->setContentsMargins(0, 0, 0, 0);
            tabs->addTab(w, title);
            return w;
        };
        consoleTab = holder(tr("Console"), &consoleHolder);
        adbTab = holder(tr("adb"), &adbHolder);
        filesTab = holder(tr("Files"), &filesHolder);
    }
    void dropPanes()
    {
        for (QVBoxLayout *l : {consoleHolder, adbHolder, filesHolder, laptopHolder})
            while (QLayoutItem *it = l->takeAt(0)) {
                delete it->widget();
                delete it;
            }
        consolePage = nullptr;
        adbPage = nullptr;
        adbShells = nullptr;
        filesPage = nullptr;
        laptopPane = nullptr;
        adbKnown = false;
    }
    // whether the marked machine has adb (asked once for a machine)
    bool hasAdb()
    {
        if (!adbKnown) {
            adbKnown = true;
            adbThere = false;
            for (const auto &v : take(anthem_terminals_json(current.toUtf8().constData()))["terminals"].toArray())
                adbThere = adbThere || v.toObject()["id"].toString() == "adb";
        }
        return adbThere;
    }
    // One more shell, in a tab of its own under the adb tab: its own stream on the same connection
    void addShell()
    {
        auto *p = new AdbPage(current, true);
        p->openTab = [this] { addShell(); };
        p->setRunning(state.on);
        const int at = adbShells->addTab(p, tr("Shell %1").arg(++shellCount));
        adbShells->setCurrentIndex(at);
        p->terminal->setFocus();
    }
    void loadPanes(QWidget *w)
    {
        if (w == laptopTab) {
            if (!laptopPane)
                laptopHolder->addWidget(laptopPane = new LaptopPane(current));
        } else if (w == consoleTab) {
            if (!consolePage) {
                consolePage = new SerialPage(current, QStringLiteral("console"));
                consolePage->terminal->setRunning(state.on);
                consoleHolder->addWidget(consolePage);
            }
            consolePage->terminal->setFocus();
        } else if (w == adbTab) {
            if (!adbHolder->count()) {
                if (!hasAdb()) {
                    adbHolder->addWidget(paneNote(noAdbWords()));
                } else {
                    // (the first shell cannot be closed; the others are closed by their tabs)
                    adbShells = new QTabWidget;
                    adbShells->setDocumentMode(true);
                    adbShells->setTabBarAutoHide(true);
                    adbShells->setTabsClosable(true);
                    adbPage = new AdbPage(current);
                    adbPage->openTab = [this] { addShell(); };
                    adbPage->setRunning(state.on);
                    shellCount = 1;
                    adbShells->addTab(adbPage, tr("Shell 1"));
                    adbShells->tabBar()->setTabButton(0, QTabBar::RightSide, nullptr);
                    adbShells->tabBar()->setTabButton(0, QTabBar::LeftSide, nullptr);
                    connect(adbShells, &QTabWidget::tabCloseRequested, this, [this](int i) {
                        if (i > 0)
                            delete adbShells->widget(i);
                    });
                    adbHolder->addWidget(adbShells);
                }
            }
            if (adbShells)
                static_cast<AdbPage *>(adbShells->currentWidget())->terminal->setFocus();
        } else if (w == filesTab && !filesHolder->count()) {
            if (!hasAdb()) {
                filesHolder->addWidget(paneNote(noAdbWords()));
            } else {
                filesPage = new FilesPage(current);
                filesPage->setRunning(state.on);
                filesHolder->addWidget(filesPage);
            }
        }
    }

    // ---- Settings

    // The page of everything that is set for the machine (settings.h)
    void buildSettings()
    {
        settingsPage = new SettingsPage;
        settingsPage->onChanged = [this] {
            refreshList();
            refreshStatus();
        };
        tabs->addTab(settingsPage, tr("Settings"));
    }

    // ---- Logs

    void buildLogs()
    {
        logView = new LogView;
        logView->running = [this] { return state.on && isVisible() && shell::inner(tabs->currentWidget()) == logView; };
        tabs->addTab(shell::framed(logView), tr("Logs"));
    }

    // what the tab in front shows is read when it comes to the front, once for a machine and state
    void loadTab()
    {
        if (current.isEmpty())
            return;
        QWidget *w = shell::inner(tabs->currentWidget());
        if (w == screenPage && !inTab) {        // (only while its tab is in front: a screen that is watched is read all the time)
            inTab = new ScreenPane(current);
            inTab->onKeyboard = [this](bool here) { sayScreenKeys(here); };
            screenChooser = new DisplayChooser(inTab, inTab);
            inTab->onDisplays = [this] { screenChooser->follow(); };
            screenRow->insertWidget(0, screenChooser);
            screenHolder->addWidget(inTab);
            inTab->setStatus(status, state);
            screenChooser->follow();
        } else if (w != screenPage) {
            dropScreen();
        }
        loadPanes(w);
        if (w == logView && !loaded.contains("logs")) {
            loaded.insert("logs");
            logView->load(current);
        } else if (w == settingsPage) {
            settingsPage->setMachine(current);
            settingsPage->refresh();
        }
    }

    // ---- actions

    void about()
    {
        const QJsonObject a = take(anthem_about_json());
        const QJsonObject q = a["qemu"].toObject();
        const QString qemu = !q["error"].toString().isEmpty() ? q["error"].toString().toHtmlEscaped()
                             : tr("%1 (%2)").arg(QDir::toNativeSeparators(q["program"].toString()).toHtmlEscaped(),
                                                 q["own"].toBool() ? tr("Anthem's own") : tr("not Anthem's own"));
        QMessageBox::about(this, tr("About Anthem"),
                           tr("<h3>Anthem %1</h3><p>macOS 27 virtual machines on QEMU and KVM.</p>"
                              "<p>Machines: %2<br>QEMU: %3<br>UEFI firmware: %4</p>"
                              "<p>GPL-2.0-or-later. No Apple software.</p>")
                               .arg(a["version"].toString(QApplication::applicationVersion()), QDir::toNativeSeparators(a["work"].toString()).toHtmlEscaped(), qemu,
                                    a["firmware"].toBool() ? tr("found") : tr("not found")));
    }

    void newMachine()
    {
        NewMachineDialog d(this);
        if (d.exec() == QDialog::Accepted) {
            wanted = d.made;
            refreshList();
        }
    }

    void renameMachine()
    {
        if (current.isEmpty())
            return;
        bool ok = false;
        const QString to = QInputDialog::getText(this, tr("Rename the machine"), tr("Name:"), QLineEdit::Normal, currentName, &ok).trimmed();
        if (!ok || to.isEmpty() || to == currentName)
            return;
        const QByteArray i = current.toUtf8(), v = QJsonDocument(QJsonObject{{"name", to}}).toJson(QJsonDocument::Compact);
        async(this, [i, v] { return take(anthem_set_settings_json(i.constData(), v.constData())); }, [this](const QJsonObject &r) {
            complain(this, r);
            refreshList();
            refreshStatus();
        });
    }

    void start()
    {
        if (current.isEmpty() || starting || state.on)
            return;
        starting = true;
        startingId = current;
        statusBar()->showMessage(tr("Starting \"%1\"…").arg(currentName));
        showOverview();
        refreshList();      // (its row says "starting")
        startMachine(this, current, [this](bool) {
            starting = false;
            statusBar()->clearMessage();
            showOverview();
            refreshList();
            refreshStatus();
        });
    }

    void removeMachine()
    {
        if (current.isEmpty() || state.on)
            return;
        // (an overlay's and a link's image is not the machine's: it stays - status's disk)
        const QJsonObject disk = status["disk"].toObject();
        const QString base = disk["base"].toString();
        const QString kept = base.isEmpty() ? QString() : QStringLiteral(" ") + tr("%1 stays.").arg(QFileInfo(base).fileName());
        if (!sure(this, windowTitle(), tr("Delete \"%1\"?").arg(currentName), (state.suspended ? tr("Its folder goes, with its disk, its stick and its saved state. This cannot be undone.")
                                    : tr("Its folder goes, with its disk and stick. This cannot be undone.")) + kept, tr("Delete the machine")))
            return;
        if (MachineWindow *w = windows.take(current))
            w->close();
        const QByteArray i = current.toUtf8();
        async(this, [i] { return take(anthem_delete_json(i.constData())); }, [this](const QJsonObject &r) { complain(this, r); refreshList(); });
    }

    QAction *newAct, *startAct, *pauseAct, *suspendAct, *stopAct, *showAct, *renameAct, *removeAct, *aboutAct, *setupAct;
    wizard::Page *wiz = nullptr;
    wizard::Brief *setupLine = nullptr;
    bool wizardUp = false;          // set-up is in front, though a machine may be marked
    bool listKnown = false;         // the machines were listed once
    QListWidget *list;
    QStackedWidget *stack;
    QTabWidget *tabs;
    QHash<QString, QPointer<MachineWindow>> windows;
    QString current, currentName, wanted, startingId;
    QString stateWord;          // the library's word for the marked machine's state (the list's, or its status's)
    shell::State state;         // ... and what is said of it
    shell::MachineSide *side;
    shell::MachineHeader *header;
    QLabel *noneText;
    OverviewPage *overview;
    QWidget *screenPage;
    QVBoxLayout *screenHolder;
    QHBoxLayout *screenRow;
    shell::OneLine *screenLead;
    // the Console, adb and Files tabs: their pages, once their tabs were in front (loadPanes)
    QWidget *consoleTab, *adbTab, *filesTab;
    QVBoxLayout *consoleHolder, *adbHolder, *filesHolder;
    SerialPage *consolePage = nullptr;
    AdbPage *adbPage = nullptr;
    QTabWidget *adbShells = nullptr;        // the adb tab's shells: the first, and those added
    FilesPage *filesPage = nullptr;
    QWidget *laptopTab;
    QVBoxLayout *laptopHolder;
    LaptopPane *laptopPane = nullptr;       // (as the pages above: once its tab was in front)
    int shellCount = 0;
    bool adbKnown = false, adbThere = false;
    ScreenPane *inTab = nullptr;            // the Screen tab's content, while the tab is in front
    DisplayChooser *screenChooser = nullptr;
    SettingsPage *settingsPage;
    LogView *logView = nullptr;
    QJsonObject status;
    QSet<QString> loaded;
    bool starting = false, listBusy = false, statusBusy = false;
    bool quitSettled = false;       // what becomes of the running machines is settled (settleQuit)
};

// ---------------------------------------------------------------------------------------------

static void usage()
{
    printf("usage: anthem-gui [--appearance light|dark|system] [REQUEST]\n"
           "  (nothing)                          the launcher: the machines, and what can be done with them\n"
           "  --show ID                          with that machine's own window open\n"
           "  --start ID                         with that machine switched on, as by its Start button\n"
           "    (a launcher that is open already for the same work folder is handed the request)\n"
           "  --selftest OUT.png [ID [TAB]]      a picture of the launcher, with that machine and tab in front\n"
           "  --selftest-new OUT.png [SECONDS]   a picture of the dialog for a new machine\n"
           "  --selftest-window ID OUT.png [SECONDS]\n"
           "                                     a picture of that machine's own window\n"
           "  --icon OUT.png [SIZE]              Anthem's icon as a picture\n"
           "  --version, --help\n"
           "The command line for everything else is `anthem` (anthem help).\n");
}

// A play of things done at their moments, for pictures and tests: "SECONDS WHAT ARG|SECONDS WHAT ARG|..."
static void play(const QString &script, QObject *ctx, std::function<void(const QString &, const QString &)> step)
{
    for (const QString &s : script.split('|', Qt::SkipEmptyParts)) {
        const QString t = s.trimmed();
        QTimer::singleShot(int(t.section(' ', 0, 0).toDouble() * 1000), ctx, [step, t] { step(t.section(' ', 1, 1), t.section(' ', 2)); });
    }
}

// the question in front: its field (the first, where it has several) given that text
static void fillInFront(const QString &text)
{
    if (QWidget *d = QApplication::activeModalWidget())
        if (auto *field = d->findChild<QLineEdit *>())
            field->setText(text);
}

// the question in front: its button of that name pressed
static void pressInFront(const QString &name)
{
    if (QWidget *d = QApplication::activeModalWidget())
        for (QAbstractButton *b : d->findChildren<QAbstractButton *>())
            if (QString(b->text()).remove('&') == name) {
                b->click();
                break;
            }
}

// Whether the process of that number is this program (another start of it): what its lock names is asked of
// the system before anything is sent to it - a number can be another program's by now.
static bool isLauncher(qint64 pid)
{
    if (pid <= 0 || pid == QCoreApplication::applicationPid())
        return false;
    // (the program file's name; " (deleted)" follows it where the file was replaced by a newer build)
    const QString exe = QFile::symLinkTarget(QStringLiteral("/proc/%1/exe").arg(pid));
    if (!exe.isEmpty())
        return QFileInfo(exe).fileName().startsWith(QLatin1String("anthem-gui"));
    QFile f(QStringLiteral("/proc/%1/cmdline").arg(pid));
    return f.open(QIODevice::ReadOnly) && QFileInfo(QString::fromLocal8Bit(f.readAll().split('\0').value(0))).fileName() == QLatin1String("anthem-gui");
}

// The launcher that holds the work folder is ended, and its place taken (`only` locked): it is told to quit in
// its orderly way (SIGTERM: its machines run on), and waited for five seconds; with `force`, one that does not
// go is killed. False: it is not a launcher, or it is still there.
static bool endLauncher(qint64 pid, QLockFile *only, bool force)
{
    if (!isLauncher(pid))
        return false;
    ::kill(pid_t(pid), SIGTERM);
    QElapsedTimer waited;
    waited.start();
    while (waited.elapsed() < 5000)
        if (only->tryLock(100))
            return true;
    if (!force || !isLauncher(pid))
        return only->tryLock(100);
    ::kill(pid_t(pid), SIGKILL);
    waited.restart();
    while (waited.elapsed() < 3000) {
        if (only->tryLock(100))
            return true;
        only->removeStaleLockFile();       // (it could not take its lock away itself)
    }
    return false;
}

int main(int argc, char **argv)
{
#ifdef Q_OS_LINUX
    // GL through EGL on X11 too (Wayland's is EGL already): the screen draws a machine's dma-buf with EGL's import
    if (qEnvironmentVariableIsEmpty("QT_XCB_GL_INTEGRATION"))
        qputenv("QT_XCB_GL_INTEGRATION", "xcb_egl");
#endif
    QApplication app(argc, argv);
    QApplication::setApplicationName("anthem");
    QApplication::setOrganizationName("anthem");
    QApplication::setApplicationVersion(QStringLiteral(ANTHEM_GUI_VERSION));
    QApplication::setWindowIcon(anthemIcon());
    QApplication::setDesktopFileName(QStringLiteral("anthem"));
    QApplication::setQuitOnLastWindowClosed(false);
    // light, dark or the system's (Preferences; --appearance and ANTHEM_APPEARANCE for one run: taken out of the arguments here)
    QStringList cli = app.arguments();
    if (cli.value(1) == "--help" || cli.value(1) == "-h") {
        usage();
        return 0;
    }
    if (cli.value(1) == "--version" || cli.value(1) == "-V") {
        printf("anthem-gui %s (library %s)\n", ANTHEM_GUI_VERSION, qPrintable(take(anthem_about_json())["version"].toString()));
        return 0;
    }
    if (cli.value(1) == "--icon" && cli.size() >= 3)
        return anthemIconImage(qBound(16, cli.value(3, "256").toInt(), 2048)).save(cli[2]) ? 0 : 1;
    appearance::Controller::get()->start(&cli);
    // One launcher for a work folder.  A second start (a shortcut clicked again, or "--show ID" /
    // "--start ID" from a script) hands its request to the one that is open and ends: each launcher
    // opens windows of its own on the same machines, and with several the desk fills with doubles.
    // The request is a line in a file beside the lock; the open launcher watches the directory.
    // Not for the picture-taking modes (--selftest...).
    const QStringList args = cli;
    const bool known = args.size() <= 1 || ((args[1] == "--show" || args[1] == "--start") && args.size() >= 3) || (args[1].startsWith("--selftest") && args.size() >= 3);
    if (!known) {
        usage();
        return 2;
    }
    const QString work = take(anthem_about_json())["work"].toString();
    const QString requestFile = work + "/launcher-request";
    // The place may not be there yet (the first start): the lock below is a file in it, and a
    // lock that cannot be made must not read as "another launcher is open".
    if (!work.isEmpty())
        QDir().mkpath(work);
    QLockFile only(work + "/launcher.lock");
    only.setStaleLockTime(0);
    // Which build this is, for a second launcher to tell the open one apart from itself: the
    // open one writes it beside the lock ("launcher.info": its process and this).
    // (ANTHEM_BUILD: another name for it, for the tests of two builds meeting)
    const QString build = envSet("BUILD") ? envValue("BUILD") : QStringLiteral(ANTHEM_GUI_VERSION " (built " __DATE__ " " __TIME__ ")");
    const QString infoFile = work + "/launcher.info";
    const bool selftest = args.value(1).startsWith("--selftest");
    // (until this start has the place: the lock is its own once another launcher was ended for it)
    while (!work.isEmpty() && !selftest && !only.isLocked() && !only.tryLock(0)) {
        if (only.error() != QLockFile::LockFailedError) {
            // no other launcher: the lock file itself could not be made (the folder is missing
            // or cannot be written)
            const QString why = QObject::tr("Can't write to %1").arg(QDir::toNativeSeparators(work));
            fprintf(stderr, "anthem-gui: %s\n", qPrintable(why));
            if (args.size() <= 1) {
                QMessageBox box(QMessageBox::Critical, QObject::tr("Anthem"), why);
                box.setInformativeText(QObject::tr("ANTHEM_WORK names another folder."));
                box.exec();
            }
            return 4;
        }
        qint64 pid = 0;
        QString host, program;
        only.getLockInfo(&pid, &host, &program);
        QFile info(infoFile);
        const QJsonObject open = info.open(QIODevice::ReadOnly) ? QJsonDocument::fromJson(info.readAll()).object() : QJsonObject();
        const bool same = open["pid"].toDouble() == double(pid) && open["build"].toString() == build;
        const bool script = args.size() > 1;       // --show / --start: from a script, which gets words and a status, no dialog
        // Another build is open, and this one was started by a person: this one takes its place, without a
        // question. The open one is told to quit in its orderly way (its machines run on), its place is waited
        // for, and the start goes on as any other.
        if (!script && !same && endLauncher(pid, &only, false))
            continue;
        // the request: a line in a file the open launcher takes away when it has read it (before it, the
        // token by which the desktop lets the open one come to the front, where this start has one)
        bool taken = false;
        QFile f(requestFile);
        if (f.open(QIODevice::WriteOnly | QIODevice::Append)) {
            const QByteArray token = qgetenv("XDG_ACTIVATION_TOKEN");
            if (!token.isEmpty())
                f.write("token " + token + "\n");
            f.write((args.mid(1, 2).join(' ') + "\n").toUtf8());
            f.close();
            QElapsedTimer waited;
            waited.start();
            while (!(taken = !QFile::exists(requestFile)) && waited.elapsed() < 4000)
                QThread::msleep(100);
        }
        if (taken) {
            // (the open one has shown itself, or done what was asked: nothing to say here)
            if (!same && script)
                fprintf(stderr, "anthem-gui: handed to the launcher that is open (process %lld), which is another build\n", (long long)pid);
            return 0;
        }
        QFile::remove(requestFile);
        if (script) {
            fprintf(stderr, "anthem-gui: a launcher is open for these machines (process %lld) and does not answer; nothing was done\n", (long long)pid);
            return 3;
        }
        // open, and it does not answer: ended and started again, or left
        QMessageBox box(QMessageBox::Warning, QObject::tr("Anthem"), QObject::tr("Anthem is already open but does not answer."));
        QPushButton *end = box.addButton(QObject::tr("End it and start again"), QMessageBox::AcceptRole);
        box.addButton(QMessageBox::Cancel);
        box.exec();
        if (box.clickedButton() != end)
            return 3;
        if (!endLauncher(pid, &only, true)) {
            QMessageBox::warning(nullptr, QObject::tr("Anthem"), QObject::tr("It could not be ended."));
            return 3;
        }
    }
    if (only.isLocked()) {
        QFile info(infoFile);
        if (info.open(QIODevice::WriteOnly | QIODevice::Truncate))
            info.write(QJsonDocument(QJsonObject{{"pid", double(QCoreApplication::applicationPid())}, {"build", build}}).toJson(QJsonDocument::Compact));
    }
    // However this program ends in an orderly way, the machines it started run on unless their
    // user chose otherwise (settleQuit; only a crash or a kill switches tied ones off: see
    // anthem_start_json); the place is free for the next launcher at once; and should something
    // hold the end up, the process is gone a few seconds later all the same.
    QObject::connect(&app, &QCoreApplication::aboutToQuit, [&] {
        anthem_keep_running();
        if (only.isLocked()) {
            QFile::remove(infoFile);
            only.unlock();
        }
        std::thread([] {
            std::this_thread::sleep_for(std::chrono::seconds(4));
            std::_Exit(0);
        }).detach();
    });

    Manager m;
    // Machines this launcher starts are tied to it only where its user chose to switch them off when
    // it quits (a crash or kill then switches them off too); the picture-taking modes tie nothing (quit.h)
    anthem_tie_starts(!selftest && quitting::remembered() == quitting::Choice::Stop ? 1 : 0);
    // SIGTERM (a service's restart, a kill), SIGINT, SIGHUP: an orderly end with nobody to ask
    quitting::EndSignals endSignals([&m](int s) { m.endUnattended(QString::fromLatin1(quitting::EndSignals::name(s))); }, &m);
#ifndef QT_NO_SESSIONMANAGER
    // the session ends (a logout, the computer shutting down): nothing asked either
    QObject::connect(&app, &QGuiApplication::commitDataRequest, &m, [&m](QSessionManager &) { m.settleQuit(QStringLiteral("the session ends")); });
#endif
    const QStringList size = envValue("WINDOW").split('x');     // (ANTHEM_WINDOW=WxH: the window that size, for pictures)
    if (size.size() == 2)
        m.resize(size[0].toInt(), size[1].toInt());
    m.show();

    auto request = [&m](const QString &what, const QString &id) {
        if ((what == "--show" || what == "--start") && !id.isEmpty()) {
            m.selectId(id);
            if (what == "--start")
                QTimer::singleShot(900, &m, [&m] { m.startSelected(); });
            else
                QTimer::singleShot(900, &m, [&m, id] { m.openWindow(id); });
        } else {
            m.comeForward();
        }
    };
    // Requests are taken by the launcher that has the lock, and by one only: the file is moved to
    // a name of this process's own before it is read (should two launchers ever watch one place -
    // a lock set aside by hand - each request is done once), and a launcher that finds another's
    // name in the lock leaves requests alone. The directory is watched, and looked at every second
    // besides: a watch can miss what happens on some file systems.
    QFileSystemWatcher asked;
    QTimer askedToo;
    if (only.isLocked()) {
        QFile::remove(requestFile);
        asked.addPath(work);
        auto takeRequests = [&] {
            if (!QFile::exists(requestFile))
                return;
            qint64 pid = 0;
            QString host, program;
            QLockFile now(work + "/launcher.lock");
            if (now.getLockInfo(&pid, &host, &program) && pid != QCoreApplication::applicationPid())
                return;     // (the place is another launcher's now)
            const QString mine = requestFile + "." + QString::number(QCoreApplication::applicationPid());
            QFile::remove(mine);
            if (!QFile::rename(requestFile, mine))
                return;
            QFile f(mine);
            if (!f.open(QIODevice::ReadOnly))
                return;
            const QStringList lines = QString::fromUtf8(f.readAll()).split('\n', Qt::SkipEmptyParts);
            f.close();
            QFile::remove(mine);
            bool any = false;
            for (const QString &l : lines) {
                // (the desktop's leave for this window to come to the front, from the start that asks)
                if (l.startsWith(QLatin1String("token "))) {
                    qputenv("XDG_ACTIVATION_TOKEN", l.mid(6).trimmed().toUtf8());
                    continue;
                }
                any = true;
                request(l.section(' ', 0, 0), l.section(' ', 1));
            }
            if (!any)
                request(QString(), QString());
        };
        QObject::connect(&asked, &QFileSystemWatcher::directoryChanged, &m, takeRequests);
        QObject::connect(&askedToo, &QTimer::timeout, &m, takeRequests);
        askedToo.start(1000);
    }

    // For pictures and tests of the launcher: ANTHEM_MANAGER_PLAY="SECONDS WHAT ARG|...": select ID, start, stop, pause,
    // suspend (the marked machine's), show ID (its own window), tab NAME, settings set KEY VALUE / default KEY / show KEY
    // (settings.h), screen ... (the Screen tab's screen: ScreenView::play), log choose NAME / find TEXT,
    // rename, delete (the marked machine's, each with its question), appearance light|dark|system (for this run),
    // prefs FILE.png (the Preferences' picture), about, grab FILE.png, grabmodal FILE.png (the question in front),
    // field TEXT (typed into the question in front), press BUTTON (of the question in front), close (the launcher's window)
    play(envValue("MANAGER_PLAY"), &m, [&m](const QString &what, const QString &arg) {
        appearance::Mode mode = appearance::Mode::System;
        if (what == "select")
            m.selectId(arg);
        else if (what == "start")
            m.startSelected();
        else if (what == "stop")
            m.stopSelected();
        else if (what == "pause")
            m.pauseSelected();
        else if (what == "suspend")
            m.suspendSelected();
        else if (what == "rename")
            m.renameSelected();
        else if (what == "delete")
            m.deleteSelected();
        else if (what == "field")
            fillInFront(arg);
        else if (what == "show")
            m.openWindow(arg);
        else if (what == "tab")
            m.showTab(arg);
        else if (what == "settings")
            m.playSettings(arg.section(' ', 0, 0), arg.section(' ', 1));
        else if (what == "screen")
            m.playScreen(arg.section(' ', 0, 0), arg.section(' ', 1));
        else if (what == "term")        // the terminal of the tab in front: "term type TEXT", "term attach", "term connect" ... (Manager::playTerm)
            m.playTerm(arg.section(' ', 0, 0), arg.section(' ', 1));
        else if (what == "files")       // the Files tab: "files connect", "files remote FOLDER", "files select NAME" ... (files.h)
            m.playFiles(arg.section(' ', 0, 0), arg.section(' ', 1));
        else if (what == "laptop")      // the Laptop tab: "laptop drag charge 80 20", "laptop lid", "laptop press Sleep" ... (laptop.h)
            m.playLaptop(arg.section(' ', 0, 0), arg.section(' ', 1));
        else if (what == "wizard")      // "wizard begin", "wizard next", "wizard start", "wizard agree TEXT" ... (wizard::Page::play)
            m.playWizard(arg.section(' ', 0, 0), arg.section(' ', 1));
        else if (what == "new")         // the dialog for a new machine, as from the menu (it stays in front: grabmodal, press)
            m.playNew();
        else if (what == "log")
            m.playLog(arg.section(' ', 0, 0), arg.section(' ', 1));
        else if (what == "appearance" && appearance::parseMode(arg, &mode))
            appearance::Controller::get()->setForRun(mode, QStringLiteral("ANTHEM_MANAGER_PLAY"));
        else if (what == "prefs")
            m.playPreferences(arg);
        else if (what == "about")
            m.playAbout();
        else if (what == "grab")
            m.grab().save(arg);
        else if (what == "grabmodal") {
            if (QWidget *d = QApplication::activeModalWidget())
                d->grab().save(arg);
        } else if (what == "press")
            pressInFront(arg);
        else if (what == "close")
            m.close();
    });

    // --show ID: with that machine's own window open; --start ID: switched on first, as the Start button does
    // --selftest OUT.png [ID [TAB]]: the launcher's picture (after ANTHEM_SELFTEST_SECONDS, else 3.5; TAB: its
    // number or its name)
    // --selftest-new OUT.png [SECONDS]: the dialog for a new machine (ANTHEM_NEW_PLAY: things done in it)
    // --selftest-window ID OUT.png [SECONDS]: a machine's own window (ANTHEM_SCREEN_PLAY: things done to its screen)
    if ((args.value(1) == "--show" || args.value(1) == "--start") && args.size() >= 3) {
        request(args[1], args[2]);
    } else if (args.value(1) == "--selftest" && args.size() >= 3) {
        m.quiet = true;
        if (args.size() >= 4)
            m.selectId(args[3]);
        QTimer::singleShot(900, &m, [&] {
            bool number = false;
            const int tab = args.value(4, "0").toInt(&number);
            number ? m.showTab(tab) : m.showTab(args.value(4));
        });
        QTimer::singleShot(envSet("SELFTEST_SECONDS") ? int(envValue("SELFTEST_SECONDS").toDouble() * 1000) : 3500, &m, [&] { QApplication::exit(m.grab().save(args[2]) ? 0 : 1); });
    } else if (args.value(1) == "--selftest-new" && args.size() >= 3) {
        m.quiet = true;
        auto *d = new NewMachineDialog(&m);
        d->show();
        // ANTHEM_NEW_PLAY="SECONDS WHAT ARG|...": name TEXT, disk FILE, stick FILE, kind KIND, from HOW, make
        // (NewMachineDialog::play); grab FILE.png (the dialog)
        play(envValue("NEW_PLAY"), d, [d](const QString &what, const QString &arg) {
            if (what == "grab")
                d->grab().save(arg);
            else
                d->play(what, arg);
        });
        // (a "make" that ends with the machine made ends the program too, saying so)
        QObject::connect(d, &QDialog::finished, [d](int r) {
            printf("new: %s %s\n", r == QDialog::Accepted ? "made" : "closed", qPrintable(d->made));
            fflush(stdout);
            QTimer::singleShot(200, [] { QApplication::exit(0); });
        });
        QTimer::singleShot(int(args.value(3, "1.5").toDouble() * 1000), d, [&, d] { QApplication::exit(d->grab().save(args[2]) ? 0 : 1); });
    } else if (args.value(1) == "--selftest-window" && args.size() >= 4) {
        m.quiet = true;
        MachineWindow *w = m.openWindow(args[2]);
        if (size.size() == 2)
            w->resize(size[0].toInt(), size[1].toInt());
        // ANTHEM_WINDOW_PLAY="SECONDS WHAT ARG|...": things done in the window (MachineWindow::play: page, layout, panel,
        // type, attach, connect, files ..., and to its screen: move, click, key ...); grabmodal FILE.png, field TEXT,
        // press BUTTON (the question in front). ANTHEM_SCREEN_PLAY: the same, by its older name.
        QPointer<MachineWindow> win(w);
        play(envValue("WINDOW_PLAY") + QLatin1Char('|') + envValue("SCREEN_PLAY"), &m, [win](const QString &what, const QString &arg) {
            if (what == "grabmodal") {
                if (QWidget *d = QApplication::activeModalWidget())
                    d->grab().save(arg);
            } else if (what == "field")
                fillInFront(arg);
            else if (what == "press")
                pressInFront(arg);
            else if (win)
                win->play(what, arg);
        });
        QTimer::singleShot(int(args.value(4, "4").toDouble() * 1000), &m, [&, win] { QApplication::exit(win && win->grab().save(args[3]) ? 0 : 1); });
    }
    const int status = app.exec();
    anthem_keep_running();
    return status;
}
