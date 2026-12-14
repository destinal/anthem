// What becomes of the running machines when the launcher quits. Closed by a person with machines
// running, it asks: leave them running, switch them off and quit, or cancel - with "Always do
// this", kept as the Preferences' choice (Ask / Leave running / Switch off). Ended with nobody to
// ask - the session's end, SIGTERM / SIGINT / SIGHUP (a service's restart, a kill, a closed
// terminal) - nothing is asked: the kept choice is followed, and with none (Ask) the machines are
// LEFT RUNNING - a guest whose plug was pulled is the worse mistake.
//
// A machine left running runs in a process of its own, out of the launcher's group and cgroup
// (host/core detach.rs); the next launcher finds it running and shows it as any other. Only with
// "Switch off" chosen for every time is a machine the launcher starts tied to it
// (anthem_tie_starts), so that a crash or kill of the launcher switches it off too, as its user asked.
//
// From scribbler's quit.h (same author, GPL-2.0-or-later).
#pragma once
#include "widgets.h"
#include "shell.h"
#include <atomic>
#include <cstring>
#include <memory>
#include <thread>
#include <csignal>
#include <fcntl.h>
#include <unistd.h>

namespace quitting {

enum class Choice { Ask, Leave, Stop };

inline Choice remembered()
{
    const QString v = QSettings().value("preferences/on-quit").toString();
    return v == QLatin1String("leave") ? Choice::Leave : v == QLatin1String("stop") ? Choice::Stop : Choice::Ask;
}

// Kept, and the library told whether machines started from now on are tied to this program
inline void remember(Choice c)
{
    QSettings().setValue("preferences/on-quit", c == Choice::Leave ? "leave" : c == Choice::Stop ? "stop" : "ask");
    anthem_tie_starts(c == Choice::Stop ? 1 : 0);
}

// With nobody to ask: the kept choice; with none, left running
inline Choice unattended()
{
    const Choice c = remembered();
    return c == Choice::Ask ? Choice::Leave : c;
}

struct Machine
{
    QString id, name, state;
};

// The machines of this work folder that run now, as the library sees them (not the list's last look)
inline QList<Machine> runningNow()
{
    QList<Machine> out;
    const QJsonArray ms = take(anthem_machines_json())["machines"].toArray();
    for (const auto &v : ms) {
        const QJsonObject m = v.toObject();
        if (m["state"].toString() != QLatin1String("off")) {
            Machine p;
            p.id = m["id"].toString();
            p.name = m["name"].toString().isEmpty() ? p.id : m["name"].toString();
            p.state = m["state"].toString();
            out.append(p);
        }
    }
    return out;
}

// Switches them off, each on a thread of its own (a stop tells its QEMU to quit, then waits until
// it is gone). Returns when all are off or after `ms`; with a window to show it in (`parent`), a
// progress dialog meanwhile.
inline void stopAll(const QList<Machine> &machines, int ms, QWidget *parent)
{
    auto left = std::make_shared<std::atomic<int>>(int(machines.size()));
    for (const Machine &p : machines) {
        const QByteArray i = p.id.toUtf8();
        std::thread([i, left] {
            take(anthem_stop_json(i.constData()));
            left->fetch_sub(1);
        }).detach();
    }
    std::unique_ptr<QProgressDialog> shown;
    if (parent) {
        shown.reset(new QProgressDialog(machines.size() == 1 ? QObject::tr("Switching off \"%1\"…").arg(machines[0].name)
                                                             : QObject::tr("Switching off %1 machines…").arg(machines.size()),
                                        QString(), 0, int(machines.size()), parent));
        shown->setWindowModality(Qt::WindowModal);
        shown->setMinimumDuration(0);
        shown->setCancelButton(nullptr);
        shown->setValue(0);
    }
    QElapsedTimer t;
    t.start();
    while (left->load() > 0 && t.elapsed() < ms) {
        if (shown)
            shown->setValue(int(machines.size()) - left->load());
        QCoreApplication::processEvents(QEventLoop::ExcludeUserInputEvents, 50);
        QThread::msleep(20);
    }
}

// The question: "N machines are running", each with its state, and Leave them running / Switch
// them off and quit / Cancel. "Leave" is the default: nothing is lost by it.
class QuitDialog : public QDialog
{
public:
    QuitDialog(const QList<Machine> &machines, QWidget *parent) : QDialog(parent)
    {
        setWindowTitle(tr("Quit Anthem"));
        setObjectName("quit-dialog");
        auto *l = new QVBoxLayout(this);
        auto *top = new QHBoxLayout;
        auto *icon = new QLabel;
        icon->setPixmap(style()->standardIcon(QStyle::SP_MessageBoxQuestion).pixmap(40, 40));
        icon->setAlignment(Qt::AlignTop);
        top->addWidget(icon);
        auto *head = new QLabel(machines.size() == 1 ? tr("1 machine is running") : tr("%1 machines are running").arg(machines.size()));
        QFont f = head->font();
        f.setBold(true);
        f.setPointSizeF(f.pointSizeF() * 1.15);
        head->setFont(f);
        top->addWidget(head, 1);
        l->addLayout(top);
        list = new QTreeWidget;
        list->setHeaderLabels({tr("Machine"), tr("Now")});
        list->setRootIsDecorated(false);
        list->setSelectionMode(QAbstractItemView::NoSelection);
        list->setFocusPolicy(Qt::NoFocus);
        for (const Machine &p : machines) {
            auto *it = new QTreeWidgetItem(list, {p.name, shell::describe(p.state, QJsonObject(), false).words});
            it->setToolTip(0, p.id);
        }
        list->resizeColumnToContents(0);
        list->setColumnWidth(0, qMax(list->columnWidth(0) + 24, 160));
        list->setMaximumHeight(qMin(60 + 26 * int(machines.size()), 260));
        l->addWidget(list);
        auto *say = new QLabel(tr("Machines left running keep going without this window: the next time you open Anthem they are in its list, "
                                  "with their screens and logs. Switching one off pulls its plug - what macOS has not yet written to its disk is lost."));
        say->setWordWrap(true);
        l->addWidget(say);
        every = new QCheckBox(tr("Always do this (you can change it in Preferences)"));
        every->setObjectName("quit-every-time");
        l->addWidget(every);
        auto *bb = new QDialogButtonBox;
        leave = bb->addButton(tr("Leave them running"), QDialogButtonBox::AcceptRole);
        stop = bb->addButton(tr("Switch them off and quit"), QDialogButtonBox::DestructiveRole);
        bb->addButton(QDialogButtonBox::Cancel);
        leave->setDefault(true);
        leave->setFocus();
        connect(leave, &QPushButton::clicked, this, [this] { choose(Choice::Leave); });
        connect(stop, &QPushButton::clicked, this, [this] { choose(Choice::Stop); });
        connect(bb, &QDialogButtonBox::rejected, this, &QDialog::reject);
        l->addWidget(bb);
        setMinimumWidth(520);
    }

    Choice choice() const { return chosen; }
    bool everyTime() const { return every->isChecked(); }

private:
    void choose(Choice c)
    {
        chosen = c;
        accept();
    }

    QTreeWidget *list;
    QCheckBox *every;
    QPushButton *leave, *stop;
    Choice chosen = Choice::Ask;
};

// SIGTERM, SIGINT and SIGHUP, which end a Qt program at once by default (no quit, no word to its
// machines), are taken to the window's thread instead (a pipe the handler writes a byte into).
// SIGPIPE is ignored: a write to a machine's tie whose run has ended must not end the launcher.
class EndSignals : public QObject
{
public:
    EndSignals(std::function<void(int)> then, QObject *parent) : QObject(parent), then(std::move(then))
    {
        std::signal(SIGPIPE, SIG_IGN);
        if (::pipe(fds()) != 0)
            return;
        for (int k = 0; k < 2; k++) {
            ::fcntl(fds()[k], F_SETFD, FD_CLOEXEC);     // (not handed down to the machines' runs)
            ::fcntl(fds()[k], F_SETFL, ::fcntl(fds()[k], F_GETFL) | O_NONBLOCK);
        }
        auto *n = new QSocketNotifier(fds()[0], QSocketNotifier::Read, this);
        connect(n, &QSocketNotifier::activated, this, [this] {
            char c = 0;
            while (::read(fds()[0], &c, 1) == 1)
                if (this->then)
                    this->then(int(c));
        });
        struct sigaction sa;
        memset(&sa, 0, sizeof sa);
        sa.sa_handler = &EndSignals::caught;
        sigemptyset(&sa.sa_mask);
        sa.sa_flags = SA_RESTART;
        for (int s : {SIGTERM, SIGINT, SIGHUP})
            sigaction(s, &sa, nullptr);
    }

    static const char *name(int s) { return s == SIGTERM ? "SIGTERM" : s == SIGINT ? "SIGINT" : s == SIGHUP ? "SIGHUP" : "a signal"; }

private:
    static int *fds()
    {
        static int f[2] = {-1, -1};
        return f;
    }
    static void caught(int s)
    {
        const char c = char(s);
        if (::write(fds()[1], &c, 1) < 0) {
        }
    }
    std::function<void(int)> then;
};

} // namespace quitting
