// The machine's logs, one at a time: which log (the kernel's console, what QEMU said, what the last
// start said), find in it (Enter: next, Shift+Enter: previous), follow its end while the machine
// runs, read it again. In the launcher's Logs tab.
//
// From scribbler's logview.h (same author, GPL-2.0-or-later), without what was Klipper's.
#pragma once
#include "widgets.h"
#include "shell.h"

class LogView : public QWidget
{
public:
    std::function<bool()> running;                  // the machine runs (the view follows the log only then)

    explicit LogView(QWidget *parent = nullptr) : QWidget(parent)
    {
        const shell::Look look = shell::look();
        setStyleSheet(shell::sheet(look));
        auto *l = new QVBoxLayout(this);
        auto *row = new QHBoxLayout;
        which = new QComboBox;
        which->setSizeAdjustPolicy(QComboBox::AdjustToContents);
        which->setAccessibleName(tr("Which log"));
        // (the names the library has for them: anthem_log_json)
        which->addItem(tr("Kernel console (serial)"), QStringLiteral("serial"));
        which->addItem(tr("QEMU"), QStringLiteral("qemu"));
        which->addItem(tr("Last start"), QStringLiteral("launch"));
        row->addWidget(which);
        find = new QLineEdit;
        find->setPlaceholderText(tr("Find in this log"));
        find->setAccessibleName(tr("Find in this log"));
        find->setClearButtonEnabled(true);
        find->setMinimumWidth(180);
        find->setMaximumWidth(260);
        find->setToolTip(tr("Enter: next match; Shift+Enter: previous match"));
        find->installEventFilter(this);
        row->addWidget(find, 1);
        found = new QLabel;
        found->setEnabled(false);
        row->addWidget(found);
        follow = new QCheckBox(tr("Follow"));
        follow->setToolTip(tr("Stay at the log's end and read it again every few seconds while the machine runs"));
        follow->setChecked(true);
        row->addWidget(follow);
        auto *again = new QPushButton(tr("Reload"));
        row->addWidget(again);
        hint = new shell::OneLine;
        hint->setColor(look.softer);
        row->addWidget(hint, 2);
        l->addLayout(row);
        text = new QPlainTextEdit;
        text->setReadOnly(true);
        text->setLineWrapMode(QPlainTextEdit::NoWrap);
        text->setFont(QFontDatabase::systemFont(QFontDatabase::FixedFont));
        new Marks(text->document());
        l->addWidget(text, 1);
        connect(which, &QComboBox::currentIndexChanged, this, [this] { readLog(); });
        connect(again, &QPushButton::clicked, this, [this] { readLog(); });
        connect(find, &QLineEdit::textChanged, this, [this] {
            findInLog(0);
            // (looking for something: in much more of the log than the end that is shown otherwise)
            if (find->text().isEmpty() == deep)
                readLog();
        });
        connect(find, &QLineEdit::returnPressed, this, [this] { findInLog(1); });
        auto *t = new QTimer(this);
        connect(t, &QTimer::timeout, this, [this] {
            if (isVisible() && follow->isChecked() && running && running() && find->text().isEmpty())
                readLog();
        });
        t->start(2500);
    }

    QLineEdit *findField() const { return find; }

    // The logs of machine `id`: the one chosen is read. Again for the same machine: read again, the choice kept.
    void load(const QString &id)
    {
        if (id != machine) {
            machine = id;
            text->clear();
            raw.clear();
        }
        readLog();
    }

    // the log of that name in front ("serial", "qemu", "launch")
    void choose(const QString &log)
    {
        const int at = which->findData(log);
        if (at >= 0 && at != which->currentIndex())
            which->setCurrentIndex(at);
    }

protected:
    // Shift+Enter in the find field: the match before
    bool eventFilter(QObject *o, QEvent *e) override
    {
        if (o == find && e->type() == QEvent::KeyPress) {
            auto *k = static_cast<QKeyEvent *>(e);
            if ((k->key() == Qt::Key_Return || k->key() == Qt::Key_Enter) && (k->modifiers() & Qt::ShiftModifier)) {
                findInLog(-1);
                return true;
            }
        }
        return QWidget::eventFilter(o, e);
    }

private:
    // A line of a log that says something went wrong
    static bool problem(const QString &line)
    {
        // (QEMU's own arguments name a panic too - "pvpanic", "panic=pause": not trouble)
        static const QRegularExpression bad(QStringLiteral("\\bpanic\\b(?!=)|error|fail|cannot|could not|not found|refus|timed? ?out|unable to|exception"),
                                            QRegularExpression::CaseInsensitiveOption);
        return bad.match(line).hasMatch();
    }

    // what is read of a log to read along: its end; and while something is looked for
    enum : quint64 { END_BYTES = 256 * 1024, FIND_BYTES = 16 * 1024 * 1024 };

    // In a log: the lines that say something went wrong stand out, the rest is dimmed
    class Marks : public QSyntaxHighlighter
    {
    public:
        using QSyntaxHighlighter::QSyntaxHighlighter;

    protected:
        void highlightBlock(const QString &line) override
        {
            const shell::Look l = shell::look();
            QTextCharFormat f;
            if (problem(line)) {
                f.setForeground(l.waitText);
                f.setFontWeight(QFont::DemiBold);
            } else {
                f.setForeground(l.soft);
            }
            setFormat(0, int(line.size()), f);
        }
    };

    // The text of the field in the log: every place marked, one of them the place the view is at.
    // step: 0 the first from where the view is, 1 the next, -1 the one before
    void findInLog(int step)
    {
        const QString want = find->text();
        QList<QTextEdit::ExtraSelection> sel;
        found->clear();
        if (want.isEmpty()) {
            text->setExtraSelections(sel);
            return;
        }
        const shell::Look l = shell::look();
        QTextDocument *doc = text->document();
        QList<QTextCursor> places;
        for (QTextCursor c = doc->find(want, 0); !c.isNull() && places.size() < 2000; c = doc->find(want, c))
            places << c;
        if (places.isEmpty()) {
            text->setExtraSelections(sel);
            found->setText(deep ? tr("not found in the %1 lines of this log").arg(QLocale().toString(doc->blockCount())) : tr("not found in this log"));
            return;
        }
        // (the place: the one at or after the cursor, or the next / the one before it)
        const int here = text->textCursor().selectionStart();
        int at = 0;
        while (at < places.size() - 1 && places[at].selectionStart() < here)
            at++;
        if (step && places[at].selectionStart() == here)
            at = int((at + step + places.size()) % places.size());
        else if (step < 0)
            at = int((at - 1 + places.size()) % places.size());
        for (int k = 0; k < places.size(); k++) {
            QTextEdit::ExtraSelection m;
            m.cursor = places[k];
            m.format.setBackground(k == at ? l.accent : l.picked);
            m.format.setForeground(k == at ? QColor(Qt::white) : l.text);
            sel << m;
        }
        text->setExtraSelections(sel);
        QTextCursor c = places[at];
        c.setPosition(c.selectionStart());
        text->setTextCursor(c);
        text->centerCursor();
        found->setText(deep ? tr("%1 of %2 in %3 lines").arg(at + 1).arg(places.size()).arg(QLocale().toString(doc->blockCount())) : tr("%1 of %2").arg(at + 1).arg(places.size()));
    }

    void readLog()
    {
        const QString w0 = which->currentData().toString();
        if (w0.isEmpty() || machine.isEmpty() || busy)
            return;
        busy = true;
        const QByteArray i = machine.toUtf8(), w = w0.toUtf8();
        const bool all = !find->text().isEmpty();
        const QString asked = machine + "/" + w0;
        async(this, [i, w, all] { return take(anthem_log_json(i.constData(), w.constData(), all ? FIND_BYTES : END_BYTES)); }, [this, asked, all, w0](const QJsonObject &r) {
            busy = false;
            if (asked != machine + "/" + which->currentData().toString() || all != !find->text().isEmpty())
                return readLog();
            deep = all;
            const QString t = r["ok"].toBool() ? r["text"].toString() : QString();
            hint->setText(!r["ok"].toBool() ? r["error"].toString()
                          : !t.isEmpty() ? QString()
                          : w0 == "launch" ? tr("Nothing yet: this machine has not been started.") : tr("Nothing yet: this log is written while the machine runs."));
            if (t == raw)
                return;
            raw = t;
            QScrollBar *sb = text->verticalScrollBar();
            const bool atEnd = sb->value() >= sb->maximum() - 4;
            const int at = sb->value();
            text->setPlainText(t);
            sb->setValue(atEnd || follow->isChecked() ? sb->maximum() : at);
            if (!find->text().isEmpty())
                findInLog(0);
        });
    }

    QString machine;
    shell::OneLine *hint;
    QLabel *found;
    QComboBox *which;
    QLineEdit *find;
    QCheckBox *follow;
    QPlainTextEdit *text;
    QString raw;                    // the log's own text as shown
    bool deep = false;              // much more than the log's end was read, for the find field
    bool busy = false;
};
