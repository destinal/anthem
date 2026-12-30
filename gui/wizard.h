// Set-up, step by step: from nothing to a system disk machines are made from (`anthem setup`, here
// with a window). The launcher's right side while there is no machine and no system yet, and
// File > "Set up macOS…" later. Four steps: this computer (the library's doctor), which macOS and what
// the user has already (an Anathema checkout, Apple's installer image), the build - the library's fourteen
// steps, run as a job of its own that goes on when this window is closed - and the first machine.
// A page, not a dialog: the list of machines stays usable beside it.
//
// The build is followed by its events (anthem_setup_events_json, asked a few times a second): the
// whole of what is shown is made from them, so a window opened on a job that runs already shows
// the same as one that watched from the start. Apple's software is downloaded only after the user
// has read Apple's licence here and typed the agreement themselves: nothing is filled in for them.
//
// The frame - the steps along the top, the marks, the footer whose buttons change with the step
// and its state - is scribbler's wizard.h (same author, GPL-2.0-or-later).
#pragma once
#include <utility>
#include <QRegularExpression>
#include <QFormLayout>
#include <QtWidgets>
#include <QCryptographicHash>
#include <functional>
#include "widgets.h"
#include "shell.h"
#include "names.h"
#include "actions.h"

namespace wizard {

// "45 s", "7 min 10 s", "1 h 30 min"
inline QString duration(double s)
{
    const qint64 t = qRound64(qMax(0.0, s));
    if (t < 60)
        return QObject::tr("%1 s").arg(t);
    if (t < 3600)
        return t % 60 && t < 600 ? QObject::tr("%1 min %2 s").arg(t / 60).arg(t % 60) : QObject::tr("%1 min").arg(qRound(t / 60.0));
    return QObject::tr("%1 h %2 min").arg(t / 3600).arg(t % 3600 / 60, 2, 10, QChar('0'));
}

// "1,008"
inline QString count(double n) { return QLocale().toString(qint64(n)); }

// A path for words: the home folder as ~
inline QString shortPath(const QString &path)
{
    const QString home = QDir::homePath();
    return QDir::toNativeSeparators(home.size() > 1 && (path == home || path.startsWith(home + '/')) ? QStringLiteral("~") + path.mid(home.size()) : path);
}

// A level's mark: a round sign in the level's colours. "run" turns while it is shown (work going
// on); "user" is the wait for the person at the window.
class Mark : public QWidget
{
public:
    explicit Mark(const QString &level, QWidget *parent = nullptr) : QWidget(parent)
    {
        setFixedSize(20, 20);
        turn = new QTimer(this);
        turn->setInterval(80);
        connect(turn, &QTimer::timeout, this, [this] { update(); });
        setLevel(level);
    }
    void setLevel(const QString &l)
    {
        if (l == level)
            return;
        level = l;
        l == "run" ? turn->start() : turn->stop();
        update();
    }

protected:
    void paintEvent(QPaintEvent *) override
    {
        const shell::Look l = shell::look();
        QColor back = l.offBack, fore = l.link;
        QString sign = QStringLiteral("i");
        if (level == "ok") {
            back = l.okBack;
            fore = l.okText;
            sign = QStringLiteral("✓");
        } else if (level == "warn") {
            back = l.waitBack;
            fore = l.waitText;
            sign = QStringLiteral("!");
        } else if (level == "user") {
            back = l.waitBack;
            fore = l.waitText;
            sign = QStringLiteral("?");
        } else if (level == "stop" || level == "bad") {
            back = l.badBack;
            fore = l.badText;
            sign = QStringLiteral("✕");
        } else if (level == "run" || level == "wait") {
            sign = QString();
        }
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        if (level == "run") {
            // a ring with a part of it in the accent colour, going round once in 1.2 s
            const QRectF ring = QRectF(rect()).adjusted(3, 3, -3, -3);
            p.setBrush(Qt::NoBrush);
            p.setPen(QPen(l.line, 2.5));
            p.drawEllipse(ring);
            p.setPen(QPen(l.mark, 2.5, Qt::SolidLine, Qt::RoundCap));
            const int at = int(QDateTime::currentMSecsSinceEpoch() % 1200 * 360 / 1200);
            p.drawArc(ring, (90 - at) * 16, -100 * 16);
            return;
        }
        p.setPen(Qt::NoPen);
        p.setBrush(back);
        p.drawEllipse(rect().adjusted(1, 1, -1, -1));
        QFont f = font();
        f.setBold(true);
        f.setPixelSize(11);
        p.setFont(f);
        p.setPen(fore);
        p.drawText(rect(), Qt::AlignCenter, sign);
    }

private:
    QString level;
    QTimer *turn;
};

// The steps along the top: done ones ticked, the one at in the accent colour
class StepBar : public QWidget
{
public:
    QStringList names;
    int at = 0;
    explicit StepBar(const QStringList &names) : names(names) { setFixedHeight(40); }
    QSize sizeHint() const override { return QSize(620, 40); }

protected:
    void paintEvent(QPaintEvent *) override
    {
        const shell::Look l = shell::look();
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        int x = 22;
        for (int i = 0; i < names.size(); i++) {
            const QRect c(x, 9, 22, 22);
            QColor back = Qt::transparent, fore = l.softer, edge = l.line;
            if (i < at) {
                back = l.okBack;
                fore = l.okText;
                edge = l.okBack;
            } else if (i == at) {
                back = l.mark;
                fore = l.dark ? QColor(0x08, 0x11, 0x1c) : QColor(Qt::white);     // (on the mark's blue)
                edge = l.mark;
            }
            p.setPen(QPen(edge, 1));
            p.setBrush(back);
            p.drawEllipse(c);
            QFont f = font();
            f.setBold(true);
            p.setFont(f);
            p.setPen(fore);
            p.drawText(c, Qt::AlignCenter, i < at ? QStringLiteral("✓") : QString::number(i + 1));
            f.setBold(false);
            p.setFont(f);
            p.setPen(i == at ? l.text : i < at ? l.soft : l.softer);
            const int w = p.fontMetrics().horizontalAdvance(names[i]);
            p.drawText(QRect(x + 30, 9, w + 4, 22), Qt::AlignVCenter | Qt::AlignLeft, names[i]);
            x += 30 + w + 12;
            if (i < names.size() - 1) {
                p.setPen(QPen(l.line, 1));
                p.drawLine(x, 20, x + 30, 20);
                x += 42;
            }
        }
    }
};

// Everything in a layout goes, the widgets of the layouts inside it too
inline void clearLayout(QLayout *l)
{
    while (QLayoutItem *it = l->takeAt(0)) {
        if (it->layout())
            clearLayout(it->layout());
        delete it->widget();
        delete it;
    }
}

inline QLabel *wrapped(const QString &text = QString())
{
    auto *l = new QLabel(text);
    l->setWordWrap(true);
    l->setTextInteractionFlags(Qt::TextSelectableByMouse | Qt::LinksAccessibleByMouse);
    l->setTextFormat(Qt::PlainText);
    return l;
}

// (in one of the look's colours)
inline QLabel *wrapped(const QString &text, const QColor &colour)
{
    QLabel *l = wrapped(text);
    QPalette p = l->palette();
    p.setColor(QPalette::WindowText, colour);
    l->setPalette(p);
    return l;
}

inline QLabel *heading(const QString &text = QString(), double scale = 1.45)
{
    auto *l = new QLabel(text);
    QFont f = l->font();
    f.setPointSizeF(f.pointSizeF() * scale);
    f.setBold(true);
    l->setFont(f);
    l->setWordWrap(true);
    return l;
}

// A box of words in a level's colours (the note under the checks, an error of a call)
inline void tint(QLabel *box, const QString &level)
{
    const shell::Look l = shell::look();
    QColor back = l.okBack, fore = l.okText;
    if (level == "warn") {
        back = l.waitBack;
        fore = l.waitText;
    } else if (level == "stop") {
        back = l.badBack;
        fore = l.badText;
    } else if (level == "info") {
        back = l.offBack;
        fore = l.text;
    }
    box->setStyleSheet(QStringLiteral("QLabel { background: %1; color: %2; border-radius: 6px; padding: 8px 10px; }").arg(back.name(), fore.name()));
}

// ---------------------------------------------------------------------------------------------
// The job, as its events tell it

struct Step {
    QString id, title, about;
    int minutes = 0;            // about how long, as the plan has it
    bool licence = false;       // asks for a licence to be accepted
    QString state;              // todo, done, run, user (it waits for a licence's answer), failed
    double seconds = -1;        // how long it took, where the job said
    QString error, log;         // a failed one's: what went wrong, and its log file
    qint64 began = 0;           // when it started, in ms since 1970 (the event's "t"); 0: not known
};

// What a set-up job has said so far (anthem_setup_events_json), put together: the steps' states, what the
// running one is at, a licence it waits for, its end. Nothing here asks anything: events are given to it.
class Job
{
public:
    QList<Step> steps;
    QString current;            // the step that runs or waits
    QString status;             // its passing line (a download's progress)
    double leftSaid = -1;       // the seconds that line gives what it is at, and when it said so (-1: none)
    qint64 leftAt = 0;
    double done = -1, total = 0;        // its counted work (-1: none)
    QString what;               // ... and the item it is at
    QJsonObject licence;        // the licence it waits for an answer to (empty: none)
    bool any = false;           // it has said something
    qint64 pid = 0;             // the run's process, as its first event says (0: a run that did not say)
    bool ended = false, ok = false;
    QString error;              // an end that is not ok: why
    QStringList lines;          // what it said since they were last taken (the log's new lines)

    // The steps there are, as the plan has them; a step the job has not spoken of is as the plan says
    void setPlan(const QJsonArray &plan)
    {
        for (qsizetype n = 0; n < plan.size(); n++) {
            const QJsonObject p = plan[n].toObject();
            Step *s = step(p["id"].toString(), true);
            // (in the plan's order, whichever the job spoke of first)
            const qsizetype was = s - steps.data();
            if (was > n) {
                steps.move(was, n);
                s = &steps[n];
            }
            s->title = p["title"].toString();
            if (s->about.isEmpty())
                s->about = p["about"].toString();
            s->minutes = p["minutes"].toInt();
            s->licence = p["licence"].isString();
            if (!said.contains(s->id))
                s->state = p["state"].toString() == "done" ? QStringLiteral("done") : QStringLiteral("todo");
        }
    }

    // a new job, or none: what the last one said is forgotten (the steps stay, as the plan has them)
    void reset()
    {
        for (Step &s : steps)
            if (said.contains(s.id)) {
                s.state = QStringLiteral("todo");
                s.seconds = -1;
                s.error.clear();
                s.log.clear();
                s.began = 0;
            }
        said.clear();
        current.clear();
        status.clear();
        leftSaid = -1;
        what.clear();
        done = -1;
        total = 0;
        licence = QJsonObject();
        any = ended = ok = false;
        pid = 0;
        error.clear();
        lines.clear();
        samples.clear();
    }

    // live: the event was said while this window looked (its time is now); else it is from before
    void apply(const QJsonObject &e, bool live)
    {
        const QString kind = e["kind"].toString(), id = e["id"].toString();
        // (when it was said: the event's own time; from a run that gives none, now where this window looked)
        const qint64 now = QDateTime::currentMSecsSinceEpoch(), at = e["t"].isDouble() ? qint64(e["t"].toDouble() * 1000) : live ? now : 0;
        any = true;
        if (kind == "begin") {
            pid = qint64(e["pid"].toDouble());
        } else if (kind == "step") {
            Step *s = step(id, true);
            const QString state = e["state"].toString();
            said.insert(id);
            if (s->title.isEmpty())
                s->title = e["title"].toString();
            licence = QJsonObject();
            if (state == "start") {
                s->state = QStringLiteral("run");
                s->about = e["about"].toString(s->about);
                s->minutes = e["minutes"].toInt(s->minutes);
                s->began = at;
                s->seconds = -1;
                s->error.clear();
                current = id;
                status.clear();
                leftSaid = -1;
                what.clear();
                done = -1;
                total = 0;
                samples.clear();
            } else {
                s->state = state == "failed" ? QStringLiteral("failed") : QStringLiteral("done");      // (skipped: done before)
                if (e["seconds"].isDouble() && state != "skipped")
                    s->seconds = e["seconds"].toDouble();
                s->error = e["error"].toString();
                s->log = e["log"].toString();
                if (current == id) {
                    current.clear();
                    status.clear();
                }
            }
        } else if (kind == "line") {
            lines << e["text"].toString();
            answered(id);
        } else if (kind == "status") {
            status = e["text"].toString();
            leftSaid = at ? e["left_s"].toDouble(-1) : -1;
            leftAt = at;
            answered(id);
        } else if (kind == "progress") {
            done = e["done"].toDouble();
            total = e["total"].toDouble();
            what = e["what"].toString();
            // (how fast the counting goes is told from the last five minutes of it)
            if (at && (samples.isEmpty() || at - samples.last().first >= 1000)) {
                samples.append({at, done});
                while (samples.size() > 2 && at - samples[1].first > 300000)
                    samples.removeFirst();
            }
            answered(id);
        } else if (kind == "licence") {
            licence = e;
            if (Step *s = step(id, false))
                s->state = QStringLiteral("user");
        } else if (kind == "end") {
            if (ended)
                return;         // (a job has one end: its first)
            ended = true;
            ok = e["ok"].toBool();
            error = e["error"].toString();
            licence = QJsonObject();
            current.clear();
            status.clear();
        }
    }

    // The job is gone without having said its end (it was stopped): nothing runs, nothing is asked; the step it
    // was at is to do again
    void gone()
    {
        for (Step &s : steps)
            if (s.state == "run" || s.state == "user") {
                s.state = QStringLiteral("todo");
                s.began = 0;
                said.remove(s.id);
            }
        current.clear();
        status.clear();
        licence = QJsonObject();
        done = -1;
    }

    // Everything said before this window looked has been taken in: where the events gave no times, the rate
    // of counted work is measured from here
    void caughtUp()
    {
        if (done >= 0 && samples.isEmpty())
            samples.append({QDateTime::currentMSecsSinceEpoch(), done});
    }

    const Step *stepOf(const QString &id) const
    {
        for (const Step &s : steps)
            if (s.id == id)
                return &s;
        return nullptr;
    }
    int place(const QString &id) const
    {
        for (int i = 0; i < steps.size(); i++)
            if (steps[i].id == id)
                return i;
        return -1;
    }

    // How long the running step's counted work still takes at the rate seen so far, in seconds; -1: not
    // known (nothing counted, or looked at for too short a time)
    double secondsLeftInStep() const
    {
        if (done < 0 || total <= 0 || samples.size() < 2)
            return -1;
        const double ms = double(samples.last().first - samples.first().first), made = samples.last().second - samples.first().second;
        if (ms < 5000 || made < 2)
            return -1;
        return qMax(0.0, total - done) * ms / made / 1000.0;
    }

    // About how long everything not done takes, in minutes: what is left of the running step's usual time, but never
    // less than it says itself (what it counts or loads now may be only a part of it); and the steps after it
    int minutesLeftInAll() const
    {
        double minutes = 0;
        for (const Step &s : steps) {
            if (s.state == "todo" || s.state == "user" || s.state == "failed") {
                minutes += s.minutes;
            } else if (s.state == "run") {
                const qint64 now = QDateTime::currentMSecsSinceEpoch();
                const double gone = s.began ? double(now - s.began) / 60000.0 : 0;
                const double said = leftSaid < 0 ? 0 : leftSaid - double(now - leftAt) / 1000.0;
                minutes += qMax(qMax(1.0, s.minutes - gone), qMax(secondsLeftInStep(), said) / 60.0);
            }
        }
        return qCeil(minutes);         // (as the step's own line rounds)
    }

private:
    Step *step(const QString &id, bool make)
    {
        for (Step &s : steps)
            if (s.id == id)
                return &s;
        if (!make)
            return nullptr;
        Step s;
        s.id = id;
        s.state = QStringLiteral("todo");
        steps.append(s);
        return &steps.last();
    }
    // the step said something after its licence was asked: the question is answered, it runs again
    void answered(const QString &id)
    {
        const QString asked = licence["id"].toString();
        if (licence.isEmpty() || (asked != id && current != id))
            return;
        licence = QJsonObject();
        for (const QString &i : {asked, id})
            if (Step *s = step(i, false); s && s->state == "user")
                s->state = i == current ? QStringLiteral("run") : QStringLiteral("todo");
    }

    QSet<QString> said;                         // the steps the job has spoken of
    QList<QPair<qint64, double>> samples;       // (when, how much was done): the counted work of the last minutes
};

// How far set-up is, in a line, where the launcher shows another page than set-up's: a mark and a few words,
// clicked to go there
class Brief : public QFrame
{
public:
    std::function<void()> clicked;
    Brief()
    {
        setObjectName(QStringLiteral("shellCard"));
        setStyleSheet(shell::sheet(shell::look()));
        setCursor(Qt::PointingHandCursor);
        setToolTip(tr("Show set-up"));
        auto *h = new QHBoxLayout(this);
        h->setContentsMargins(10, 8, 10, 8);
        h->setSpacing(8);
        mark = new Mark(QStringLiteral("run"));
        h->addWidget(mark);
        words = new shell::OneLine;
        QFont f = words->font();
        f.setPixelSize(shell::look().small());
        words->setFont(f);
        words->setFixed(true);
        h->addWidget(words, 1);
    }
    void say(const QString &text, const QString &level)
    {
        words->setText(text);
        mark->setLevel(level);
        setAccessibleName(text);
    }

protected:
    void mousePressEvent(QMouseEvent *e) override
    {
        if (e->button() == Qt::LeftButton && clicked)
            clicked();
    }

private:
    Mark *mark;
    shell::OneLine *words;
};

// ---------------------------------------------------------------------------------------------
// The page

class Page : public QWidget
{
public:
    // what the launcher does for the page
    std::function<void(bool)> onActive;         // the steps are in front (true), or the welcome is (false)
    std::function<void()> onNewMachine;         // the dialog for a machine from image files
    std::function<void(const QString &, const QString &)> onFirstMade;      // the machine made here, and the console layout asked for
    std::function<void()> onChanged;            // the plan, or how far the job is, is another: brief() and the plan say what
    std::function<void(const QString &)> selectMachine, startMachineOf;     // mark a machine in the list; switch it on

    Page()
    {
        names = {tr("Host check"), tr("macOS"), tr("Build"), tr("Done")};
        auto *v = new QVBoxLayout(this);
        v->setContentsMargins(0, 0, 0, 0);
        outer = new QStackedWidget;
        v->addWidget(outer);
        setStyleSheet(shell::sheet(shell::look()));
        buildWelcome();
        buildSteps();
        // the job is asked for what it said a few times a second while it runs, now and then while none does
        pollTimer = new QTimer(this);
        connect(pollTimer, &QTimer::timeout, this, [this] { poll(); });
        pollTimer->start(330);
        planTimer = new QTimer(this);
        connect(planTimer, &QTimer::timeout, this, [this] {
            if (isVisible() || ++planSkipped >= 3)
                askPlan();
        });
        planTimer->start(3000);
        // what is said of time passing: said again four times a second
        auto *tick = new QTimer(this);
        connect(tick, &QTimer::timeout, this, [this] {
            if (isVisible() && outer->currentIndex() == 1 && at == 2)
                drawNow();
        });
        tick->start(250);
        askPlan();
        poll();
    }

    bool stepsInFront() const { return outer->currentIndex() == 1; }
    bool planKnown() const { return plan.contains("steps"); }
    QJsonObject planNow() const { return plan; }
    // nothing to make machines from yet, and nothing under way: what a launcher without machines shows the welcome for
    bool nothingYet() const
    {
        for (const auto &v : plan["versions"].toArray())
            if (v.toObject()["ready"].toBool())
                return false;
        return planKnown() && !plan["ready"].toBool() && plan["systems"].toArray().isEmpty();
    }
    bool jobRunning() const { return running; }
    // The system virtual machines can be made from, in words; empty: none yet
    QString readyLabel() const
    {
        if (plan["ready"].toBool())
            return plan["macos"].toObject()["label"].toString();
        for (const auto &v : plan["versions"].toArray())
            if (v.toObject()["ready"].toBool())
                return v.toObject()["label"].toString();
        return QString();
    }

    // The welcome page, the steps left as they are behind it
    void showWelcome()
    {
        outer->setCurrentIndex(0);
        drawWelcome();
        if (onActive)
            onActive(false);
    }

    // A new installation, as the page for a new machine has it: {"name", "settings", "disk_size", "layout"}. Kept until
    // the machine is made from it, also when the window was closed in between (the set-up takes a while)
    void install(const QJsonObject &machine)
    {
        QSettings().setValue("setup/machine", QString::fromUtf8(QJsonDocument(machine).toJson(QJsonDocument::Compact)));
        nameEdit->setText(machine["name"].toString());
        begin();
        // (a system is there already, and another is asked for: from its first step)
        if (at == 3 && !running)
            goTo(0);
    }
    static QJsonObject machineAsked() { return QJsonDocument::fromJson(QSettings().value("setup/machine").toString().toUtf8()).object(); }

    // From the File menu and the welcome's button: the build where a job runs or has something to say,
    // the last step where a system is ready, else from the first step
    void begin()
    {
        outer->setCurrentIndex(1);
        if (onActive)
            onActive(true);
        if (running || !job.licence.isEmpty() || (job.any && !(job.ended && job.ok)))
            goTo(2);
        else if (plan["ready"].toBool())
            goTo(3);
        else
            goTo(0);
    }
    // ... and straight to the build (the launcher's "set-up is running")
    void showBuild()
    {
        outer->setCurrentIndex(1);
        if (onActive)
            onActive(true);
        goTo(2);
    }

    // How far set-up is, in a line, for where the launcher shows another page; level: run, user (it waits
    // for the person), stop (it failed), ok (it ended well and was not looked at since), or empty: nothing to say
    QString brief(QString *level) const
    {
        const int n = job.place(job.current);
        if (!job.licence.isEmpty()) {
            *level = QStringLiteral("user");
            return tr("Set-up waits: a licence to accept");
        }
        if (running && foreign) {
            *level = QStringLiteral("run");
            return tr("Set-up is running (started elsewhere)");
        }
        if (running) {
            *level = QStringLiteral("run");
            QString t = n >= 0 ? tr("Set-up: step %1 of %2").arg(n + 1).arg(job.steps.size()) : tr("Set-up is running");
            if (job.done >= 0 && job.total > 0)
                t += QStringLiteral(" · %1/%2").arg(count(job.done), count(job.total));
            return t;
        }
        if (job.ended && !seenEnd) {
            *level = job.ok ? QStringLiteral("ok") : QStringLiteral("stop");
            return job.ok ? tr("%1 is ready").arg(plan["macos"].toObject()["label"].toString()) : tr("Set-up stopped: a step failed");
        }
        level->clear();
        return QString();
    }

    // For pictures and tests, done as by hand: "begin", "welcome", "build", "goto N", "next", "back", "check",
    // "text" (every text in view, for tests), "start", "stop" (its question follows), "agree TEXT" (typed into the licence's field), "accept", "decline",
    // "hand", "auto", "channel ID", "parts build|released", "source FOLDER", "account USER PASSWORD", "log" (shown or hidden), "name TEXT", "create", "startmade", "showmade",
    // "say" (one line on stdout for tests: the step, Next's words and state, the footer's words, the password's field, the machine's name)
    void play(const QString &what, const QString &arg)
    {
        if (what == "begin")
            begin();
        else if (what == "welcome")
            showWelcome();
        else if (what == "build")
            showBuild();
        else if (what == "goto")
            goTo(arg.toInt());
        else if (what == "hand" || what == "auto")
            (what == "hand" ? handInstall : autoInstall)->click();
        else if (what == "channel")         // "channel stable|experimental"
            chooseChannel(arg);
        else if (what == "parts")           // "parts build|released"
            (arg == "build" ? partsBuild : partsReleased)->click();
        else if (what == "source") {        // "source FOLDER": where the parts are built from
            buildFrom(arg);
        }
        else if (what == "account") {       // "account USER PASSWORD"
            userEdit->setText(arg.section(' ', 0, 0));
            passEdit->setText(arg.section(' ', 1));
            passAgain->setText(arg.section(' ', 1));
        }
        else if (what == "tick")            // "tick helper", "tick autologin"
            (arg == "helper" ? helper : autologin)->click();
        else if (what == "next")
            next->click();
        else if (what == "back")
            back->click();
        else if (what == "check")
            checkHost();
        else if (what == "start")
            start();
        else if (what == "stop")
            stop();
        else if (what == "agree")
            agreeEdit->setText(arg);
        else if (what == "accept")
            acceptButton->click();
        else if (what == "decline")
            declineButton->click();
        else if (what == "say") {
            QStringList words;
            for (const QLabel *l : findChildren<QLabel *>())
                if (extras->indexOf(l) >= 0)
                    words << l->text();
            const bool seen = !passEdit->visibleRegion().isEmpty();
            printf("wizard: step %d, %s %s, \"%s\", password field %s%s; machine \"%s\"; %s\n", at, qPrintable(next->text()), next->isEnabled() ? "on" : "off", qPrintable(words.join(' ')),
                   seen ? "seen" : "not seen", passEdit->hasFocus() ? " and focused" : "", qPrintable(nameEdit->text()), qPrintable(welcomeDisk->text()));
            fflush(stdout);
        }
        else if (what == "text") {          // every text in view in this window, on one line
            QStringList words;
            for (const QLabel *l : window()->findChildren<QLabel *>())
                if (l->isVisible() && !l->text().isEmpty())
                    words << l->text();
            for (const QAbstractButton *b : window()->findChildren<QAbstractButton *>())
                if (b->isVisible() && !b->text().isEmpty())
                    words << '[' + b->text() + ']';
            printf("wizard: %s\n", qPrintable(words.join(QStringLiteral(" | ")).replace('\n', ' ')));
            fflush(stdout);
        }
        else if (what == "log")
            logToggle->click();
        else if (what == "name")
            nameEdit->setText(arg);
        else if (what == "create")
            createFirst();
        else if (what == "startmade" && startMachineOf && !madeId.isEmpty())
            startMachineOf(madeId);
        else if (what == "showmade" && !madeId.isEmpty()) {
            showWelcome();
            if (selectMachine)
                selectMachine(madeId);
        }
    }

protected:
    void showEvent(QShowEvent *e) override
    {
        QWidget::showEvent(e);
        askPlan();
        draw();
    }

private:
    QWidget *scrolled(QWidget *inner)
    {
        auto *s = new QScrollArea;
        s->setWidgetResizable(true);
        s->setFrameShape(QFrame::NoFrame);
        s->setWidget(inner);
        return s;
    }
    QFrame *card()
    {
        auto *f = new QFrame;
        f->setObjectName(QStringLiteral("shellCard"));
        return f;
    }
    QPushButton *plainButton(const QString &text)
    {
        auto *b = new QPushButton(text);
        b->setProperty("shell", "plain");
        return b;
    }
    QLineEdit *findField()
    {
        auto *e = new QLineEdit;
        e->setProperty("shell", "find");
        return e;
    }
    // A line across the page, in the colour of the cards' edges
    static QFrame *rule()
    {
        auto *f = new QFrame;
        f->setFrameShape(QFrame::HLine);
        f->setFrameShadow(QFrame::Plain);
        QPalette p = f->palette();
        p.setColor(QPalette::WindowText, shell::look().line);
        f->setPalette(p);
        return f;
    }
    QPushButton *mainButton(const QString &text)
    {
        auto *b = new QPushButton(text);
        b->setProperty("shell", "main");
        b->setCursor(Qt::PointingHandCursor);
        return b;
    }

    // ---- what the library knows: the plan, the job's events

    void askPlan()
    {
        planSkipped = 0;
        if (planBusy) {
            planAgain = true;       // (the answer under way may be of before what this one is asked for)
            return;
        }
        planBusy = true;
        async(this, [] { return take(anthem_setup_plan_json()); }, [this](const QJsonObject &r) {
            planBusy = false;
            if (std::exchange(planAgain, false))
                return askPlan();
            if (!r["ok"].toBool())
                return;
            const bool other = r != whole;
            takePlan(r);
            // the build ended well while it was watched, and there is a system: on to the first machine
            if (advance && plan["ready"].toBool() && stepsInFront() && at == 2) {
                advance = false;
                return goTo(3);
            }
            advance = false;
            if (other) {
                draw();
                if (onChanged)
                    onChanged();
            }
        });
    }

    void poll()
    {
        if (pollBusy)
            return;
        pollBusy = true;
        const quint64 asked = from, reading = readings;
        async(this, [asked] { return take(anthem_setup_events_json(asked)); }, [this, asked, reading](const QJsonObject &r) {
            pollBusy = false;
            // (asked of a job that is read anew since: its answer is of what is forgotten)
            if (!r["ok"].toBool() || reading != readings)
                return;
            const quint64 next = quint64(r["next"].toDouble());
            const QJsonArray events = r["events"].toArray();
            bool runs = r["running"].toBool();
            // (a job started here a moment ago may not hold the work folder yet: it is taken to run until it does,
            // says something, or five seconds have passed)
            if (awaited.isValid()) {
                if (runs || !events.isEmpty() || awaited.elapsed() > 5000)
                    awaited.invalidate();
                else
                    runs = true;
            }
            // Another job than the one read so far: its events start anew - fewer than were read, or a job runs
            // (or has spoken) where none ran. Read from its first.
            if (caught && (next < asked || (!running && (runs || !events.isEmpty())))) {
                forget();
                running = runs;
                return poll();
            }
            const bool wasEnded = job.ended, hadLicence = !job.licence.isEmpty();
            const QString wasAt = job.current;
            for (const auto &e : events)
                job.apply(e.toObject(), caught);
            from = next;
            const bool first = !caught;
            if (!caught) {
                caught = true;
                job.caughtUp();
            }
            const bool wasRunning = running;
            running = runs;
            // a run this window cannot follow: one that holds the lock and says nothing here (anthem setup run in a terminal)
            const bool wasForeign = foreign;
            if (running && !awaited.isValid() && (!job.any || job.ended)) {
                if (!silent.isValid())
                    silent.start();
                foreign = silent.elapsed() > 3000;
            } else {
                silent.invalidate();
                foreign = false;
            }
            if (foreign != wasForeign) {
                draw();
                if (onChanged)
                    onChanged();
            }
            // (also a job found dead by a window opened afterwards: its step must not look as if it were running)
            if ((wasRunning || first) && !running && job.any && !job.ended)
                job.gone();
            if (!job.lines.isEmpty()) {
                for (const QString &l : std::as_const(job.lines))
                    logView->appendPlainText(l);
                job.lines.clear();
                logScrolls();
            }
            pollTimer->setInterval(running ? 330 : 2000);
            const bool news = !events.isEmpty() || wasRunning != running;
            if (job.ended && !wasEnded) {
                // (its end is seen where the build is in front; else the launcher says it until it is looked at -
                // also one that came while no window was open, once)
                if (isVisible() && stepsInFront() && at >= 2)
                    sawEnd();
                else
                    seenEnd = QSettings().value("setup/end-seen").toString() == endKey();
                advance = job.ok && seenEnd && at == 2;
                askPlan();
            }
            if (wasRunning != running)
                askPlan();
            if (!news)
                return;
            // a licence asked for, or answered; the job's end: the page for it, and the footer's buttons
            if (hadLicence != !job.licence.isEmpty() || job.ended != wasEnded || wasRunning != running || wasAt != job.current)
                draw();
            else if (stepsInFront() && at == 2)
                drawNow();
            if (onChanged)
                onChanged();
        });
    }

    // The log's view where its reader left it, after lines were added or it came into view: at its end unless
    // they scrolled up, and not pushed sideways by a long line
    void logScrolls()
    {
        QTimer::singleShot(0, logView, [this] {
            if (logFollows)
                logView->verticalScrollBar()->setValue(logView->verticalScrollBar()->maximum());
            logView->horizontalScrollBar()->setValue(logSideways);
        });
    }

    // The job's end was looked at: the launcher's line about it goes, in this window and the next
    QString endKey() const { return QStringLiteral("%1|%2|%3").arg(plan["system"].toString()).arg(from).arg(job.error); }
    void sawEnd()
    {
        seenEnd = true;
        QSettings().setValue("setup/end-seen", endKey());
    }

    // what the last job said is forgotten here (a new one is read from its first event)
    void forget()
    {
        job.reset();
        startedHere = false;
        readings++;
        from = 0;
        caught = false;
        seenEnd = true;
        answer.clear();
        shownLicence.clear();
        logView->clear();
        logFollows = true;
        logSideways = 0;
    }

    // ---- the welcome page

    void buildWelcome()
    {
        auto *w = new QWidget;
        auto *v = new QVBoxLayout(w);
        v->setContentsMargins(46, 40, 46, 30);
        v->setSpacing(16);
        v->addWidget(heading(tr("Set up macOS 27")));
        auto *c = card();
        c->setMaximumWidth(760);
        auto *cv = new QVBoxLayout(c);
        cv->setContentsMargins(18, 16, 18, 16);
        cv->setSpacing(12);
        auto *rows = new QGridLayout;
        rows->setHorizontalSpacing(12);
        rows->setVerticalSpacing(10);
        rows->setColumnStretch(1, 1);
        const auto row = [&](int n, Mark **mark, QLabel **text) {
            *mark = new Mark(QStringLiteral("info"));
            *text = wrapped();
            rows->addWidget(*mark, n, 0, Qt::AlignTop);
            rows->addWidget(*text, n, 1);
        };
        Mark *m = nullptr;
        row(0, &welcomeTimeMark, &welcomeTime);
        row(1, &welcomeDiskMark, &welcomeDisk);
        row(2, &m, &welcomeLicence);
        welcomeLicence->setText(tr("Apple's software is downloaded only after you have read and accepted Apple's licences yourself."));
        cv->addLayout(rows);
        auto *buttons = new QHBoxLayout;
        welcomeGo = mainButton(tr("Set up macOS"));
        connect(welcomeGo, &QPushButton::clicked, this, [this] { begin(); });
        buttons->addWidget(welcomeGo);
        auto *byHand = new QPushButton(tr("Import a disk image…"));
        byHand->setProperty("shell", "plain");
        connect(byHand, &QPushButton::clicked, this, [this] { if (onNewMachine) onNewMachine(); });
        buttons->addWidget(byHand);
        buttons->addStretch(1);
        cv->addLayout(buttons);
        v->addWidget(c);
        v->addStretch(1);
        outer->addWidget(scrolled(w));
    }

    void drawWelcome()
    {
        const int minutes = plan["minutes_left"].toInt();
        const QString system = shortPath(plan["system"].toString());
        if (!planKnown()) {
            welcomeTime->setText(tr("Reading the state of the set-up…"));
            welcomeDisk->setText(QString());
        } else if (running) {
            welcomeTime->setText(tr("Set-up is running."));
        } else if (plan["ready"].toBool()) {
            welcomeTime->setText(tr("%1 is set up and ready to use.").arg(plan["macos"].toObject()["label"].toString()));
        } else {
            int todo = 0;
            for (const auto &s : plan["steps"].toArray())
                todo += s.toObject()["state"].toString() != "done";
            welcomeTime->setText(tr("%1: about %2 (%3), most of it unattended.").arg(plan["macos"].toObject()["label"].toString(), duration(minutes * 60.0), todo == 1 ? tr("1 step") : tr("%1 steps").arg(todo)));
        }
        welcomeTimeMark->setLevel(running ? QStringLiteral("run") : plan["ready"].toBool() ? QStringLiteral("ok") : QStringLiteral("info"));
        if (planKnown()) {
            const bool known = plan["free_gb"].isDouble();
            const int needs = plan["needs_gb"].toInt(), free = plan["free_gb"].toInt();
            // (a set-up that runs or is done needs nothing more: 0 is no need to tell)
            welcomeDisk->setText(needs == 0 ? known ? tr("%1 GB are free in %2.").arg(free).arg(system) : QString()
                                 : !known ? tr("Needs about %1 GB in %2.").arg(needs).arg(system)
                                 : free < needs ? tr("Needs about %1 GB; only %2 GB are free in %3.").arg(needs).arg(free).arg(system)
                                                : tr("Needs about %1 GB; %2 GB are free in %3.").arg(needs).arg(free).arg(system));
            welcomeDiskMark->setLevel(known && free < needs ? QStringLiteral("warn") : known ? QStringLiteral("ok") : QStringLiteral("info"));
        }
        welcomeGo->setText(running || job.any ? tr("Show set-up") : plan["ready"].toBool() ? tr("Create virtual machine") : tr("Set up macOS"));
    }

    // ---- the steps' frame

    void buildSteps()
    {
        auto *w = new QWidget;
        auto *v = new QVBoxLayout(w);
        v->setContentsMargins(0, 0, 0, 0);
        v->setSpacing(0);
        auto *head = new QHBoxLayout;
        head->setContentsMargins(16, 12, 16, 8);
        auto *title = new QLabel(tr("Set up macOS"));
        stepsTitle = title;
        QFont f = title->font();
        f.setPointSizeF(f.pointSizeF() * 1.3);
        f.setBold(true);
        title->setFont(f);
        head->addWidget(title);
        head->addStretch(1);
        auto *close = plainButton(tr("Close"));
        close->setToolTip(tr("What is done stays done; a build that is running goes on"));
        connect(close, &QPushButton::clicked, this, [this] { showWelcome(); });
        head->addWidget(close);
        v->addLayout(head);
        bar = new StepBar(names);
        v->addWidget(bar);
        v->addWidget(rule());
        pages = new QStackedWidget;
        pages->addWidget(scrolled(buildHost()));
        pages->addWidget(scrolled(buildHave()));
        pages->addWidget(buildBuild());
        pages->addWidget(scrolled(buildDone()));
        v->addWidget(pages, 1);
        v->addWidget(rule());
        auto *foot = new QHBoxLayout;
        foot->setContentsMargins(16, 8, 16, 10);
        foot->setSpacing(8);
        back = plainButton(tr("Back"));
        connect(back, &QPushButton::clicked, this, [this] { goTo(qMax(0, at - 1)); });
        foot->addWidget(back);
        extrasBox = new QWidget;
        extras = new QHBoxLayout(extrasBox);
        extras->setContentsMargins(0, 0, 0, 0);
        extras->setSpacing(8);
        foot->addWidget(extrasBox);
        foot->addStretch(1);
        next = mainButton(tr("Next"));
        next->setDefault(true);
        connect(next, &QPushButton::clicked, this, [this] { forward(); });
        foot->addWidget(next);
        v->addLayout(foot);
        outer->addWidget(w);
    }

    QPushButton *extra(const QString &text, std::function<void()> f)
    {
        auto *b = plainButton(text);
        connect(b, &QPushButton::clicked, this, f);
        extras->addWidget(b);
        return b;
    }
    // words beside the footer's buttons
    void extra(const QString &text)
    {
        auto *hint = new QLabel(text);
        QPalette p = hint->palette();
        p.setColor(QPalette::WindowText, shell::look().softer);
        hint->setPalette(p);
        extras->addWidget(hint);
    }

    void goTo(int i)
    {
        at = i;
        bar->at = i;
        bar->update();
        pages->setCurrentIndex(i);
        if (i == 0 && !hostAsked)
            checkHost();
        else if (i == 1)
            askParts();
        else if (i >= 2 && job.ended)
            sawEnd();
        if (i == 3)
            askPlan();
        draw();
        if (onChanged)
            onChanged();
    }

    void forward()
    {
        if (at == 0) {
            goTo(1);
        } else if (at == 1) {
            bool good = true;
            if (wantsAccount())
                accountWrong(&good);
            if (good)
                goTo(2);
            else
                showAccount();
        } else if (at == 2) {
            if (plan["ready"].toBool() && !running && !failed())
                goTo(3);
            else if (bool good = true; wantsAccount() && (accountWrong(&good), !good)) {
                goTo(1);        // (going on after a stop: the password is not kept anywhere)
                showAccount();
            }
            else
                start();
        } else if (at == 3) {
            if (startMachineOf && !madeId.isEmpty())
                startMachineOf(madeId);
        }
    }

    // The run is a job: one started from a window, which is stopped from a window and takes a licence's answer
    // from one. A run started in a terminal says its events too, but asks in its terminal and is ended there.
    // (A job writes its process number into the system folder's job.pid; the run's first event has the run's.
    // Until the library says which it is, this is how it is told: a Stop sent to another run's old number
    // would be sent to the wrong process.)
    bool isJob() const
    {
        if (startedHere)
            return true;
        QFile f(plan["system"].toString() + QStringLiteral("/job.pid"));
        if (!f.open(QIODevice::ReadOnly))
            return false;
        // (a run that does not say its number - an older library's - is taken for the job there was)
        return !job.pid || QString::fromLatin1(f.readAll()).trimmed().toLongLong() == job.pid;
    }

    // The plan as it was asked; for whoever installs macOS in the machine, only the installer has to be there
    void takePlan(const QJsonObject &asked)
    {
        plan = whole = asked;
        drawChannels();
        if (byHand()) {
            QJsonArray steps;
            for (const auto &s : whole["steps"].toArray())
                if (s.toObject()["id"].toString() == "get")
                    steps << s;
            const bool here = plan["installer"].isString();
            plan["steps"] = steps;
            plan["ready"] = here;
            plan["minutes_left"] = here ? 0 : steps.at(0).toObject()["minutes"].toInt();
            plan["needs_gb"] = here ? 0 : 4;
        }
        job.setPlan(plan["steps"].toArray());
    }
    // the last job ended with a step that failed (and nothing was started since)
    bool failed() const { return job.ended && !job.ok; }
    // a job that was started here and no longer runs, without having said its end: it was stopped
    bool stopped() const { return job.any && !job.ended && !running && caught; }

    // everything the page in front shows, and the footer
    void draw()
    {
        // (which one, once it is known: said in every step)
        const QString label = plan["macos"].toObject()["label"].toString();
        stepsTitle->setText(label.isEmpty() ? tr("Set up macOS") : tr("Set up %1").arg(label));
        if (outer->currentIndex() == 0)
            drawWelcome();
        else if (at == 1)
            drawHave();
        else if (at == 2)
            drawBuild();
        else if (at == 3)
            drawDone();
        foot();
    }

    // the footer as the step and its state have it
    void foot()
    {
        clearLayout(extras);
        back->setVisible(at > 0);
        back->setEnabled(true);
        next->setVisible(true);
        next->setEnabled(true);
        next->setText(tr("Next"));
        if (at == 0) {
            next->setEnabled(doctor.contains("checks") && stops() == 0);
            extra(tr("Check again"), [this] { checkHost(); });
        } else if (at == 1) {
            bool good = true;
            if (wantsAccount())
                accountWrong(&good);
            next->setEnabled(!(wantsAccount() && partsStop()));
            // (the account may lie below the edge of the window: said here, and Next leads to it)
            if (!good)
                extra(accountMissing());
        } else if (at == 2) {
            const bool busy = running || !job.licence.isEmpty();
            if (busy) {
                back->setVisible(false);        // (what there is already is not changed under a running job)
                next->setVisible(false);
                if (!foreign && isJob())
                    extra(tr("Stop"), [this] { stop(); });
                extra(!foreign && !isJob() ? plan.isEmpty() ? QString() : tr("Started in a terminal: it is stopped there.") : tr("You can close this window: set-up goes on."));
            } else if (failed()) {
                next->setText(tr("Try again"));
            } else if (plan["ready"].toBool()) {
                next->setText(tr("Next"));
            } else {
                int done = 0;
                for (const Step &s : std::as_const(job.steps))
                    done += s.state == "done";
                next->setText(done ? tr("Resume") : tr("Start"));
                next->setEnabled(planKnown() && !starting);
            }
        } else if (at == 3) {
            next->setVisible(!madeId.isEmpty());
            next->setText(tr("Start %1").arg(madeName));
            if (!madeId.isEmpty())
                extra(tr("Show in library"), [this] {
                    showWelcome();
                    if (selectMachine)
                        selectMachine(madeId);
                });
        }
    }

    // ---- step 1: this computer

    QWidget *buildHost()
    {
        auto *w = new QWidget;
        auto *v = new QVBoxLayout(w);
        v->setContentsMargins(24, 18, 24, 18);
        v->setSpacing(12);
        hostTitle = heading(tr("Checking the host…"));
        v->addWidget(hostTitle);
        auto *box = new QFrame;
        box->setObjectName("checks");
        box->setStyleSheet(QStringLiteral("QFrame#checks { border: 1px solid %1; border-radius: 8px; }").arg(shell::look().line.name()));
        checksGrid = new QGridLayout(box);
        checksGrid->setContentsMargins(12, 8, 12, 8);
        checksGrid->setHorizontalSpacing(12);
        checksGrid->setVerticalSpacing(10);
        checksGrid->setColumnStretch(2, 1);
        v->addWidget(box);
        hostNote = wrapped();
        hostNote->hide();
        v->addWidget(hostNote);
        v->addStretch(1);
        return w;
    }

    int stops() const
    {
        int n = 0;
        for (const auto &c : doctor["checks"].toArray())
            n += c.toObject()["level"].toString() == "stop";
        return n;
    }

    void checkHost()
    {
        hostAsked = true;
        hostTitle->setText(tr("Checking the host…"));
        doctor = QJsonObject();
        foot();
        async(this, [] { return take(anthem_doctor_json()); }, [this](const QJsonObject &r) {
            doctor = r;
            drawChecks();
        });
    }

    // The checks as this page has them: those of zero copy in one line (`anthem doctor` has each), and the version's
    // without the commands for another one
    static QJsonArray shortened(const QJsonArray &all)
    {
        QJsonArray out;
        QJsonObject zero;
        QStringList lacks, why;
        for (const auto &v : all) {
            QJsonObject c = v.toObject();
            const QString id = c["id"].toString();
            if (id == "macos")
                c["detail"] = QString();
            if (!id.startsWith("zc-")) {
                out.append(c);
                continue;
            }
            if (id == "zc-route")
                continue;               // (of no use without a Vulkan guest)
            const QString level = c["level"].toString();
            if (zero.isEmpty() || (zero["level"] == "ok" && level != "ok") || (zero["level"] == "info" && level == "warn"))
                zero["level"] = level;
            if (level != "ok") {
                lacks << c["what"].toString().section(QStringLiteral(": "), 1);
                if (!why.contains(c["detail"].toString()))
                    why << c["detail"].toString();
            }
        }
        if (!zero.isEmpty()) {
            zero["what"] = tr("Zero-copy display");
            zero["says"] = lacks.isEmpty() ? tr("available for 3D acceleration") : tr("not available for 3D acceleration: %1").arg(lacks.join(QStringLiteral(", ")));
            zero["detail"] = why.join(' ');
            out.append(zero);
        }
        return out;
    }

    void drawChecks()
    {
        clearLayout(checksGrid);
        const shell::Look l = shell::look();
        int row = 0, warns = 0;
        for (const auto &cv : shortened(doctor["checks"].toArray())) {
            const QJsonObject c = cv.toObject();
            const QString level = c["level"].toString();
            warns += level == "warn" || level == "stop";
            checksGrid->addWidget(new Mark(level), row, 0, Qt::AlignTop);
            auto *what = new QLabel(c["what"].toString());
            QFont bf = what->font();
            bf.setBold(true);
            what->setFont(bf);
            what->setMinimumWidth(170);
            checksGrid->addWidget(what, row, 1, Qt::AlignTop);
            auto *words = new QVBoxLayout;
            words->setSpacing(2);
            words->addWidget(wrapped(shortPath(c["says"].toString())));
            // (why it matters and what to do: for what is not as it should be)
            if (level != "ok" && !c["detail"].toString().isEmpty()) {
                QLabel *detail = wrapped(c["detail"].toString(), l.softer);
                QFont sf = detail->font();
                sf.setPixelSize(l.small());
                detail->setFont(sf);
                words->addWidget(detail);
            }
            checksGrid->addLayout(words, row, 2);
            row++;
        }
        const int stopped = stops();
        if (!doctor["ok"].toBool(true) && !doctor.contains("checks")) {
            hostTitle->setText(tr("The host could not be checked"));
            hostNote->setText(doctor["error"].toString());
            tint(hostNote, "stop");
            hostNote->show();
        } else {
            hostTitle->setText(stopped ? tr("This host can't run virtual machines yet")
                               : warns == 1 ? tr("The host is ready, with one warning")
                               : warns ? tr("The host is ready, with %1 warnings").arg(warns) : tr("The host is ready"));
            // (said only where there is something to do)
            hostNote->setVisible(stopped > 0);
            hostNote->setText(tr("Fix the items marked with a cross, then check again."));
            tint(hostNote, "stop");
        }
        if (at == 0)
            foot();
    }

    // ---- step 2: what the user has already

    // a line for a folder or a file with Browse… beside it; `chosen` once one was picked or typed
    QWidget *picker(QLineEdit **field, const QString &title, bool folder, const QString &kinds, std::function<void()> chosen)
    {
        auto *w = new QWidget;
        auto *h = new QHBoxLayout(w);
        h->setContentsMargins(26, 0, 0, 0);
        auto *e = findField();
        e->setAccessibleName(title);
        *field = e;
        h->addWidget(e, 1);
        auto *b = plainButton(tr("Browse…"));
        b->setAccessibleName(tr("%1: browse").arg(title));
        connect(b, &QPushButton::clicked, this, [this, e, title, folder, kinds, chosen] {
            const QString from = e->text().isEmpty() ? QDir::homePath() : e->text();
            const QString to = folder ? QFileDialog::getExistingDirectory(this, title, from) : QFileDialog::getOpenFileName(this, title, from, kinds);
            if (to.isEmpty())
                return;
            e->setText(to);
            chosen();
        });
        connect(e, &QLineEdit::editingFinished, this, [e, chosen] {
            if (e->isModified()) {
                e->setModified(false);
                chosen();
            }
        });
        h->addWidget(b);
        return w;
    }
    QLabel *under(const QString &text)
    {
        QLabel *l = wrapped(text, shell::look().soft);
        l->setContentsMargins(26, 0, 0, 0);
        return l;
    }

    QWidget *buildHave()
    {
        auto *w = new QWidget;
        auto *v = new QVBoxLayout(w);
        v->setContentsMargins(24, 18, 24, 18);
        v->setSpacing(12);
        v->addWidget(buildRelease());
        v->addStretch(1);
        return w;
    }

    // Which of Anathema's release channels: final releases, or previews of the next version
    QWidget *buildChannels()
    {
        channelCard = card();
        auto *v = new QVBoxLayout(channelCard);
        v->setContentsMargins(18, 14, 18, 14);
        v->setSpacing(6);
        v->addWidget(heading(tr("Anathema version"), 1.1));
        channelRows = new QVBoxLayout;
        channelRows->setSpacing(6);
        v->addLayout(channelRows);
        channelNote = wrapped();
        v->addWidget(channelNote);
        channelCard->hide();
        return channelCard;
    }

    void drawChannels()
    {
        const QJsonObject c = whole["channel"].toObject();
        const QJsonArray all = c["channels"].toArray();
        channelCard->setVisible(!all.isEmpty());
        if (all.isEmpty() || c == channelShown)
            return;
        channelShown = c;
        const QWidget *had = QApplication::focusWidget();
        const bool focused = had && channelCard->isAncestorOf(had);
        while (QLayoutItem *i = channelRows->takeAt(0)) {
            if (QWidget *w = i->widget()) {
                w->hide();
                w->deleteLater();
            }
            delete i;
        }
        QString warning;
        for (const auto &x : all) {
            const QJsonObject o = x.toObject();
            const QString id = o["id"].toString(), release = o["release"].toString();
            const bool chosen = id == c["chosen"].toString();
            auto *row = new QWidget;
            auto *rv = new QVBoxLayout(row);
            rv->setContentsMargins(0, 0, 0, 0);
            rv->setSpacing(4);
            auto *b = new QRadioButton(release.isEmpty() ? o["name"].toString() : tr("%1 (%2)").arg(o["name"].toString(), release));
            b->setChecked(chosen);
            rv->addWidget(b);
            QString text = o["about"].toString();
            if (o["installed"].toBool())
                text += QLatin1Char(' ') + tr("Its system disk is installed.");
            else if (o["note"].isString())
                text += QLatin1Char(' ') + o["note"].toString();
            b->setAccessibleDescription(text);
            rv->addWidget(under(text));
            if (chosen)
                warning = o["warning"].toString();
            // (each row has its own parent, so the buttons do not exclude each other by themselves: the answer redraws them)
            connect(b, &QRadioButton::clicked, this, [this, id] { chooseChannel(id); });
            channelRows->addWidget(row);
            if (chosen && focused)
                b->setFocus();
        }
        channelNote->setText(warning);
        tint(channelNote, "warn");
        channelNote->setVisible(!warning.isEmpty());
    }

    void chooseChannel(const QString &id)
    {
        channelRows->parentWidget()->setEnabled(false);
        const QByteArray to = id.toUtf8();
        async(this, [to] { return take(anthem_setup_channel_json(to.constData())); }, [this](const QJsonObject &r) {
            channelCard->setEnabled(true);
            channelShown = QJsonObject();       // (drawn anew, also when it was refused: the button pressed goes back)
            if (r["ok"].toBool()) {
                if (!running && !starting)
                    job = Job();                // (the other channel's set-up has its own steps and its own disk)
                askPlan();
                return;
            }
            drawChannels();
            channelNote->setText(r["error"].toString());
            tint(channelNote, "stop");
            channelNote->show();
        });
    }

    // What Anathema's released installer makes: who installs it, and the account
    QWidget *buildRelease()
    {
        releaseBox = new QWidget;
        auto *v = new QVBoxLayout(releaseBox);
        v->setContentsMargins(0, 0, 0, 0);
        v->setSpacing(12);
        v->addWidget(buildChannels());
        v->addWidget(heading(tr("How do you want to install macOS?")));
        auto *h = card();
        auto *hv = new QVBoxLayout(h);
        hv->setContentsMargins(18, 14, 18, 14);
        hv->setSpacing(6);
        autoInstall = new QRadioButton(tr("Automatic installation"));
        autoInstall->setChecked(true);
        hv->addWidget(autoInstall);
        hv->addWidget(under(tr("macOS is downloaded from Apple and prepared on this host as a base image. Virtual machines are linked clones of it, created in seconds.")));
        handInstall = new QRadioButton(tr("Manual installation"));
        hv->addWidget(handInstall);
        hv->addWidget(under(tr("Creates a virtual machine with an empty virtual disk that boots Anathema's installer, as on a PC.")));
        auto *hg = new QButtonGroup(h);
        hg->addButton(autoInstall);
        hg->addButton(handInstall);
        // (where everything comes from, in the words of the plan)
        hv->addSpacing(6);
        leftBehind = wrapped();
        tint(leftBehind, "info");
        v->addWidget(leftBehind);
        releaseFrom = wrapped(QString(), shell::look().soft);
        hv->addWidget(releaseFrom);
        connect(hg, &QButtonGroup::buttonClicked, this, [this] {
            if (!running && !starting)
                job = Job();        // (it has other steps now)
            takePlan(whole);
            drawHave();
            foot();
        });
        v->addWidget(h);

        // Anathema's own parts: as they were released, or built here
        partsCard = card();
        auto *pv = new QVBoxLayout(partsCard);
        pv->setContentsMargins(18, 14, 18, 14);
        pv->setSpacing(6);
        pv->addWidget(heading(tr("Anathema components"), 1.1));
        partsReleased = new QRadioButton(tr("Released binaries"));
        partsReleased->setChecked(true);
        pv->addWidget(partsReleased);
        partsReleasedAbout = under(tr("Downloaded from Anathema's release page. Faster."));
        pv->addWidget(partsReleasedAbout);
        partsBuild = new QRadioButton(tr("Build from source"));
        pv->addWidget(partsBuild);
        pv->addWidget(under(tr("Engine, translator, drivers and graphics are compiled on this host. Takes 1 to 2 hours longer and 12 GB more disk space during set-up.")));
        partsWhy = under(QString());
        pv->addWidget(partsWhy);
        auto *pw = new QHBoxLayout;
        pw->setContentsMargins(26, 0, 0, 0);
        partsAgain = plainButton(tr("Check again"));
        connect(partsAgain, &QPushButton::clicked, this, [this] { lookParts(); });
        pw->addWidget(partsAgain);
        partsOwn = plainButton(tr("Build from my own copy…"));
        partsOwn->setToolTip(tr("For a folder with a newer copy of Anathema's source code"));
        connect(partsOwn, &QPushButton::clicked, this, [this] {
            const QString d = QFileDialog::getExistingDirectory(this, tr("Folder with Anathema's source code"), QDir::homePath());
            if (!d.isEmpty())
                buildFrom(d);
        });
        pw->addWidget(partsOwn);
        pw->addStretch(1);
        pv->addLayout(pw);
        partsPick = new QWidget;
        auto *ppv = new QVBoxLayout(partsPick);
        ppv->setContentsMargins(0, 0, 0, 0);
        ppv->addWidget(picker(&partsEdit, tr("Folder with Anathema's source code"), true, QString(), [this] { setParts(); }));
        partsEdit->setPlaceholderText(tr("The commit this version of Anthem was tested with, from GitHub"));
        ppv->addWidget(under(tr("Optional: a local checkout to build instead. It is only read.")));
        pv->addWidget(partsPick);
        partsNote = wrapped();
        partsNote->setTextInteractionFlags(Qt::TextSelectableByMouse);
        tint(partsNote, "stop");
        pv->addWidget(partsNote);
        auto *pg = new QButtonGroup(partsCard);
        pg->addButton(partsReleased);
        pg->addButton(partsBuild);
        connect(pg, &QButtonGroup::buttonClicked, this, [this] { setParts(); });
        v->addWidget(partsCard);

        accountCard = card();
        auto *av = new QVBoxLayout(accountCard);
        av->setContentsMargins(18, 14, 18, 14);
        av->setSpacing(8);
        av->addWidget(heading(tr("Your account in macOS"), 1.1));
        auto *form = new QFormLayout;
        const auto field = [&](const QString &title, bool secret) {
            auto *e = findField();
            e->setAccessibleName(title);
            e->setMaxLength(100);
            if (secret)
                e->setEchoMode(QLineEdit::Password);
            connect(e, &QLineEdit::textChanged, this, [this] { drawAccount(); foot(); });
            form->addRow(title + ':', e);
            return e;
        };
        fullEdit = field(tr("Full name"), false);
        userEdit = field(tr("Account name"), false);
        passEdit = field(tr("Password"), true);
        passAgain = field(tr("Password again"), true);
        connect(fullEdit, &QLineEdit::textEdited, this, [this](const QString &t) {
            if (!userEdit->isModified()) {
                QString u;
                for (const QChar c : t.toLower())
                    if ((c >= 'a' && c <= 'z') || (!u.isEmpty() && c >= '0' && c <= '9'))
                        u += c;
                userEdit->setText(u);
            }
        });
        av->addLayout(form);
        autologin = new QCheckBox(tr("Automatic login"));
        av->addWidget(autologin);
        autologinAbout = under(tr("Anyone who starts the virtual machine is logged in."));
        av->addWidget(autologinAbout);
        helper = new QCheckBox(tr("Install the guest helper (root shell without a password)"));
        av->addWidget(helper);
        helperAbout = under({});
        av->addWidget(helperAbout);
        accountNote = wrapped();
        tint(accountNote, "stop");
        av->addWidget(accountNote);
        v->addWidget(accountCard);
        return releaseBox;
    }

    // the choice of the parts written down (it belongs to the set-up, not to this window), and what is missing for it
    void setParts()
    {
        partsTouched = true;
        const QByteArray c = QJsonDocument(QJsonObject{{"build", partsBuild->isChecked()}, {"checkout", partsEdit->text().trimmed()}}).toJson(QJsonDocument::Compact);
        partsBusy = true;
        drawParts();
        foot();
        async(this, [c] { return take(anthem_setup_parts_json(c.constData())); }, [this](const QJsonObject &r) {
            partsBusy = false;
            partsError = r["ok"].toBool() ? QString() : r["error"].toString();
            if (r["ok"].toBool()) {
                const bool hadFolder = !parts["checkout"].toString().isEmpty();
                parts = r;
                if (!running && !starting)
                    job = Job();        // (it has other steps now)
                askPlan();
                if (hadFolder && r["checkout"].toString().isEmpty())
                    lookParts();        // (without the folder it depends on what is published)
            }
            drawParts();
            foot();
        });
    }

    void buildFrom(const QString &folder)
    {
        partsEdit->setText(folder);
        partsBuild->setChecked(true);
        setParts();
    }

    // Can what Anathema has published be built here? Asked before the user picks: one small request to GitHub.
    void lookParts()
    {
        if (partsLooking)
            return;
        partsLooking = true;
        partsOffer.clear();
        drawParts();
        foot();
        async(this, [] { return take(anthem_setup_parts_json("{\"look\":true}")); }, [this](const QJsonObject &r) {
            partsLooking = false;
            partsOffer = r["offered"].toString(QStringLiteral("unreachable"));
            propose();
            drawParts();
            foot();
        });
    }

    // The released parts are what is chosen until the user chooses. A choice of building here that can't be carried out
    // any more is open again.
    void propose()
    {
        if (running || starting || partsBusy || !wantsAccount() || selfBuilt())
            return;
        if (partsOffer != QLatin1String("ready") && partsBuild->isChecked() && partsEdit->text().trimmed().isEmpty()) {
            partsReleased->setChecked(true);
            partsBusy = true;
            async(this, [] { return take(anthem_setup_parts_json("{\"open\":true}")); }, [this](const QJsonObject &o) {
                partsBusy = false;
                partsError = o["ok"].toBool() ? QString() : o["error"].toString();
                if (o["ok"].toBool())
                    parts = o;
                partsTouched = false;
                askPlan();
                drawParts();
                foot();
            });
        }
    }

    void askParts()
    {
        async(this, [] { return take(anthem_setup_parts_json("")); }, [this](const QJsonObject &r) {
            if (!r["ok"].toBool() || partsBusy)
                return;
            parts = r;
            (r["build"].toBool() ? partsBuild : partsReleased)->setChecked(true);
            if (!partsEdit->isModified())
                partsEdit->setText(r["checkout"].toString());
            if (partsOffer != QLatin1String("ready"))
                partsOffer.clear();     // (it may be published, or reachable, by now)
            if (wantsAccount() && partsOffer.isEmpty())
                lookParts();
            drawParts();
            foot();
        });
    }

    void drawParts()
    {
        // (a channel without a release: there is only the build. First: what is shown below follows from it)
        if (selfBuilt())
            partsBuild->setChecked(true);
        const bool build = partsBuild->isChecked(), free = !running && !starting && !partsBusy;
        partsCard->setVisible(wantsAccount());      // (once macOS is put together, there is nothing left to choose)
        partsReleased->setVisible(!selfBuilt());
        partsReleasedAbout->setVisible(!selfBuilt());
        partsReleased->setEnabled(free);
        const bool folder = !partsEdit->text().trimmed().isEmpty(), ready = partsOffer == QLatin1String("ready");
        partsBuild->setEnabled(free && (ready || folder));
        const bool lacks = !parts["missing"].toArray().isEmpty();
        partsWhy->setText(folder && build ? QString()
                          : partsLooking ? tr("Checking whether this is possible…")
                          : partsOffer == QLatin1String("not-yet") ? tr("Not available yet: Anathema has not published everything that is needed to build them.")
                          : partsOffer == QLatin1String("unreachable") ? tr("Anthem can't reach GitHub, where the source code comes from. Check your internet connection.")
                          : ready && lacks && !build ? tr("Needs build tools that are not installed on this host. Select it to see which.")
                          : QString());
        partsWhy->setVisible(!partsWhy->text().isEmpty());
        partsAgain->setVisible(free && !(folder && build) && partsOffer == QLatin1String("unreachable"));
        partsOwn->setVisible(free && !build && partsOffer == QLatin1String("not-yet"));
        partsPick->setVisible(build);
        partsPick->setEnabled(free);
        QStringList missing;
        for (const auto &m : parts["missing"].toArray())
            missing << m.toString();
        partsNote->setText(!build || partsBusy ? QString()
                           : !partsError.isEmpty() ? partsError
                           : missing.isEmpty() ? QString()
                           : tr("Not installed on this host, but needed for the build: %1. Install them with your distribution's package manager, then check again.").arg(missing.join(QStringLiteral(", "))));
        partsNote->setVisible(!partsNote->text().isEmpty());
    }

    // the chosen channel has no release that can be fetched: it is built here
    bool selfBuilt() const
    {
        const QJsonObject c = whole["channel"].toObject();
        for (const auto &x : c["channels"].toArray())
            if (x.toObject()["id"] == c["chosen"])
                return x.toObject()["how"].toString() == "build";
        return false;
    }

    // the parts are to be built here, and something stands against it
    bool partsStop() const { return partsBusy || (partsBuild->isChecked() && ((partsOffer != QLatin1String("ready") && partsEdit->text().trimmed().isEmpty()) || !partsError.isEmpty() || !parts["missing"].toArray().isEmpty())); }

    bool byHand() const { return handInstall->isChecked(); }

    // the account is still needed: macOS is not put together yet
    bool wantsAccount() const
    {
        if (byHand())
            return false;
        for (const auto &s : plan["steps"].toArray())
            if (s.toObject()["id"].toString() == "make")
                return s.toObject()["state"].toString() != "done";
        return true;
    }

    // what is wrong with the account as it is typed; empty and not `whole`: something is still missing
    QString accountWrong(bool *whole) const
    {
        static const QRegularExpression good(QStringLiteral("^[a-z][a-z0-9_.-]*$"));
        const QString user = userEdit->text(), pass = passEdit->text(), again = passAgain->text();
        *whole = good.match(user).hasMatch() && !pass.isEmpty() && pass == again;
        if (!user.isEmpty() && !good.match(user).hasMatch())
            return tr("The account name starts with a small letter and has only small letters, digits, \"-\", \"_\" and \".\".");
        return !again.isEmpty() && !pass.startsWith(again) ? tr("The two passwords are not the same.") : QString();
    }

    // the first field that keeps the account from being whole, and that in words for the footer
    QLineEdit *accountField() const
    {
        static const QRegularExpression good(QStringLiteral("^[a-z][a-z0-9_.-]*$"));
        return userEdit->text().isEmpty() ? fullEdit : !good.match(userEdit->text()).hasMatch() ? userEdit : passEdit->text().isEmpty() ? passEdit : passAgain;
    }
    QString accountMissing() const
    {
        const QLineEdit *f = accountField();
        return f == fullEdit ? tr("Your account in macOS: a name and a password are missing.") : f == userEdit ? tr("Your account in macOS: the account name can't be used.")
             : f == passEdit ? tr("Your account in macOS: the password is missing.") : tr("Your account in macOS: the two passwords are not the same.");
    }
    void showAccount()
    {
        // (after the page is laid out: right after goTo() the fields may not have their places yet)
        QTimer::singleShot(0, this, [this] {
            QLineEdit *f = accountField();
            for (QWidget *w = f->parentWidget(); w; w = w->parentWidget())
                if (auto *s = qobject_cast<QScrollArea *>(w))
                    s->ensureWidgetVisible(accountCard), s->ensureWidgetVisible(f);
            f->setFocus();
        });
    }

    void drawAccount()
    {
        bool whole = false;
        const QString wrong = accountWrong(&whole);
        // (after a stop: the names are known, the password was never written down)
        const bool again = wrong.isEmpty() && !whole && passEdit->text().isEmpty() && plan["account"].isString();
        tint(accountNote, again ? "info" : "stop");
        accountNote->setText(again ? tr("Type the password again to go on. Anthem does not keep it.") : wrong);
        accountNote->setVisible(!accountNote->text().isEmpty());
    }

    void drawRelease()
    {
        // (what an earlier Anthem left unfinished: said, and nothing of it is touched)
        leftBehind->setText(plan["left_behind"].toString());
        leftBehind->setVisible(!leftBehind->text().isEmpty());
        autoInstall->setEnabled(!running && !starting);
        handInstall->setEnabled(!running && !starting);
        accountCard->setVisible(wantsAccount());
        // (what this Anathema can't do is not offered; before its installer is here nobody knows)
        const bool canLogin = plan["autologin"] != QJsonValue(false), canHelp = plan["helper"] != QJsonValue(false);
        for (QWidget *w : {static_cast<QWidget *>(autologin), static_cast<QWidget *>(autologinAbout)})
            w->setVisible(canLogin);
        for (QWidget *w : {static_cast<QWidget *>(helper), static_cast<QWidget *>(helperAbout)})
            w->setVisible(canHelp);
        if (!wantsSeen && plan["wants"].isObject()) {       // (going on after a stop: as it was ticked then)
            wantsSeen = true;
            autologin->setChecked(plan["wants"].toObject()["autologin"].toBool());
            helper->setChecked(plan["wants"].toObject()["helper"].toBool());
        }
        helperAbout->setText(plan["helper_about"].toString());
        if (at == 1 && !parts.isEmpty() && partsOffer.isEmpty() && wantsAccount())
            lookParts();        // (another way was shown when the page opened)
        drawParts();
        for (auto [field, known] : {std::pair(fullEdit, plan["account_name"]), std::pair(userEdit, plan["account"])})
            if (field->text().isEmpty() && !field->isModified())
                field->setText(known.toString());
        const QString apple = plan["from_apple"].toString();
        releaseFrom->setText(apple + QLatin1Char('\n') + plan["from_anathema"].toString());
        releaseFrom->setVisible(!apple.isEmpty());
        drawAccount();
    }

    void drawHave()
    {
        drawRelease();
    }

    // ---- step 3: the build

    struct Row {
        QString id;
        QWidget *box = nullptr;
        Mark *mark = nullptr;
        shell::OneLine *title = nullptr;
        QLabel *side = nullptr, *error = nullptr;
        QPushButton *log = nullptr;
    };

    QWidget *buildBuild()
    {
        const shell::Look l = shell::look();
        auto *w = new QWidget;
        auto *h = new QHBoxLayout(w);
        h->setContentsMargins(24, 16, 24, 12);
        h->setSpacing(20);

        // the steps, each with its state
        auto *leftBox = new QWidget;
        leftBox->setFixedWidth(390);
        auto *left = new QVBoxLayout(leftBox);
        left->setContentsMargins(0, 0, 0, 0);
        left->setSpacing(6);
        buildTitle = heading(QString(), 1.2);
        left->addWidget(buildTitle);
        allLeft = wrapped(QString(), l.soft);
        left->addWidget(allLeft);
        auto *stepsBox = new QWidget;
        stepsLayout = new QVBoxLayout(stepsBox);
        stepsLayout->setContentsMargins(0, 4, 0, 0);
        stepsLayout->setSpacing(0);
        left->addWidget(scrolled(stepsBox), 1);
        h->addWidget(leftBox);

        auto *right = new QVBoxLayout;
        right->setSpacing(10);
        // what the running step is at (or what there is to do)
        nowCard = card();
        auto *nv = new QVBoxLayout(nowCard);
        nv->setContentsMargins(18, 14, 18, 14);
        nv->setSpacing(8);
        nowTitle = heading(QString(), 1.15);
        nv->addWidget(nowTitle);
        nowAbout = wrapped(QString(), l.soft);
        nv->addWidget(nowAbout);
        nowTimes = wrapped();
        nv->addWidget(nowTimes);
        progress = new QProgressBar;
        progress->setTextVisible(false);
        progress->setFixedHeight(8);
        progress->setStyleSheet(QStringLiteral("QProgressBar { background: %1; border: 0; border-radius: 4px; } QProgressBar::chunk { background: %2; border-radius: 4px; }").arg(l.line.name(), l.mark.name()));
        nv->addWidget(progress);
        progressText = new shell::OneLine;
        nv->addWidget(progressText);
        progressLeft = wrapped(QString(), l.soft);
        nv->addWidget(progressLeft);
        statusLine = new shell::OneLine;
        statusLine->setFont(QFontDatabase::systemFont(QFontDatabase::FixedFont));
        statusLine->setColor(l.soft);
        nv->addWidget(statusLine);
        nowNote = wrapped();
        nv->addWidget(nowNote);
        right->addWidget(nowCard);

        // a licence to read and to accept, or not: the job waits
        licenceCard = card();
        auto *lv = new QVBoxLayout(licenceCard);
        lv->setContentsMargins(18, 14, 18, 14);
        lv->setSpacing(8);
        licenceTitle = heading(QString(), 1.15);
        lv->addWidget(licenceTitle);
        licenceLead = wrapped(QString(), l.soft);
        lv->addWidget(licenceLead);
        licenceText = new QPlainTextEdit;
        licenceText->setReadOnly(true);
        licenceText->setLineWrapMode(QPlainTextEdit::WidgetWidth);
        licenceText->setAccessibleName(tr("The licence's text"));
        lv->addWidget(licenceText, 1);
        licenceFile = new shell::OneLine;
        licenceFile->setColor(l.softer);
        licenceFile->setElide(Qt::ElideMiddle);
        lv->addWidget(licenceFile);
        auto *ar = new QHBoxLayout;
        agreeLabel = new QLabel(tr("To accept it, type AGREE:"));
        ar->addWidget(agreeLabel);
        // (empty, and nothing in it but what its reader types: the agreement is theirs)
        agreeEdit = findField();
        agreeEdit->setAccessibleName(tr("Type AGREE to accept"));
        agreeEdit->setMaximumWidth(140);
        agreeLabel->setBuddy(agreeEdit);
        ar->addWidget(agreeEdit);
        acceptButton = mainButton(tr("Accept"));
        acceptButton->setEnabled(false);
        ar->addWidget(acceptButton);
        ar->addStretch(1);
        declineButton = new QPushButton(tr("Do not accept"));
        declineButton->setProperty("shell", "plain");
        ar->addWidget(declineButton);
        lv->addLayout(ar);
        licenceNote = wrapped();
        lv->addWidget(licenceNote);
        connect(agreeEdit, &QLineEdit::textChanged, this, [this] { licenceFollows(); });
        connect(agreeEdit, &QLineEdit::returnPressed, this, [this] { if (acceptButton->isEnabled()) answerLicence(true); });
        connect(acceptButton, &QPushButton::clicked, this, [this] { answerLicence(true); });
        connect(declineButton, &QPushButton::clicked, this, [this] { answerLicence(false); });
        licenceCard->hide();
        right->addWidget(licenceCard, 1);

        // what the steps say, as they say it
        logBox = new QWidget;
        auto *lb = new QVBoxLayout(logBox);
        lb->setContentsMargins(0, 0, 0, 0);
        lb->setSpacing(4);
        auto *lh = new QHBoxLayout;
        auto *lt = new QLabel(tr("Step log"));
        QPalette lp = lt->palette();
        lp.setColor(QPalette::WindowText, l.softer);
        lt->setPalette(lp);
        lh->addWidget(lt);
        lh->addStretch(1);
        logToggle = new QPushButton(tr("Hide"));
        logToggle->setProperty("shell", "link");
        logToggle->setStyleSheet(QStringLiteral("QPushButton { padding: 0; }"));
        logToggle->setCursor(Qt::PointingHandCursor);
        connect(logToggle, &QPushButton::clicked, this, [this] {
            logView->setVisible(!logView->isVisible());
            logScrolls();
            logToggle->setText(logView->isVisible() ? tr("Hide") : tr("Show"));
            logSpace->changeSize(0, 0, QSizePolicy::Minimum, logView->isVisible() ? QSizePolicy::Minimum : QSizePolicy::Expanding);
            logBox->layout()->invalidate();
        });
        lh->addWidget(logToggle);
        lb->addLayout(lh);
        logView = new QPlainTextEdit;
        logView->setReadOnly(true);
        logView->setMaximumBlockCount(3000);        // (the recompiling says a line a program: the oldest go)
        logView->setLineWrapMode(QPlainTextEdit::WidgetWidth);
        logView->setFont(QFontDatabase::systemFont(QFontDatabase::FixedFont));
        logView->setAccessibleName(tr("Step log"));
        // (where its reader puts it - the bars moved by hand, the wheel, the keys - is where it stays)
        connect(logView->verticalScrollBar(), &QAbstractSlider::actionTriggered, this, [this] {
            QTimer::singleShot(0, logView, [this] { logFollows = logView->verticalScrollBar()->value() >= logView->verticalScrollBar()->maximum() - 2; });
        });
        connect(logView->horizontalScrollBar(), &QAbstractSlider::actionTriggered, this, [this] {
            QTimer::singleShot(0, logView, [this] { logSideways = logView->horizontalScrollBar()->value(); });
        });
        lb->addWidget(logView, 1);
        logSpace = new QSpacerItem(0, 0, QSizePolicy::Minimum, QSizePolicy::Minimum);
        lb->addItem(logSpace);
        right->addWidget(logBox, 1);
        nowSpace = new QSpacerItem(0, 0, QSizePolicy::Minimum, QSizePolicy::Expanding);     // (under the card while there is no log)
        right->addItem(nowSpace);
        h->addLayout(right, 1);
        return w;
    }

    // the rows of the steps' list, made again when the steps are others
    void makeRows()
    {
        QStringList ids;
        for (const Step &s : std::as_const(job.steps))
            ids << s.id;
        QStringList have;
        for (const Row &r : std::as_const(rows))
            have << r.id;
        if (ids == have)
            return;
        clearLayout(stepsLayout);
        rows.clear();
        const shell::Look l = shell::look();
        for (const QString &id : std::as_const(ids)) {
            Row r;
            r.id = id;
            r.box = new QWidget;
            auto *g = new QGridLayout(r.box);
            g->setContentsMargins(4, 5, 8, 5);
            g->setHorizontalSpacing(10);
            g->setVerticalSpacing(3);
            g->setColumnStretch(1, 1);
            r.mark = new Mark(QStringLiteral("wait"));
            g->addWidget(r.mark, 0, 0);
            r.title = new shell::OneLine;
            g->addWidget(r.title, 0, 1);
            r.side = new QLabel;
            QFont sf = r.side->font();
            sf.setPixelSize(l.small());
            r.side->setFont(sf);
            g->addWidget(r.side, 0, 2, Qt::AlignRight | Qt::AlignVCenter);
            r.error = wrapped(QString(), l.badText);
            r.error->hide();
            g->addWidget(r.error, 1, 1, 1, 2);
            r.log = new QPushButton(tr("Open its log"));
            r.log->setProperty("shell", "small");
            r.log->hide();
            connect(r.log, &QPushButton::clicked, this, [this, id] {
                if (const Step *s = job.stepOf(id); s && !s->log.isEmpty())
                    QDesktopServices::openUrl(QUrl::fromLocalFile(s->log));
            });
            g->addWidget(r.log, 2, 1, Qt::AlignLeft);
            stepsLayout->addWidget(r.box);
            rows << r;
        }
        stepsLayout->addStretch(1);
    }

    void drawBuild()
    {
        makeRows();
        const shell::Look l = shell::look();
        int done = 0;
        for (int i = 0; i < rows.size() && i < job.steps.size(); i++) {
            const Step &s = job.steps[i];
            const Row &r = rows[i];
            done += s.state == "done";
            r.mark->setLevel(s.state == "done" ? QStringLiteral("ok") : s.state == "run" ? QStringLiteral("run") : s.state == "user" ? QStringLiteral("user")
                             : s.state == "failed" ? QStringLiteral("stop") : QStringLiteral("wait"));
            r.title->setText(s.title);
            QFont f = font();
            f.setBold(s.state == "run" || s.state == "user" || s.state == "failed");
            r.title->setFont(f);
            r.title->setColor(s.state == "todo" ? l.soft : l.text);
            r.title->setFixed(true);
            r.title->setToolTip(s.about);
            QPalette p = r.side->palette();
            p.setColor(QPalette::WindowText, s.state == "failed" ? l.badText : s.state == "user" ? l.waitText : l.softer);
            r.side->setPalette(p);
            r.error->setText(s.error);
            r.error->setVisible(s.state == "failed" && !s.error.isEmpty());
            r.log->setVisible(s.state == "failed" && !s.log.isEmpty());
            r.log->setToolTip(s.log);
        }
        buildTitle->setText(running && job.place(job.current) >= 0 ? tr("Step %1 of %2").arg(job.place(job.current) + 1).arg(job.steps.size())
                            : tr("%1 of %2 steps done").arg(done).arg(job.steps.size()));
        // the licence in the place of what the step is at, and of the log: it is what there is to do
        const bool asks = !job.licence.isEmpty();
        licenceCard->setVisible(asks);
        nowCard->setVisible(!asks);
        // (the log once something was said: an empty box says nothing)
        const bool log = !asks && !foreign && (job.any || running);
        if (log && !logBox->isVisibleTo(this))
            logScrolls();
        logBox->setVisible(log);
        nowSpace->changeSize(0, 0, QSizePolicy::Minimum, asks || log ? QSizePolicy::Minimum : QSizePolicy::Expanding);
        nowSpace->invalidate();
        if (asks)
            showLicence();
        drawNow();
    }

    // What is said of the running step, and of time: said again as time passes
    void drawNow()
    {
        const Step *s = job.stepOf(job.current);
        const qint64 now = QDateTime::currentMSecsSinceEpoch();
        // the list's words at the right of each step
        for (int i = 0; i < rows.size() && i < job.steps.size(); i++) {
            const Step &st = job.steps[i];
            QString side;
            if (st.state == "done")
                side = st.seconds >= 0 ? duration(st.seconds) : tr("done");
            else if (st.state == "run")
                side = st.began ? duration((now - st.began) / 1000.0) : tr("running");
            else if (st.state == "user")
                side = tr("waits for you");
            else if (st.state == "failed")
                side = st.seconds >= 1 ? tr("failed after %1").arg(duration(st.seconds)) : tr("failed");
            else
                side = st.licence ? tr("about %1 min, licence to accept").arg(st.minutes) : tr("about %1 min").arg(st.minutes);
            if (rows[i].side->text() != side)
                rows[i].side->setText(side);
        }
        allLeft->setText(!job.licence.isEmpty() ? tr("Set-up waits for your answer.")
                         : running && !foreign ? tr("About %1 left in all.").arg(duration(job.minutesLeftInAll() * 60.0)) : QString());
        allLeft->setVisible(!allLeft->text().isEmpty());
        if (!job.licence.isEmpty())
            return;
        int todo = 0, minutes = 0;
        for (const Step &st : std::as_const(job.steps))
            if (st.state != "done") {
                todo++;
                minutes += st.minutes;
            }
        const bool counted = running && s && job.done >= 0 && job.total > 0;
        QString title, about, times, note, level;
        if (running && foreign) {
            title = tr("Set-up is running, started elsewhere");
            about = tr("It says nothing here: see where it was started.");
        } else if (running && s) {
            title = s->title;
            about = s->about;
            const bool over = s->began && now - s->began > s->minutes * 60000LL;
            times = s->began ? (over ? tr("%1 so far, longer than the usual %2 min.") : tr("%1 so far; usually about %2 min.")).arg(duration((now - s->began) / 1000.0)).arg(s->minutes)
                             : tr("Usually about %1 min.").arg(s->minutes);
        } else if (running) {
            title = tr("Set-up is starting…");
        } else if (starting) {
            title = tr("Starting set-up…");
        } else if (failed()) {
            const Step *bad = nullptr;
            for (const Step &st : std::as_const(job.steps))
                if (st.state == "failed")
                    bad = &st;
            title = bad ? tr("\"%1\" failed").arg(bad->title) : tr("Set-up failed");
            // (why: at the step in the list; here only where no step says it)
            note = bad && !bad->error.isEmpty() ? QString() : job.error;
            level = QStringLiteral("stop");
        } else if (plan["ready"].toBool()) {
            title = byHand() ? tr("Anathema's installer image is ready") : tr("macOS is set up");
            about = QString();
        } else {
            title = stopped() ? tr("Set-up was stopped") : todo == job.steps.size() ? tr("Ready to build") : tr("Ready to resume");
            about = todo == 1 ? tr("1 step left, about %1.").arg(duration(minutes * 60.0)) : tr("%1 steps left, about %2.").arg(todo).arg(duration(minutes * 60.0));
            if (!startError.isEmpty()) {
                note = startError;
                level = QStringLiteral("stop");
            } else if (plan["free_gb"].isDouble() && plan["free_gb"].toInt() < plan["needs_gb"].toInt()) {
                note = tr("Needs about %1 GB; only %2 GB are free in %3.").arg(plan["needs_gb"].toInt()).arg(plan["free_gb"].toInt()).arg(shortPath(plan["system"].toString()));
                level = QStringLiteral("warn");
            } else if (bool whole = true; plan["account"].isString() && wantsAccount() && (accountWrong(&whole), !whole)) {
                // (said here, before the button leads back to the account page)
                note = tr("\"Resume\" asks for your password again first: Anthem does not keep it.");
                level = QStringLiteral("info");
            }
        }
        nowTitle->setText(title);
        nowAbout->setText(about);
        nowAbout->setVisible(!about.isEmpty());
        nowTimes->setText(times);
        nowTimes->setVisible(!times.isEmpty());
        progress->setVisible(counted);
        progressText->setVisible(counted);
        progressLeft->setVisible(counted);
        if (counted) {
            progress->setRange(0, int(job.total));
            progress->setValue(int(job.done));
            progressText->setText(job.what.isEmpty() ? tr("%1 of %2").arg(count(job.done), count(job.total)) : tr("%1 of %2 · %3").arg(count(job.done), count(job.total), job.what));
            const double left = job.secondsLeftInStep();
            progressLeft->setText(left < 0 ? QString() : tr("About %1 left for this step.").arg(duration(left)));
        }
        const bool passing = running && !foreign && !job.status.isEmpty();
        statusLine->setVisible(passing);
        statusLine->setText(job.status);
        nowNote->setVisible(!note.isEmpty());
        if (!note.isEmpty() && (nowNote->text() != note || noteLevel != level)) {
            nowNote->setText(note);
            noteLevel = level;
            tint(nowNote, level);
        }
    }

    // ---- the licence a step asks for

    // The licence's text, read from the file the job names; what is shown is what is accepted: a text that is
    // not the one the job means (another sha256) cannot be accepted here.
    void showLicence()
    {
        const QString sha = job.licence["sha256"].toString(), file = job.licence["file"].toString();
        if (sha != shownLicence) {
            shownLicence = sha;
            licenceReadable = false;
            agreeEdit->clear();
            licenceError.clear();
            QFile f(file);
            if (!f.open(QIODevice::ReadOnly)) {
                licenceText->setPlainText(QString());
                licenceError = tr("The licence's text could not be read (%1): it cannot be accepted here. \"Do not accept\" ends set-up at this step.").arg(QDir::toNativeSeparators(file));
            } else {
                const QByteArray text = f.readAll();
                if (QString::fromLatin1(QCryptographicHash::hash(text, QCryptographicHash::Sha256).toHex()) != sha) {
                    licenceText->setPlainText(QString());
                    licenceError = tr("The text in %1 is not the one set-up asks about (its checksum differs): it cannot be accepted here.").arg(QDir::toNativeSeparators(file));
                } else {
                    licenceText->setPlainText(QString::fromUtf8(text));
                    licenceReadable = true;
                }
            }
        }
        licenceTitle->setText(tr("Read and accept: %1").arg(job.licence["what"].toString()));
        licenceLead->setText(tr("Nothing of this is downloaded unless you accept. Anthem does not accept it for you."));
        licenceFile->hide();
        licenceText->setToolTip(QDir::toNativeSeparators(file));
        licenceFollows();
    }

    // the field and the buttons as the text, what was typed and an answer given have them
    void licenceFollows()
    {
        const bool given = !answer.isEmpty() && answer == shownLicence;
        // (a set-up started in a terminal asks there, and takes no answer from here)
        const bool ours = isJob();
        agreeEdit->setEnabled(ours && licenceReadable && !given);
        agreeLabel->setEnabled(ours && licenceReadable && !given);
        // (the word itself, as it is: not a part of it, not in other letters)
        acceptButton->setEnabled(ours && licenceReadable && !given && agreeEdit->text() == QLatin1String("AGREE"));
        declineButton->setEnabled(ours && !given);
        // (a run that asks in its terminal: nothing to type here)
        for (QWidget *w : {static_cast<QWidget *>(agreeLabel), static_cast<QWidget *>(agreeEdit), static_cast<QWidget *>(acceptButton), static_cast<QWidget *>(declineButton)})
            w->setVisible(ours);
        const QString note = !answerError.isEmpty() ? answerError : given ? QString() : !ours ? tr("Started in a terminal: it asks for your answer there.") : licenceError;
        licenceNote->setText(note);
        licenceNote->setVisible(!note.isEmpty());
        if (!note.isEmpty())
            tint(licenceNote, !answerError.isEmpty() || (!given && ours && !licenceError.isEmpty()) ? "stop" : "info");
    }

    void answerLicence(bool agree)
    {
        const QString sha = job.licence["sha256"].toString();
        if (sha.isEmpty() || !isJob() || (agree && !(licenceReadable && agreeEdit->text() == QLatin1String("AGREE"))))
            return;
        const QByteArray s = sha.toUtf8();
        answer = sha;
        answerError.clear();
        licenceFollows();
        async(this, [s, agree] { return take(anthem_setup_answer_json(s.constData(), agree ? 1 : 0)); }, [this](const QJsonObject &r) {
            if (!r["ok"].toBool()) {
                answer.clear();
                answerError = r["error"].toString();
            }
            licenceFollows();
            poll();
        });
    }

    // ---- starting and stopping the job

    void start()
    {
        if (starting || running)
            return;
        bool whole = true;
        if (wantsAccount())
            accountWrong(&whole);
        if (!whole) {       // (the window was closed since)
            goTo(1);
            showAccount();
            return;
        }
        starting = true;
        startError.clear();
        draw();
        QByteArray account;
        if (!byHand())
            account = QJsonDocument(QJsonObject{{"user", userEdit->text()}, {"full_name", fullEdit->text().trimmed()}, {"password", passEdit->text()}, {"autologin", autologin->isChecked()}, {"helper", helper->isChecked()}, {"disk_size", machineAsked()["disk_size"].toString()}}).toJson(QJsonDocument::Compact);
        async(this, [account] { return take(anthem_setup_release_json(account.constData())); }, [this](const QJsonObject &r) {
            starting = false;
            if (!r["ok"].toBool()) {
                startError = r["error"].toString(tr("Set-up could not be started."));
                draw();
                return;
            }
            // (everything the new job says is said while this window looks)
            forget();
            caught = true;
            running = true;
            startedHere = true;
            awaited.start();
            pollTimer->setInterval(330);
            draw();
            poll();
            if (onChanged)
                onChanged();
        });
    }

    void stop()
    {
        if (!sure(this, tr("Anthem"), tr("Stop set-up?"),
                  tr("What is done stays, and it goes on from there next time."),
                  tr("Stop set-up")))
            return;
        async(this, [] { return take(anthem_setup_stop_json()); }, [this](const QJsonObject &r) {
            complain(this, r);
            askPlan();
            poll();
        });
    }

    // ---- step 4: done, and the first machine

    QWidget *buildDone()
    {
        auto *w = new QWidget;
        auto *v = new QVBoxLayout(w);
        v->setContentsMargins(24, 18, 24, 18);
        v->setSpacing(12);
        doneTitle = heading();
        v->addWidget(doneTitle);
        doneLead = wrapped();
        v->addWidget(doneLead);
        doneGraphics = wrapped();
        v->addWidget(doneGraphics);
        systemsBox = new QVBoxLayout;
        systemsBox->setSpacing(8);
        v->addLayout(systemsBox);
        firstCard = card();
        firstCard->setMaximumWidth(760);
        auto *fv = new QVBoxLayout(firstCard);
        fv->setContentsMargins(18, 14, 18, 14);
        fv->setSpacing(8);
        fv->addWidget(heading(tr("Create a virtual machine"), 1.1));
        auto *row = new QHBoxLayout;
        row->addWidget(new QLabel(tr("Name:")));
        nameEdit = findField();
        nameEdit->setMaxLength(60);
        nameEdit->setAccessibleName(tr("Name of the virtual machine"));
        row->addWidget(nameEdit, 1);
        fromSystem = new QComboBox;
        fromSystem->setAccessibleName(tr("System it is cloned from"));
        row->addWidget(fromSystem);
        createButton = mainButton(tr("Create"));
        connect(createButton, &QPushButton::clicked, this, [this] { createFirst(); });
        connect(nameEdit, &QLineEdit::returnPressed, this, [this] { createFirst(); });
        connect(nameEdit, &QLineEdit::textChanged, this, [this] { createButton->setEnabled(!creating && !nameEdit->text().trimmed().isEmpty()); });
        row->addWidget(createButton);
        fv->addLayout(row);
        firstNote = wrapped();
        firstNote->hide();
        fv->addWidget(firstNote);
        v->addWidget(firstCard);
        v->addStretch(1);
        return w;
    }

    static QString kindWords(const QString &kind)
    {
        return kind == "desktop" ? tr("macOS desktop") : kind == "headless" ? tr("headless") : kind == "installer" ? tr("installer medium") : kind;
    }

    void drawDone()
    {
        QJsonArray systems = plan["systems"].toArray();
        if (plan["installer"].isString() && (byHand() || systems.isEmpty()))
            systems = {QJsonObject{{"kind", "installer"}, {"label", plan["macos"].toObject()["label"]}}};
        doneTitle->setText(systems.isEmpty() ? tr("macOS is not set up yet") : byHand() ? tr("Anathema's installer image is ready") : tr("macOS is set up"));
        doneLead->setText(systems.isEmpty() ? tr("The build has steps left.")
                          : byHand()        ? QString()
                                            : tr("The first boot of a virtual machine takes several minutes. Until the login window appears, the console shows "
                                                 "kernel messages and can stand still for a while."));
        doneLead->setVisible(!doneLead->text().isEmpty());
        QStringList now;
        for (const auto &v : systems)
            now << v.toObject()["kind"].toString() + '|' + v.toObject()["disk"].toString();
        if (now != shownSystems) {
            shownSystems = now;
            clearLayout(systemsBox);
            fromSystem->clear();
            for (const auto &v : systems) {
                const QJsonObject s = v.toObject();
                auto *h = new QHBoxLayout;
                h->setSpacing(12);
                h->addWidget(new Mark(QStringLiteral("ok")), 0, Qt::AlignTop);
                auto *words = new QVBoxLayout;
                words->setSpacing(2);
                auto *name = new QLabel(tr("%1, %2").arg(s["label"].toString(), kindWords(s["kind"].toString())));
                QFont bf = name->font();
                bf.setBold(true);
                name->setFont(bf);
                words->addWidget(name);
                name->setToolTip(tr("%1\n%2").arg(shortPath(s["disk"].toString()), shortPath(s["stick"].toString())));
                h->addLayout(words, 1);
                systemsBox->addLayout(h);
                fromSystem->addItem(kindWords(s["kind"].toString()), s);
            }
            // (the name given in the page for a new machine, also when the window was closed since)
            if (nameEdit->text().isEmpty() && !systems.isEmpty()) {
                QStringList taken;
                for (const auto &m : take(anthem_machines_json())["machines"].toArray())
                    taken << m.toObject()["name"].toString();
                const QString asked = machineAsked()["name"].toString();
                nameEdit->setText(::names::freeName(!asked.isEmpty() ? asked : systems[0].toObject()["kind"].toString() == "headless" ? tr("Headless") : tr("My Mac"), taken));
            }
        }
        doneGraphics->setText(plan["gpu_std"].toString());
        doneGraphics->setVisible(!systems.isEmpty() && !byHand() && !doneGraphics->text().isEmpty());
        fromSystem->setVisible(systems.size() > 1);
        firstCard->setVisible(!systems.isEmpty());
        createButton->setEnabled(!creating && !nameEdit->text().trimmed().isEmpty());
    }

    // The first machine, from the system chosen: an overlay on its disk, a copy of its stick
    void createFirst()
    {
        const QJsonObject s = fromSystem->currentData().toJsonObject();
        const QString name = nameEdit->text().trimmed();
        if (creating || name.isEmpty() || s.isEmpty())
            return;
        creating = true;
        createButton->setEnabled(false);
        createButton->setText(tr("Creating…"));
        firstNote->hide();
        const QJsonObject asked = machineAsked();
        QJsonObject options{{"name", name}, {"disk", s["disk"]}, {"stick", s["stick"]}, {"kind", s["kind"]}, {"disk_from", s["kind"].toString() == "installer" ? "installer" : "overlay"}};
        for (const char *k : {"settings", "disk_size"})
            if (asked.contains(QLatin1String(k)))
                options.insert(QLatin1String(k), asked[QLatin1String(k)]);
        const QByteArray o = QJsonDocument(options).toJson(QJsonDocument::Compact);
        async(this, [o] { return take(anthem_create_json(o.constData(), nullptr, nullptr)); }, [this](const QJsonObject &r) {
            creating = false;
            createButton->setText(tr("Create"));
            if (r["ok"].toBool()) {
                madeId = r["id"].toString();
                madeName = r["name"].toString();
                firstNote->setText(tr("Virtual machine \"%1\" created.").arg(madeName));
                tint(firstNote, "ok");
                nameEdit->clear();
                if (onFirstMade)
                    onFirstMade(madeId, machineAsked()["layout"].toString());
                QSettings().remove("setup/machine");
                if (selectMachine)
                    selectMachine(madeId);
            } else {
                firstNote->setText(r["error"].toString(tr("Unknown error.")));
                tint(firstNote, "stop");
            }
            firstNote->show();
            draw();
        });
    }

    // step 2 for what the released installer makes
    QWidget *releaseBox, *accountCard, *channelCard;
    QVBoxLayout *channelRows;
    QLabel *channelNote;
    QJsonObject channelShown;       // (what the rows were drawn from)
    QLabel *accountNote, *releaseFrom, *leftBehind;
    QRadioButton *autoInstall, *handInstall;
    QLineEdit *fullEdit, *userEdit, *passEdit, *passAgain;
    QCheckBox *autologin;
    QLabel *autologinAbout;
    QCheckBox *helper;
    bool wantsSeen = false;
    QLabel *helperAbout;
    QWidget *partsCard, *partsPick, *partsReleasedAbout;
    QRadioButton *partsReleased, *partsBuild;
    QLineEdit *partsEdit;
    QLabel *partsNote, *partsWhy;
    QPushButton *partsAgain, *partsOwn;
    QJsonObject parts;              // anthem_setup_parts_json
    QString partsError;
    bool partsBusy = false;
    bool partsLooking = false;
    bool partsTouched = false;      // the user chose in this window
    QString partsOffer;             // "ready", "not-yet", "unreachable": whether what is published can be built here; empty: not known yet
    QJsonObject whole;              // the plan as it was asked (takePlan)
    QLabel *stepsTitle;
    QStringList names;
    QStackedWidget *outer, *pages;
    StepBar *bar;
    QPushButton *back, *next;
    QWidget *extrasBox;
    QHBoxLayout *extras;
    int at = 0;
    QTimer *pollTimer, *planTimer;
    int planSkipped = 0;

    // what the library says
    QJsonObject plan, doctor;
    Job job;
    quint64 from = 0;               // the job's events read so far
    quint64 readings = 0;           // how often the reading began anew (another job)
    bool caught = false;            // ... are all it said before this window looked: what comes now is said now
    bool running = false;           // a set-up holds the work folder
    bool foreign = false;           // ... one that says nothing here (started in a terminal)
    QElapsedTimer silent;           // since a running set-up was found to say nothing
    QElapsedTimer awaited;          // since a job was started here that is not yet seen to run
    bool planBusy = false, planAgain = false, pollBusy = false, starting = false, creating = false;
    bool seenEnd = true;            // the job's end was looked at (the launcher's line about it goes)
    bool advance = false;           // the job ended well while the build was in front: the last step follows, if a system is there
    bool startedHere = false;       // the run read now was started from this window (isJob)
    QString startError;

    // the welcome
    Mark *welcomeTimeMark, *welcomeDiskMark;
    QLabel *welcomeTime, *welcomeDisk, *welcomeLicence;
    QPushButton *welcomeGo;
    // step 1
    QLabel *hostTitle, *hostNote;
    QGridLayout *checksGrid;
    bool hostAsked = false;
    // step 3
    QLabel *buildTitle, *allLeft, *nowTitle, *nowAbout, *nowTimes, *progressLeft, *nowNote;
    QVBoxLayout *stepsLayout;
    QList<Row> rows;
    QFrame *nowCard, *licenceCard;
    QProgressBar *progress;
    shell::OneLine *progressText, *statusLine, *licenceFile;
    QString noteLevel;
    QWidget *logBox;
    QPlainTextEdit *logView, *licenceText;
    QPushButton *logToggle, *acceptButton, *declineButton;
    QSpacerItem *logSpace, *nowSpace;
    bool logFollows = true;         // the log's view is kept at its end
    int logSideways = 0;            // ... and this far sideways
    QLabel *licenceTitle, *licenceLead, *agreeLabel, *licenceNote;
    QLineEdit *agreeEdit;
    QString shownLicence;           // the sha256 of the licence whose text is shown
    bool licenceReadable = false;   // ... and it is the text the job means
    QString licenceError, answer, answerError;     // answer: the sha256 an answer was given for
    // step 4
    QLabel *doneTitle, *doneLead, *doneGraphics, *firstNote;
    QVBoxLayout *systemsBox;
    QStringList shownSystems;
    QFrame *firstCard;
    QLineEdit *nameEdit;
    QComboBox *fromSystem;
    QPushButton *createButton;
    QString madeId, madeName;
};

} // namespace wizard
