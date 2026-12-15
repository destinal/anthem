// The launcher's Settings page: everything that is set for one machine, made from the library's
// catalogue (anthem_settings_json: host/core settings.rs), so a new setting appears here without a
// change to this file. A box for each group, a row for each setting: its name, the first sentence
// of its help, what it is set with (by its kind), and "Default" where it is not at its default.
// The rest - all of the help, what each choice means, what its value needs of this computer and
// of the stick - is in the row's tip and behind its "?". A change is kept at once (there is no
// Save); what the library says of it - an error, or that a running machine has it from its next
// start - is shown at its row, and after an error the row shows the value that is kept.
//
// The switch and the frame of boxes and rows are scribbler's settings.h (same author,
// GPL-2.0-or-later); the rows themselves are new.
#pragma once
#include "widgets.h"
#include "shell.h"

// A switch, as on a phone: on at the right.
class Switch : public QAbstractButton
{
public:
    explicit Switch(QWidget *parent = nullptr) : QAbstractButton(parent)
    {
        setCheckable(true);
        setCursor(Qt::PointingHandCursor);
        setFocusPolicy(Qt::StrongFocus);
        setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Fixed);
    }
    QSize sizeHint() const override { return {46, 26}; }

protected:
    void paintEvent(QPaintEvent *) override
    {
        const shell::Look l = shell::look();
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        if (!isEnabled())
            p.setOpacity(0.55);
        const QRectF r = QRectF(rect()).adjusted(1, 1, -1, -1);
        const QColor off = l.dark ? QColor(0x43, 0x4b, 0x59) : QColor(0xb4, 0xba, 0xc4);
        p.setPen(Qt::NoPen);
        p.setBrush(!isChecked() ? off : l.accent);
        p.drawRoundedRect(r, r.height() / 2, r.height() / 2);
        const double d = r.height() - 6;
        p.setBrush(Qt::white);
        p.drawEllipse(QRectF(isChecked() ? r.right() - 3 - d : r.left() + 3, r.top() + 3, d, d));
        if (hasFocus()) {
            p.setBrush(Qt::NoBrush);
            p.setPen(QPen(l.mark, 1.5));
            p.drawRoundedRect(r.adjusted(-0.25, -0.25, 0.25, 0.25), r.height() / 2, r.height() / 2);
        }
    }
};


// A box of choices that shows the chosen one by its word alone; what each means is in the list (as wide as its
// longest line)
class ChoiceBox : public QComboBox
{
public:
    using QComboBox::QComboBox;

protected:
    void paintEvent(QPaintEvent *) override
    {
        QStylePainter p(this);
        QStyleOptionComboBox o;
        initStyleOption(&o);
        p.drawComplexControl(QStyle::CC_ComboBox, o);
        const QRect field = style()->subControlRect(QStyle::CC_ComboBox, &o, QStyle::SC_ComboBoxEditField, this);
        o.currentText = fontMetrics().elidedText(currentData().toString(), Qt::ElideRight, field.width() - 4);
        p.drawControl(QStyle::CE_ComboBoxLabel, o);
    }
};

class SettingsPage : public QScrollArea
{
public:
    std::function<void()> onChanged;        // a setting of the machine was changed

    SettingsPage()
    {
        const shell::Look l = shell::look();
        setWidgetResizable(true);
        setFrameShape(QFrame::NoFrame);
        setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        auto *page = new QWidget;
        page->setStyleSheet(shell::sheet(l));
        auto *outer = new QHBoxLayout(page);
        outer->setContentsMargins(28, 18, 28, 22);
        auto *column = new QWidget;
        column->setMaximumWidth(880);
        outer->addWidget(column, 1);
        outer->addStretch(0);
        auto *v = new QVBoxLayout(column);
        v->setContentsMargins(0, 0, 0, 0);
        v->setSpacing(18);
        lead = words(tr("Changes are kept at once."), l.soft);
        v->addWidget(lead);
        groups = new QVBoxLayout;
        groups->setSpacing(22);
        v->addLayout(groups);
        wrong = words(QString(), l.badText);
        wrong->hide();
        v->addWidget(wrong);
        v->addStretch(1);
        setWidget(page);
        timer = new QTimer(this);
        connect(timer, &QTimer::timeout, this, [this] { fetch(); });
        timer->start(3000);
    }

    // the machine the page is of
    void setMachine(const QString &machine)
    {
        if (machine == id)
            return;
        id = machine;
        data = QJsonArray();
        shown.clear();
        said.clear();
        rebuild();
        fetch(true);
    }
    void refresh() { fetch(); }

    // The machine was switched off: what was said of its next start is true no longer
    void setRunning(bool on)
    {
        if (on == running)
            return;
        running = on;
        if (!on) {
            for (auto it = said.begin(); it != said.end();)
                it = it->second ? std::next(it) : said.erase(it);
            refreshItems();
        }
    }

    // For pictures and tests: "set KEY VALUE" (as chosen in its row), "default KEY" (its Default pressed),
    // "show KEY" (scrolled to that setting's row)
    void play(const QString &what, const QString &arg)
    {
        if (what == "set")
            apply(arg.section(' ', 0, 0), arg.section(' ', 1));
        else if (what == "default")
            apply(arg, QStringLiteral("default"));
        else if (what == "show" && items.contains(arg))
            ensureWidgetVisible(items[arg].box, 0, 40);
    }

protected:
    void showEvent(QShowEvent *e) override
    {
        QScrollArea::showEvent(e);
        fetch();
    }

private:
    struct Item {
        QWidget *box = nullptr;
        QLabel *name = nullptr, *help = nullptr, *note = nullptr;
        QPushButton *more = nullptr;        // "?": all there is to say of it
        QPushButton *toDefault = nullptr;
        Switch *onOff = nullptr;
        QSpinBox *spin = nullptr;
        QComboBox *choice = nullptr;        // (a list of choices, or a field with usual values to pick from)
        QLineEdit *edit = nullptr;
    };

    QLabel *words(const QString &text, const QColor &color, int weight = QFont::Normal, double scale = 1)
    {
        auto *w = new QLabel(text);
        w->setWordWrap(true);
        w->setTextFormat(Qt::PlainText);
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

    // again: asked anew though an answer is on its way (the machine is another, or a setting was just changed):
    // the answer on its way is dropped
    void fetch(bool again = false)
    {
        if ((asking && !again) || id.isEmpty() || !isVisible() || !window()->isVisible())
            return;
        asking = true;
        const QByteArray i = id.toUtf8();
        const quint64 mine = ++asks;
        async(this, [i] { return take(anthem_settings_json(i.constData())); }, [this, mine](const QJsonObject &r) {
            if (mine != asks)
                return;
            asking = false;
            wrong->setText(r["ok"].toBool() ? QString() : r["error"].toString());
            wrong->setVisible(!wrong->text().isEmpty());
            if (r["ok"].toBool())
                data = r["settings"].toArray();
            rebuild();
        });
    }

    QJsonObject setting(const QString &key) const
    {
        for (const auto &v : data)
            if (v.toObject()["key"].toString() == key)
                return v.toObject();
        return QJsonObject();
    }

    // ---- what there is

    // The boxes and rows, made again only when the catalogue is another (its settings, their kinds and choices)
    void rebuild()
    {
        QStringList all;
        for (const auto &v : std::as_const(data)) {
            const QJsonObject s = v.toObject();
            QString one = s["group"].toString() + '/' + s["key"].toString() + '/' + s["kind"].toString() + '/' + QString::number(s["min"].toInt()) + '/' + QString::number(s["max"].toInt());
            for (const auto &c : s["choices"].toArray())
                one += '/' + c.toObject()["value"].toString();
            all << one;
        }
        if (all != shown || id.isEmpty()) {
            shown = all;
            items.clear();
            while (QLayoutItem *it = groups->takeAt(0)) {
                if (it->widget())
                    it->widget()->deleteLater();
                delete it;
            }
            // a box for each group, in the catalogue's order
            QStringList names;
            for (const auto &v : std::as_const(data))
                if (!names.contains(v.toObject()["group"].toString()))
                    names << v.toObject()["group"].toString();
            for (const QString &g : std::as_const(names)) {
                QStringList keys;
                for (const auto &v : std::as_const(data))
                    if (v.toObject()["group"].toString() == g)
                        keys << v.toObject()["key"].toString();
                group(g, keys);
            }
        }
        lead->setVisible(!data.isEmpty());
        refreshItems();
    }

    // a titled group: a box with a row for each setting
    void group(const QString &title, const QStringList &keys)
    {
        const shell::Look l = shell::look();
        auto *g = new QWidget;
        auto *v = new QVBoxLayout(g);
        v->setContentsMargins(0, 0, 0, 0);
        v->setSpacing(4);
        v->addWidget(words(title, l.text, QFont::DemiBold, 1.15));
        v->addSpacing(4);
        auto *card = new QFrame;
        card->setObjectName(QStringLiteral("shellCard"));
        auto *cl = new QVBoxLayout(card);
        cl->setContentsMargins(1, 1, 1, 1);
        cl->setSpacing(0);
        for (const QString &key : keys) {
            if (cl->count()) {
                auto *rule = new QFrame;
                rule->setFixedHeight(1);
                rule->setStyleSheet(QStringLiteral("background: %1;").arg(shell::blend(l.card, l.line, 0.7).name()));
                cl->addWidget(rule);
            }
            cl->addWidget(row(key));
        }
        v->addWidget(card);
        groups->addWidget(g);
    }

    enum { ControlWidth = 300 };

    // one setting: its name and its help; "Default"; what it is set with
    QWidget *row(const QString &key)
    {
        const shell::Look l = shell::look();
        const QJsonObject s = setting(key);
        const QString kind = s["kind"].toString(), label = s["label"].toString();
        Item it;
        it.box = new QWidget;
        auto *h = new QHBoxLayout(it.box);
        h->setContentsMargins(16, 10, 14, 10);
        h->setSpacing(12);
        auto *texts = new QVBoxLayout;
        texts->setSpacing(2);
        it.name = words(label, l.text, QFont::Medium);
        // (its first sentence: the rest is behind "?")
        const QString help = s["help"].toString();
        const qsizetype stop = help.indexOf(QStringLiteral(". "));
        it.help = words(stop < 0 ? help : help.left(stop + 1), l.soft);
        it.note = words(QString(), l.soft);
        texts->addWidget(it.name);
        texts->addWidget(it.help);
        texts->addWidget(it.note);
        h->addLayout(texts, 1);
        it.more = new QPushButton(QStringLiteral("?"));
        it.more->setProperty("shell", "link");
        it.more->setStyleSheet(QStringLiteral("QPushButton { padding: 6px 6px; }"));
        it.more->setCursor(Qt::PointingHandCursor);
        it.more->setAccessibleName(tr("%1: more about it").arg(label));
        QPushButton *more = it.more;
        connect(more, &QPushButton::clicked, more, [more] { QToolTip::showText(more->mapToGlobal(QPoint(0, more->height())), more->toolTip(), more, QRect(), 30000); });
        h->addWidget(it.more);
        it.toDefault = new QPushButton(tr("Default"));
        it.toDefault->setProperty("shell", "link");
        it.toDefault->setStyleSheet(QStringLiteral("QPushButton { padding: 6px 4px; }"));
        it.toDefault->setCursor(Qt::PointingHandCursor);
        it.toDefault->setAccessibleName(tr("%1: back to the default").arg(label));
        const QString usual = s["default"].toString();
        it.toDefault->setToolTip(usual.isEmpty() ? tr("Back to the default: none") : tr("Back to the default: %1").arg(usual));
        connect(it.toDefault, &QPushButton::clicked, this, [this, key] { apply(key, QStringLiteral("default")); });
        h->addWidget(it.toDefault);
        // what it is set with
        if (kind == "onoff") {
            it.onOff = new Switch;
            it.onOff->setAccessibleName(label);
            connect(it.onOff, &QAbstractButton::clicked, this, [this, key](bool on) { apply(key, on ? QStringLiteral("on") : QStringLiteral("off")); });
            h->addWidget(it.onOff);
        } else if (kind == "int") {
            it.spin = new QSpinBox;
            it.spin->setRange(s["min"].toInt(), s["max"].toInt());
            it.spin->setAccessibleName(label);
            it.spin->setKeyboardTracking(false);        // (a number being typed is not a choice until it is whole)
            it.spin->setMinimumWidth(90);
            QSpinBox *spin = it.spin;
            // (the arrows held: the last number counts, once they rest)
            auto *rest = new QTimer(spin);
            rest->setSingleShot(true);
            rest->setInterval(500);
            connect(spin, &QSpinBox::valueChanged, rest, [rest] { rest->start(); });
            connect(rest, &QTimer::timeout, this, [this, key, spin] {
                if (QString::number(spin->value()) != setting(key)["value"].toString())
                    apply(key, QString::number(spin->value()));
            });
            h->addWidget(it.spin);
        } else if (kind == "choice" || kind == "size" || kind == "resolution") {
            it.choice = new ChoiceBox;
            it.choice->setAccessibleName(label);
            it.choice->setFixedWidth(ControlWidth);
            QComboBox *c = it.choice;
            if (kind == "choice") {
                for (const auto &v : s["choices"].toArray()) {
                    const QJsonObject ch = v.toObject();
                    c->addItem(QStringLiteral("%1 — %2").arg(ch["value"].toString(), ch["means"].toString()), ch["value"].toString());
                    c->setItemData(c->count() - 1, ch["means"].toString(), Qt::ToolTipRole);
                }
                // (the list as wide as its longest line, whatever the box's width)
                c->view()->setTextElideMode(Qt::ElideNone);
                c->view()->setMinimumWidth(c->view()->sizeHintForColumn(0) + 28);
                connect(c, &QComboBox::activated, this, [this, key, c] {
                    if (c->currentData().toString() != setting(key)["value"].toString())
                        apply(key, c->currentData().toString());
                });
            } else {
                // a field for any value, with the usual ones to pick from
                c->setEditable(true);
                c->setInsertPolicy(QComboBox::NoInsert);
                c->addItems(kind == "size" ? QStringList{"4G", "6G", "8G", "12G", "16G", "24G", "32G"}
                                           : QStringList{"1280x720", "1280x800", "1440x900", "1600x900", "1920x1080", "1920x1200", "2560x1440", "3840x2160"});
                c->lineEdit()->setPlaceholderText(kind == "size" ? tr("6G, 8192M") : tr("1920x1080"));
                const auto chosen = [this, key, c] {
                    const QString t = c->currentText().trimmed();
                    if (!t.isEmpty() && t != setting(key)["value"].toString())
                        apply(key, t);
                };
                connect(c, &QComboBox::activated, this, chosen);
                connect(c->lineEdit(), &QLineEdit::editingFinished, this, chosen);
            }
            h->addWidget(it.choice);
        } else {
            // text, a list of forwarded ports, a folder or a file of this computer: a field (and Browse)
            const bool folder = kind == "folder", file = kind == "file";
            it.edit = new QLineEdit;
            it.edit->setAccessibleName(label);
            it.edit->setPlaceholderText(kind == "forwards" ? tr("tcp:2222:22") : folder ? tr("none") : file ? tr("the default") : QString());
            QLineEdit *e = it.edit;
            connect(e, &QLineEdit::editingFinished, this, [this, key, e] {
                if (e->text().trimmed() != setting(key)["value"].toString())
                    apply(key, e->text().trimmed());
            });
            if (folder || file) {
                auto *both = new QWidget;
                both->setFixedWidth(ControlWidth);
                auto *bl = new QHBoxLayout(both);
                bl->setContentsMargins(0, 0, 0, 0);
                bl->setSpacing(6);
                bl->addWidget(e, 1);
                auto *browse = new QPushButton(tr("Browse…"));
                browse->setProperty("shell", "small");
                browse->setAccessibleName(tr("%1: browse").arg(label));
                connect(browse, &QPushButton::clicked, this, [this, key, e, folder, label] {
                    const QString from = e->text().isEmpty() ? QDir::homePath() : e->text();
                    const QString to = folder ? QFileDialog::getExistingDirectory(this, label, from) : QFileDialog::getOpenFileName(this, label, from);
                    if (!to.isEmpty() && to != setting(key)["value"].toString())
                        apply(key, to);
                });
                bl->addWidget(browse);
                h->addWidget(both);
            } else {
                e->setFixedWidth(ControlWidth);
                h->addWidget(e);
            }
        }
        items.insert(key, it);
        return it.box;
    }

    // ---- what the rows say

    // back: the setting whose change was refused - its row shows the kept value again, whatever was typed there
    void refreshItems(const QString &back = QString())
    {
        const shell::Look l = shell::look();
        for (auto i = items.begin(); i != items.end(); ++i) {
            const QString key = i.key();
            const bool force = key == back;
            const Item &it = i.value();
            const QJsonObject s = setting(key);
            const QString value = s["value"].toString(), usual = s["default"].toString();
            it.toDefault->setVisible(!s["is_default"].toBool(true));
            // All there is to say of it, in its tip and behind "?": the whole help, what each choice means, and
            // what this value needs ("*": every value but the default) - whether that is met is not known here
            QStringList all{s["help"].toString()};
            for (const auto &v : s["choices"].toArray())
                all << QStringLiteral("%1: %2").arg(v.toObject()["value"].toString(), v.toObject()["means"].toString());
            QStringList needs;
            for (const auto &v : s["needs"].toArray()) {
                const QJsonObject n = v.toObject();
                if (n["value"].toString() == value || (n["value"].toString() == "*" && value != usual))
                    needs << n["needs"].toString();
            }
            if (!needs.isEmpty())
                all << tr("Needs %1.").arg(needs.join(tr(", and ")));
            const QString tip = QStringLiteral("<qt>") + all.join('\n').toHtmlEscaped().replace('\n', QStringLiteral("<br>")) + QStringLiteral("</qt>");
            it.more->setToolTip(tip);
            it.name->setToolTip(tip);
            it.help->setToolTip(tip);
            it.more->setVisible(all.size() > 1 || all[0] != it.help->text());
            // what the library said of the last change: an error (in red), or a note
            const QPair<QString, bool> note = said.value(key);
            if (it.note->text() != note.first || it.note->isHidden() == !note.first.isEmpty()) {
                QPalette p = it.note->palette();
                p.setColor(QPalette::WindowText, note.second ? l.badText : l.waitText);
                it.note->setPalette(p);
                it.note->setText(note.first);
                it.note->setVisible(!note.first.isEmpty());
            }
            // its value in what it is set with (not under the hands of someone who is typing one)
            if (it.onOff) {
                it.onOff->setChecked(value == "on");
            } else if (it.spin) {
                if (force || !it.spin->hasFocus()) {
                    QSignalBlocker b(it.spin);
                    it.spin->setValue(value.toInt());
                }
            } else if (it.choice && !it.choice->isEditable()) {
                if (!it.choice->view()->isVisible())
                    it.choice->setCurrentIndex(it.choice->findData(value));
                it.choice->setToolTip(it.choice->currentText());
            } else if (it.choice) {
                if ((force || !(it.choice->hasFocus() && it.choice->lineEdit()->isModified())) && !it.choice->view()->isVisible() && it.choice->currentText() != value) {
                    QSignalBlocker b(it.choice);
                    it.choice->setCurrentText(value);
                    it.choice->lineEdit()->setModified(false);
                }
            } else if (it.edit) {
                if ((force || !(it.edit->hasFocus() && it.edit->isModified())) && it.edit->text() != value) {
                    it.edit->setText(value);
                    it.edit->setCursorPosition(0);
                    it.edit->setToolTip(value);
                }
            }
        }
    }

    // ---- changing them

    // One setting written (anthem_set_settings_json): what the library answers is said at its row. `value` is
    // as it would be written after KEY= on the command line; "default" takes the setting back to its default.
    void apply(const QString &key, const QString &value)
    {
        if (id.isEmpty())
            return;
        const QByteArray i = id.toUtf8(), j = QJsonDocument(QJsonObject{{key, value}}).toJson(QJsonDocument::Compact);
        const QString asked = id;
        async(this, [i, j] { return take(anthem_set_settings_json(i.constData(), j.constData())); }, [this, asked, key](const QJsonObject &r) {
            if (asked != id)
                return;
            if (r["ok"].toBool()) {
                const QString note = r["note"].toString();
                note.isEmpty() ? (void)said.remove(key) : (void)said.insert(key, {note, false});
                if (onChanged)
                    onChanged();
            } else {
                said.insert(key, {r["error"].toString(tr("Something went wrong.")), true});
            }
            refreshItems(r["ok"].toBool() ? QString() : key);
            fetch(true);
        });
    }

    QString id;
    QJsonArray data;                // anthem_settings_json's "settings": the catalogue with this machine's values
    QStringList shown;              // the catalogue the rows were made from
    QHash<QString, Item> items;
    QHash<QString, QPair<QString, bool>> said;      // by setting: what the library said of its last change, and whether it is an error
    QVBoxLayout *groups;
    QLabel *lead, *wrong;
    QTimer *timer;
    quint64 asks = 0;               // the answers asked for so far: only the last one counts
    bool asking = false, running = false;
};
