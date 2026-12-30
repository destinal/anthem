// The Settings page "Machine identity": what the guest reads as its Mac model, board ID, serial numbers, ROM and
// system UUID (anthem_identity_*_json: host/core identity.rs). Off by default; turning it on is confirmed with the
// risks. A change is written to the machine's boot partition at once, if every value is one the loader takes;
// else the reason is at the field and what was written before stays.
#pragma once
#include "widgets.h"
#include "shell.h"
#include "actions.h"

namespace settings
{
class Identity : public QWidget
{
    Q_DECLARE_TR_FUNCTIONS(settings::Identity)

public:
    Identity(const QString &machine, QWidget *parent = nullptr) : QWidget(parent), id(machine.toUtf8())
    {
        const shell::Look l = shell::look();
        auto *v = new QVBoxLayout(this);
        v->setContentsMargins(0, l.px(6), 0, 0);
        v->setSpacing(l.px(8));
        on = new QCheckBox(tr("Give this VM a machine identity (SMBIOS model and serial numbers)"));
        on->setProperty("shell", "check");
        on->setEnabled(false);
        v->addWidget(on);
        v->addWidget(words(tr("Off by default: the guest reports model Anathema1,1 and has no serial number. "
                              "With it on, every program in the guest can read the values below, and Apple’s services see them. Apple may lock your account."), l.soft));
        notice = words(QString(), l.badText);
        notice->hide();
        v->addWidget(notice);
        accepts = words(QString(), l.soft);
        v->addWidget(accepts);
        random = new QPushButton(tr("Generate random"));
        random->setProperty("shell", "plain");
        v->addWidget(random, 0, Qt::AlignLeft);
        static const char *const keys[] = {"model", "board_id", "serial", "mlb", "rom", "uuid"};
        const QString labels[] = {tr("Model identifier"), tr("Board ID"), tr("Serial number"), tr("Logic board serial (MLB)"), tr("ROM (MAC address)"), tr("Hardware UUID")};
        const QString hints[] = {tr("Name1,2"), tr("Mac- and 8 or 16 hex digits"), tr("8 to 14 letters and digits"), tr("13 to 17 letters and digits"), tr("12 hex digits"),
                                 tr("Empty: the VM keeps its own")};
        for (int n = 0; n < 6; n++) {
            Field f;
            f.key = keys[n];
            auto *name = words(labels[n], l.text, QFont::DemiBold);
            f.edit = new QLineEdit;
            f.edit->setProperty("shell", "find");
            f.edit->setPlaceholderText(hints[n]);
            f.edit->setAccessibleName(labels[n]);
            f.edit->setMaxLength(48);
            name->setBuddy(f.edit);
            f.error = words(QString(), l.badText);
            f.error->hide();
            v->addWidget(name);
            v->addWidget(f.edit);
            v->addWidget(f.error);
            connect(f.edit, &QLineEdit::editingFinished, this, [this] { save(); });
            fields << f;
        }
        v->addWidget(words(tr("The VM gets this as its SMBIOS system UUID; macOS shows a different Hardware UUID. Changing the hardware UUID hides the guest’s data protection keychain: passwords saved in it are no longer found."), l.soft));
        state = words(QString(), l.soft);
        v->addWidget(state);
        connect(on, &QCheckBox::clicked, this, [this](bool ticked) { ticked ? turnOn() : turnOff(); });
        connect(random, &QPushButton::clicked, this, [this] { generate(); });
        enable();
        load();
    }

    // asked anew: the page is new, or the machine was started or switched off
    void load()
    {
        const QByteArray i = id;
        async(this, [i] { return take(anthem_identity_json(i.constData())); }, [this](const QJsonObject &r) {
            if (!r["ok"].toBool()) {
                say(r["error"].toString(), true);
                return;
            }
            available = r["available"].toBool();
            running = r["running"].toBool();
            const bool byHand = r["by_hand"].toBool();
            on->setChecked(r["on"].toBool());
            const QJsonObject values = r["values"].toObject();
            for (const Field &f : std::as_const(fields))
                f.edit->setText(QString(f.key) == "uuid" ? r["uuid"].toString() : values[f.key].toString());
            saved = asked();
            accepts->setText(!available ? QString()
                             : byHand  ? tr("This VM’s loader takes any well-formed values. An empty field keeps the VM’s own value.")
                                       : tr("This VM’s loader takes generated identities only: all five values, of model iMac20,1 and consistent with each other. "
                                            "Other values need a newer loader."));
            accepts->setVisible(available);
            say(!available ? r["why"].toString()
                : running  ? tr("Power off the VM to change its machine identity.")
                : r["damaged"].toBool() ? tr("The identity file on the boot partition is damaged or not one this loader takes: the guest ignores it.")
                                        : QString(),
                !available || r["damaged"].toBool());
            loaded = true;
            enable();
        });
    }

    // For pictures and tests: "tick", "untick", "random", "FIELD VALUE", "say". No value is printed.
    void press(const QString &what)
    {
        const QString verb = what.section(' ', 0, 0);
        if (verb == "tick" || verb == "untick") {
            if (on->isEnabled() && on->isChecked() != (verb == "tick"))
                on->click();
        } else if (verb == "random") {
            if (random->isEnabled())
                random->click();
        } else if (verb == "say") {
            QStringList filled, wrong;
            for (const Field &f : std::as_const(fields)) {
                if (!f.edit->text().isEmpty())
                    filled << f.key;
                if (!f.error->text().isEmpty())
                    wrong << f.key;
            }
            fprintf(stderr, "identity: available=%d running=%d ticked=%d editable=%d filled=%s wrong=%s state=%s\n", available, running, on->isChecked(),
                    fields[0].edit->isEnabled(), qPrintable(filled.join(',')), qPrintable(wrong.join(',')), qPrintable(state->text()));
        } else {
            for (const Field &f : std::as_const(fields))
                if (f.key == verb && f.edit->isEnabled()) {
                    f.edit->setText(what.section(' ', 1));
                    save();
                }
        }
    }

private:
    struct Field {
        const char *key = "";
        QLineEdit *edit = nullptr;
        QLabel *error = nullptr;
    };

    static QLabel *words(const QString &text, const QColor &color, int weight = QFont::Normal)
    {
        auto *w = new QLabel(text);
        w->setWordWrap(true);
        w->setTextFormat(Qt::PlainText);
        QPalette p = w->palette();
        p.setColor(QPalette::WindowText, color);
        w->setPalette(p);
        QFont f = w->font();
        f.setWeight(QFont::Weight(weight));
        w->setFont(f);
        return w;
    }

    void say(const QString &text, bool bad = false)
    {
        // (why nothing can be changed stands above the fields, what a change did below them)
        const bool blocked = !available || running || bad;
        notice->setText(blocked ? text : QString());
        notice->setVisible(blocked && !text.isEmpty());
        state->setText(blocked ? QString() : text);
    }

    void enable()
    {
        const bool may = loaded && available && !running;
        on->setEnabled(may);
        random->setEnabled(may && on->isChecked());
        for (const Field &f : std::as_const(fields))
            f.edit->setEnabled(may && on->isChecked());
    }

    QJsonObject asked() const
    {
        QJsonObject o;
        for (const Field &f : fields)
            o[f.key] = f.edit->text().trimmed();
        return o;
    }

    bool empty() const
    {
        for (const Field &f : fields)
            if (!f.edit->text().trimmed().isEmpty())
                return false;
        return true;
    }

    void turnOn()
    {
        const QString more = tr("The values are made or typed on this PC, not issued by Apple. Every program in the guest can read them, and Apple’s services see them.\n\n"
                                "They are checked against no server. Apple’s services may refuse them or lock the account you sign in with, and using them can break Apple’s terms. "
                                "It can’t be ruled out that a number belongs to somebody’s real Mac.\n\n"
                                "It doesn’t mean that signing in will work. If you turn it on, you do so at your own risk.");
        const bool yes = sure(this, tr("Anthem"), tr("Give this VM a machine identity? Apple may lock your account."), more, tr("I understand, turn it on"));
        on->setChecked(yes);
        enable();
        if (yes)
            say(tr("Nothing written yet: use Generate random or fill in the fields."));
    }

    void turnOff()
    {
        for (const Field &f : std::as_const(fields)) {
            f.edit->clear();
            f.error->clear();
            f.error->hide();
        }
        enable();
        send(QByteArray());
    }

    void generate()
    {
        async(this, [] { return take(anthem_identity_random_json()); }, [this](const QJsonObject &r) {
            if (!r["ok"].toBool()) {
                say(r["error"].toString(), true);
                return;
            }
            if (!on->isChecked() || running)
                return;
            // (the UUID is left as it is: the generator of Anathema 0.2.0 makes none)
            for (const Field &f : std::as_const(fields))
                if (QString(f.key) != "uuid")
                    f.edit->setText(r[f.key].toString());
            save();
        });
    }

    void save()
    {
        if (!loaded || !on->isChecked() || !available || running || empty())
            return;
        const QJsonObject now = asked();
        if (now == saved)
            return;
        saved = now;
        send(QJsonDocument(now).toJson(QJsonDocument::Compact));
    }

    // one write at a time (each rewrites the boot partition); what comes while one runs is sent after it
    void send(const QByteArray &values)
    {
        next = values;
        waiting = true;
        if (writing)
            return;
        writing = true;
        waiting = false;
        say(tr("Writing…"));
        const QByteArray i = id;
        async(this, [i, values] { return take(anthem_identity_set_json(i.constData(), values.constData())); }, [this, values](const QJsonObject &r) {
            writing = false;
            if (waiting) {
                send(next);
                return;
            }
            const QJsonObject wrong = r["fields"].toObject();
            for (const Field &f : std::as_const(fields)) {
                f.error->setText(wrong[f.key].toString());
                f.error->setVisible(!f.error->text().isEmpty());
            }
            if (!r["ok"].toBool()) {
                saved = QJsonObject();
                say(r["error"].toString(), true);
            } else if (!wrong.isEmpty()) {
                say(tr("Not written: correct the fields marked."));
            } else {
                say(values.isEmpty() ? tr("Removed: from its next start the guest has its own values.") : tr("Written to the VM’s boot partition: used from its next start."));
            }
        });
    }

    QByteArray id, next;
    QCheckBox *on = nullptr;
    QPushButton *random = nullptr;
    QLabel *notice = nullptr, *accepts = nullptr, *state = nullptr;
    QList<Field> fields;
    QJsonObject saved;
    bool loaded = false, available = false, running = false, writing = false, waiting = false;
};
}
