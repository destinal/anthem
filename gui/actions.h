// What is done to a machine from more than one place (the launcher's header and menus, the machine's
// own window): said when it goes wrong, asked before what cannot be undone.
//
// complain, sure and KeepOffButton are scribbler's (main.cpp; same author, GPL-2.0-or-later).
#pragma once
#include "widgets.h"

inline void complain(QWidget *parent, const QJsonObject &r)
{
    if (!r["ok"].toBool())
        QMessageBox::warning(parent, QObject::tr("Anthem"), r["error"].toString(QObject::tr("Something went wrong.")));
}

// A question before something that cannot be undone: the button that does it is named after what
// it does, and Cancel is the default (Enter and Escape both leave things as they are).
// The button that does the damage takes no key until the user has moved to it (Tab, an arrow key).
// Qt hands the keyboard to a box's first button as it comes up (and says "Tab" as the reason), and
// KDE lets Enter press whichever button has the keyboard: Enter would do the damage.
class KeepOffButton : public QObject
{
public:
    KeepOffButton(QAbstractButton *danger, QAbstractButton *safe) : QObject(danger), danger(danger), safe(safe)
    {
        danger->installEventFilter(this);
        safe->installEventFilter(this);
    }

protected:
    bool eventFilter(QObject *o, QEvent *e) override
    {
        if (e->type() == QEvent::KeyPress) {
            const int key = static_cast<QKeyEvent *>(e)->key();
            if (key == Qt::Key_Tab || key == Qt::Key_Backtab || key == Qt::Key_Left || key == Qt::Key_Right || key == Qt::Key_Up || key == Qt::Key_Down) {
                moved = true;
            } else if (o == danger && !moved && (key == Qt::Key_Return || key == Qt::Key_Enter || key == Qt::Key_Space || key == Qt::Key_Select)) {
                if (key != Qt::Key_Space)
                    safe->click();
                return true;
            } else if (o == danger && (key == Qt::Key_Return || key == Qt::Key_Enter)) {
                // (moved to: Enter means this button; left to the box it would press the default one, Cancel)
                danger->click();
                return true;
            }
        } else if (e->type() == QEvent::FocusIn && o == danger && !moved && static_cast<QFocusEvent *>(e)->reason() != Qt::MouseFocusReason) {
            // (not while the mouse presses it: Qt gives up a press when the keyboard leaves the button, and
            // the click never came - only one shorter than this timer did)
            QTimer::singleShot(0, safe, [s = safe] { s->setFocus(Qt::OtherFocusReason); });
        }
        return false;
    }

private:
    QAbstractButton *danger, *safe;
    bool moved = false;
};

inline bool sure(QWidget *parent, const QString &title, const QString &text, const QString &more, const QString &verb)
{
    QMessageBox box(QMessageBox::Warning, title, text, QMessageBox::Cancel, parent);
    box.setInformativeText(more);
    // (Qt's own box, not the desktop's: KDE's takes the buttons but not which one is the default,
    // and gives the keyboard to the first - Enter then did the damage)
    box.setOption(QMessageBox::Option::DontUseNativeDialog);
    auto *yes = box.addButton(verb, QMessageBox::DestructiveRole);
    yes->setAutoDefault(false);
    box.setDefaultButton(QMessageBox::Cancel);
    box.setEscapeButton(QMessageBox::Cancel);
    box.button(QMessageBox::Cancel)->setFocus();
    new KeepOffButton(yes, box.button(QMessageBox::Cancel));
    box.exec();
    return box.clickedButton() == yes;
}

// Before a running machine is switched off: a stop is QEMU told to quit, the guest is not asked
inline bool sureToStop(QWidget *parent, const QString &name)
{
    return sure(parent, QObject::tr("Anthem"), QObject::tr("Power off \"%1\"?").arg(name),
                QObject::tr("Hard power-off: the guest OS is not shut down. Data not yet written to the virtual disk is lost."),
                QObject::tr("Power off"));
}

// Stop, asked first; `then` once it is off (or the stop failed, which is said)
inline void stopMachine(QWidget *parent, const QString &id, const QString &name, std::function<void()> then)
{
    if (id.isEmpty() || !sureToStop(parent, name))
        return;
    const QByteArray i = id.toUtf8();
    async(parent, [i] { return take(anthem_stop_json(i.constData())); }, [parent, then](const QJsonObject &r) {
        complain(parent, r);
        if (then)
            then();
    });
}

// Its whole state saved and its QEMU ended (no processor, no memory taken); Start resumes it
inline void suspendMachine(QWidget *parent, const QString &id, std::function<void()> then)
{
    if (id.isEmpty())
        return;
    const QByteArray i = id.toUtf8();
    async(parent, [i] { return take(anthem_suspend_json(i.constData())); }, [parent, then](const QJsonObject &r) {
        complain(parent, r);
        if (then)
            then();
    });
}

// A suspended machine's saved state thrown away, asked first: it is off, as if its plug had been pulled then
inline void discardMachine(QWidget *parent, const QString &id, const QString &name, std::function<void()> then)
{
    if (id.isEmpty()
        || !sure(parent, QObject::tr("Anthem"), QObject::tr("Discard the saved state of \"%1\"?").arg(name),
                 QObject::tr("The VM is then powered off. Data the guest had not written to the virtual disk when it was suspended is lost."),
                 QObject::tr("Discard")))
        return;
    const QByteArray i = id.toUtf8();
    async(parent, [i] { return take(anthem_discard_json(i.constData())); }, [parent, then](const QJsonObject &r) {
        complain(parent, r);
        if (then)
            then();
    });
}

// Held still (on) or let go on
inline void pauseMachine(QWidget *parent, const QString &id, bool on, std::function<void()> then)
{
    if (id.isEmpty())
        return;
    const QByteArray i = id.toUtf8();
    async(parent, [i, on] { return take(anthem_pause_json(i.constData(), on ? 1 : 0)); }, [parent, then](const QJsonObject &r) {
        complain(parent, r);
        if (then)
            then();
    });
}

// Switched on: returns at once, `then` when its QEMU answers (true) or the start failed (false, said).
// What the library has to say of a start that worked is shown too.
inline void startMachine(QWidget *parent, const QString &id, std::function<void(bool)> then)
{
    if (id.isEmpty())
        return;
    const QByteArray i = id.toUtf8();
    async(parent, [i] { return take(anthem_start_json(i.constData())); }, [parent, then](const QJsonObject &r) {
        // (the caller first: its "starting" is over before a box is in front)
        if (then)
            then(r["ok"].toBool());
        complain(parent, r);
        if (r["ok"].toBool() && !r["note"].toString().isEmpty())
            QMessageBox::information(parent, QObject::tr("Anthem"), r["note"].toString());
    });
}

// The reset button: every device and vCPU back to its power-on state, asked first
inline void resetMachine(QWidget *parent, const QString &id, const QString &name, std::function<void()> then)
{
    if (id.isEmpty()
        || !sure(parent, QObject::tr("Anthem"), QObject::tr("Reset \"%1\"?").arg(name),
                 QObject::tr("The guest is not asked: data it has not written to the virtual disk is lost."), QObject::tr("Reset")))
        return;
    const QByteArray i = id.toUtf8();
    async(parent, [i] { return take(anthem_qmp_json(i.constData(), "system_reset", "")); }, [parent, then](const QJsonObject &r) {
        complain(parent, r);
        if (then)
            then();
    });
}
