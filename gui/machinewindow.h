// A machine's screen as a part of a window (ScreenPane: the live picture, the choice among its
// displays, what is said while there is no picture), and the machine's own window (MachineWindow):
// the screen filling it, a small toolbar - Start, Pause, Stop, a picture of the screen to a file,
// the picture's size, whether the keys go to the machine - and its state in the status bar.
// Closing the window does not stop the machine.
#pragma once
#include "widgets.h"
#include "shell.h"
#include "actions.h"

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
    bool on = false;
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

class MachineWindow : public QMainWindow
{
public:
    // changed: something was done to the machine here (the launcher's list is to be read again)
    MachineWindow(const QString &id, std::function<void()> changed) : id(id), changed(std::move(changed))
    {
        setAttribute(Qt::WA_DeleteOnClose);
        setWindowTitle(tr("Anthem"));
        resize(1120, 760);

        startAct = new QAction(themed("media-playback-start", QStyle::SP_MediaPlay), tr("Start"), this);
        startAct->setToolTip(tr("Switch the machine on"));
        pauseAct = new QAction(themed("media-playback-pause", QStyle::SP_MediaPause), tr("Pause"), this);
        stopAct = new QAction(themed("media-playback-stop", QStyle::SP_MediaStop), tr("Stop"), this);
        stopAct->setToolTip(tr("Switch the machine off, as by pulling its plug"));
        shotAct = new QAction(themed("camera-photo", QStyle::SP_DialogSaveButton), tr("Screenshot…"), this);
        shotAct->setToolTip(tr("Save the screen as it is now to a picture file"));
        fitAct = new QAction(themed("zoom-fit-best", QStyle::SP_TitleBarMaxButton), tr("Fit"), this);
        fitAct->setToolTip(tr("The screen as large as the window allows"));
        fitAct->setCheckable(true);
        oneAct = new QAction(themed("zoom-original", QStyle::SP_TitleBarNormalButton), tr("1:1"), this);
        oneAct->setToolTip(tr("One pixel of the window for each pixel of the screen"));
        oneAct->setCheckable(true);
        auto *sizes = new QActionGroup(this);
        sizes->addAction(fitAct);
        sizes->addAction(oneAct);
        keysAct = new QAction(themed("input-keyboard", QStyle::SP_ComputerIcon), tr("Grab keyboard"), this);
        keysAct->setCheckable(true);
        keysAct->setToolTip(tr("Every key goes to the machine, the window's own shortcuts too. A click on the screen does the same; %1 gives the keyboard back.").arg(ScreenView::wayOut()));

        pane = new ScreenPane(id);
        setCentralWidget(pane);
        const bool one = QSettings().value("window/zoom").toString() == "1";
        (one ? oneAct : fitAct)->setChecked(true);
        pane->setZoom(one ? 1 : 0);

        auto *bar = addToolBar(tr("Machine"));
        bar->setObjectName("machine-bar");
        bar->setMovable(false);
        bar->setToolButtonStyle(Qt::ToolButtonTextBesideIcon);
        bar->addActions({startAct, pauseAct, stopAct});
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

        stateLine = new QLabel;
        statusBar()->addWidget(stateLine, 1);
        keysLine = new QLabel;
        statusBar()->addPermanentWidget(keysLine);
        sayKeys(false);

        connect(startAct, &QAction::triggered, this, [this] { start(); });
        connect(pauseAct, &QAction::triggered, this, [this] {
            pauseMachine(this, this->id, !(state.paused || stateWord == "panicked"), [this] { done(); });
        });
        connect(stopAct, &QAction::triggered, this, [this] { stopMachine(this, this->id, name, [this] { done(); }); });
        connect(shotAct, &QAction::triggered, this, [this] { screenshot(); });
        connect(fitAct, &QAction::triggered, this, [this] { zoom(0); });
        connect(oneAct, &QAction::triggered, this, [this] { zoom(1); });
        connect(keysAct, &QAction::triggered, this, [this](bool on) { on ? pane->view()->takeKeyboard() : pane->view()->giveKeyboardBack(); });
        pane->onKeyboard = [this](bool here) { sayKeys(here); };
        pane->onDisplays = [this] { displays->follow(); };

        auto *t = new QTimer(this);
        connect(t, &QTimer::timeout, this, [this] { refresh(); });
        t->start(1500);
        showStatus(QJsonObject());
        refresh();
        restoreGeometry(QSettings().value("window/geometry").toByteArray());
    }

    ScreenPane *screenPane() const { return pane; }

protected:
    // (the machine goes on as it is: a window is only a look at it)
    void closeEvent(QCloseEvent *e) override
    {
        QSettings().setValue("window/geometry", saveGeometry());
        e->accept();
    }

private:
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
        pauseAct->setVisible(state.on);
        pauseAct->setText(held ? tr("Resume") : tr("Pause"));
        pauseAct->setIcon(held ? themed("media-playback-start", QStyle::SP_MediaPlay) : themed("media-playback-pause", QStyle::SP_MediaPause));
        pauseAct->setToolTip(held ? tr("Let the guest go on") : tr("Hold the guest still"));
        stopAct->setVisible(state.on);
        shotAct->setEnabled(pane->view()->live());
        pane->setStatus(s, state);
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
        keysLine->setText(here ? tr("The keys go to the machine. %1 gives the keyboard back.").arg(ScreenView::wayOut())
                               : tr("Click the screen to type into the machine."));
    }

    QString id, name, stateWord;
    shell::State state;
    std::function<void()> changed;
    ScreenPane *pane;
    DisplayChooser *displays;
    QAction *startAct, *pauseAct, *stopAct, *shotAct, *fitAct, *oneAct, *keysAct;
    QLabel *stateLine, *keysLine;
    bool busy = false, starting = false;
};
