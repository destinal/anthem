// The launcher window's frame: the list of machines on the left (a field to find one, New), the
// marked machine's header (name, state, what can be done with it) and the look of the tab row
// under it. What the tabs hold is elsewhere (overview.h, settings.h, logview.h, main.cpp).
// The colours come from the user's theme; only the accents (the blue of the main button, the
// green, amber, red and grey of a state) are this program's own, in a dark and a light set.
//
// From scribbler's shell.h (same author, GPL-2.0-or-later).
#pragma once
#include <QtWidgets>
#include <cmath>
#include <functional>
namespace shell {

struct Look {
    bool dark;
    QColor window, side, card, line, text, soft, softer;
    QColor accent, accentOver, link, mark, picked, over;
    QColor okBack, okText, waitBack, waitText, offBack, offText;
    QColor noteBack, noteLine, noteTitle, noteText;
    QColor badBack, badLine, badText, badMore;      // a kernel panic: its card, the row's words, the pill
    QColor dotOn, dotWait, dotOff, dotBad;
    int base;       // the theme's text size in pixels; the other sizes are told from it
    int small() const { return qMax(10, qRound(base * 0.87)); }
};

inline QColor blend(const QColor &a, const QColor &b, double t)
{
    return QColor(qRound(a.red() + (b.red() - a.red()) * t), qRound(a.green() + (b.green() - a.green()) * t), qRound(a.blue() + (b.blue() - a.blue()) * t));
}

inline Look look()
{
    const QPalette p = QApplication::palette();
    Look l;
    l.window = p.color(QPalette::Window);
    l.text = p.color(QPalette::WindowText);
    l.dark = l.window.lightness() < 128;
    l.side = l.dark ? blend(l.window, Qt::white, 0.03) : blend(l.window, Qt::black, 0.04);
    l.card = l.dark ? blend(l.window, Qt::white, 0.05) : blend(l.window, Qt::white, 0.75);
    l.line = blend(l.window, l.text, l.dark ? 0.16 : 0.20);
    l.soft = blend(l.text, l.window, 0.22);
    l.softer = blend(l.text, l.window, 0.36);
    l.accent = QColor(0x2f, 0x6f, 0xd0);
    l.accentOver = QColor(0x3d, 0x7f, 0xe0);
    l.link = l.dark ? QColor(0x7d, 0xb8, 0xff) : QColor(0x1d, 0x58, 0xb0);
    l.mark = l.dark ? QColor(0x5a, 0xa9, 0xff) : l.accent;
    l.picked = l.dark ? blend(l.window, QColor(0x3a, 0x6d, 0xb5), 0.38) : blend(l.window, l.accent, 0.20);
    l.over = blend(l.side, l.text, 0.06);
    l.okBack = l.dark ? QColor(0x17, 0x32, 0x24) : QColor(0xd7, 0xf0, 0xe0);
    l.okText = l.dark ? QColor(0x7f, 0xe0, 0xa4) : QColor(0x14, 0x5a, 0x34);
    l.waitBack = l.dark ? QColor(0x3a, 0x2f, 0x16) : QColor(0xfa, 0xe9, 0xc4);
    l.waitText = l.dark ? QColor(0xf4, 0xc5, 0x73) : QColor(0x6e, 0x49, 0x00);
    l.offBack = l.dark ? blend(l.window, Qt::white, 0.09) : blend(l.window, Qt::black, 0.09);
    l.offText = l.soft;
    l.noteBack = l.dark ? QColor(0x2b, 0x24, 0x16) : QColor(0xfd, 0xf3, 0xda);
    l.noteLine = l.dark ? QColor(0x6b, 0x54, 0x20) : QColor(0xe0, 0xc0, 0x74);
    l.noteTitle = l.waitText;
    l.noteText = l.dark ? QColor(0xd9, 0xc9, 0xa3) : QColor(0x57, 0x45, 0x18);
    l.dotOn = l.dark ? QColor(0x5f, 0xd0, 0x8a) : QColor(0x2a, 0xa3, 0x5e);
    l.dotWait = l.dark ? QColor(0xf0, 0xb4, 0x5a) : QColor(0xd8, 0x92, 0x22);
    l.dotOff = l.dark ? QColor(0x5b, 0x64, 0x72) : QColor(0x9a, 0xa1, 0xab);
    l.badBack = l.dark ? QColor(0x3a, 0x1c, 0x1c) : QColor(0xfd, 0xe3, 0xe3);
    l.badLine = l.dark ? QColor(0x7a, 0x34, 0x34) : QColor(0xe8, 0xa0, 0xa0);
    l.badText = l.dark ? QColor(0xff, 0x9a, 0x9a) : QColor(0xa1, 0x20, 0x20);
    l.badMore = l.dark ? QColor(0xe8, 0xc3, 0xc3) : QColor(0x6b, 0x22, 0x22);
    l.dotBad = l.dark ? QColor(0xef, 0x6f, 0x6f) : QColor(0xc5, 0x30, 0x30);
    l.base = QFontInfo(QApplication::font()).pixelSize();
    return l;
}

// The style sheet of this frame's own buttons, fields and boxes. Every rule names a property
// or an object name of ours, so the pages inside the tabs keep the theme's look.
inline QString sheet(const Look &l)
{
    QString s = QStringLiteral(
        "QPushButton[shell=\"main\"] { background: %1; color: white; border: 0; border-radius: 6px; padding: 0 18px; min-height: 36px; font-weight: 500; }"
        "QPushButton[shell=\"main\"]:hover, QPushButton[shell=\"main\"]:focus { background: %2; }"
        "QPushButton[shell=\"main\"]:disabled { background: %3; color: %4; }"
        "QPushButton[shell=\"plain\"], QToolButton[shell=\"plain\"] { background: transparent; color: %5; border: 1px solid %6; border-radius: 6px; padding: 0 14px; min-height: 34px; }"
        "QPushButton[shell=\"plain\"]:hover, QToolButton[shell=\"plain\"]:hover, QPushButton[shell=\"plain\"]:focus, QToolButton[shell=\"plain\"]:focus { border-color: %7; }"
        "QPushButton[shell=\"plain\"]:disabled { color: %4; border-color: %3; }"
        "QToolButton[shell=\"plain\"]::menu-indicator { image: none; }"
        "QPushButton[shell=\"small\"] { background: transparent; color: %8; border: 1px solid %3; border-radius: 6px; padding: 0 10px; min-height: 26px; }"
        "QPushButton[shell=\"small\"]:hover, QPushButton[shell=\"small\"]:focus { border-color: %7; }"
        "QPushButton[shell=\"link\"] { background: transparent; color: %8; border: 0; padding: 6px 0 0 0; text-align: left; font-weight: 500; }"
        "QPushButton[shell=\"link\"]:hover, QPushButton[shell=\"link\"]:focus { text-decoration: underline; }"
        "QPushButton[shell=\"notelink\"] { background: transparent; color: %9; border: 0; padding: 6px 0; font-weight: 500; }"
        "QPushButton[shell=\"notelink\"]:hover, QPushButton[shell=\"notelink\"]:focus { text-decoration: underline; }")
        .arg(l.accent.name(), l.accentOver.name(), l.line.name(), l.softer.name(), l.text.name(), blend(l.line, l.text, 0.25).name(), l.mark.name(), l.link.name(), l.noteTitle.name());
    s += QStringLiteral(
        "QLineEdit[shell=\"find\"] { background: %1; color: %2; border: 1px solid %3; border-radius: 6px; padding: 0 8px; min-height: 32px; }"
        "QLineEdit[shell=\"find\"]:focus { border-color: %4; }"
        "QFrame#shellCard { background: %5; border: 1px solid %3; border-radius: 8px; }"
        "QFrame#shellNote { background: %6; border: 1px solid %7; border-radius: 8px; }")
        .arg(l.window.name(), l.text.name(), l.line.name(), l.mark.name(), l.card.name(), l.noteBack.name(), l.noteLine.name());
    // the same note in red: the kernel panicked (overview.h); its links and buttons in red too
    s += QStringLiteral(
        "QFrame#shellBad { background: %1; border: 1px solid %2; border-radius: 8px; }"
        "QFrame#shellBad QPushButton[shell=\"notelink\"] { color: %3; }"
        "QPushButton[shell=\"bad\"] { background: transparent; color: %4; border: 1px solid %2; border-radius: 6px; padding: 0 11px; min-height: 28px; }"
        "QPushButton[shell=\"bad\"]:hover, QPushButton[shell=\"bad\"]:focus { border-color: %3; }")
        .arg(l.badBack.name(), l.badLine.name(), l.badText.name(), l.text.name());
    return s;
}

// A label of one line that is cut with "…" where it does not fit; the whole text is its tip then
class OneLine : public QWidget
{
public:
    explicit OneLine(const QString &text = QString()) : words(text) { setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Fixed); }
    void setText(const QString &t)
    {
        if (t == words)
            return;
        words = t;
        updateGeometry();
        update();
    }
    QString text() const { return words; }
    void setColor(const QColor &c) { color = c; update(); }
    QColor colour() const { return color; }     // (invalid: the palette's text)
    void setFixed(bool on) { fixed = on; }      // (the text's own tip is kept: the caller sets one)
    void setElide(Qt::TextElideMode m) { elide = m; update(); }     // (a path is cut in its middle: both ends say something)
    QSize sizeHint() const override { return QSize(fontMetrics().horizontalAdvance(words) + 2, fontMetrics().height() + 2); }
    QSize minimumSizeHint() const override { return QSize(20, fontMetrics().height() + 2); }

protected:
    void paintEvent(QPaintEvent *) override
    {
        QPainter p(this);
        p.setPen(color.isValid() ? color : palette().color(QPalette::WindowText));
        const QString shown = fontMetrics().elidedText(words, elide, width());
        p.drawText(rect(), Qt::AlignLeft | Qt::AlignVCenter, shown);
        if (!fixed)
            setToolTip(shown == words ? QString() : words);
    }

private:
    QString words;
    QColor color;
    Qt::TextElideMode elide = Qt::ElideRight;
    bool fixed = false;
};


// What a machine is doing, in the words the list, the header and the Overview all use
struct State {
    enum Kind { Off, Wait, On, Trouble } kind = Off;      // Trouble: its kernel panicked
    QString pill;           // "Running"
    QString words;          // the list row's: "running"
    QString now, more;      // the Overview's Now card
    bool on = false;        // its QEMU runs (whatever the guest does)
    bool paused = false;
    bool suspended = false; // its state is saved and its QEMU ended: Start resumes it (suspend.rs)
};

inline QString whenShort(double unixSeconds)
{
    return unixSeconds > 0 ? QLocale().toString(QDateTime::fromSecsSinceEpoch(qint64(unixSeconds)), QLocale::ShortFormat) : QString();
}

// "8.0 GB", "512 MB", "197 kB"
inline QString human(double bytes)
{
    return bytes >= 1e9 ? QStringLiteral("%1 GB").arg(bytes / 1e9, 0, 'f', 1)
           : bytes >= 1e6 ? QStringLiteral("%1 MB").arg(bytes / 1e6, 0, 'f', 0) : QStringLiteral("%1 kB").arg(bytes / 1e3, 0, 'f', 0);
}

// "desktop" -> "Desktop": what the machine's disk starts into, as the list says it (empty: not known)
inline QString kindName(const QString &kind)
{
    return kind == "desktop" ? QObject::tr("Desktop") : kind == "headless" ? QObject::tr("Headless") : kind;
}

// state: the library's word for it - off, suspended, running, paused, panicked, suspending, resuming, or else QEMU's own (anthem_machines_json,
// anthem_status_json); status: anthem_status_json's answer where it was read (empty: not yet);
// starting: its Start was just pressed and its QEMU does not answer yet
inline State describe(const QString &state, const QJsonObject &status, bool starting)
{
    State st;
    const QJsonObject run = status["run"].toObject();
    if (state == "suspended" && !starting) {
        // no QEMU, no memory taken: its whole state is in a file of its folder
        const QJsonObject saved = status["suspended"].toObject();
        st.suspended = true;
        st.pill = QObject::tr("Suspended");
        st.words = QObject::tr("suspended");
        st.now = QObject::tr("Suspended");
        const QString at = whenShort(saved["at"].toDouble());
        st.more = at.isEmpty() ? QObject::tr("Resume brings it back where it was")
                               : QObject::tr("Saved %1 (%2): Resume brings it back where it was").arg(at, human(saved["bytes"].toDouble()));
        return st;
    }
    if (state == "suspended" || state == "resuming") {
        st.kind = State::Wait;
        st.on = state == "resuming";
        st.pill = QObject::tr("Resuming");
        st.words = QObject::tr("resuming");
        st.now = QObject::tr("Resuming");
        st.more = QObject::tr("Its saved state is read back");
        return st;
    }
    if (state == "suspending") {
        st.kind = State::Wait;
        st.on = true;
        st.pill = QObject::tr("Suspending");
        st.words = QObject::tr("suspending");
        st.now = QObject::tr("Suspending");
        st.more = QObject::tr("Its state is saved to its folder; then its QEMU ends");
        return st;
    }
    if (state.isEmpty() || state == "off") {
        if (starting) {
            st.kind = State::Wait;
            st.pill = QObject::tr("Starting");
            st.words = QObject::tr("starting");
            st.now = QObject::tr("Starting");
            st.more = QObject::tr("Waiting for its QEMU to answer");
        } else {
            st.pill = QObject::tr("Off");
            st.words = QObject::tr("off");
            st.now = QObject::tr("Switched off");
            const QString last = whenShort(status["started"].toDouble());
            st.more = status.isEmpty() ? QString() : last.isEmpty() ? QObject::tr("Not started yet") : QObject::tr("Last started %1").arg(last);
        }
        return st;
    }
    st.on = true;
    const QString since = whenShort(run["started"].toDouble(status["started"].toDouble()));
    st.more = since.isEmpty() ? QString() : QObject::tr("Started %1").arg(since);
    const bool panic = run["panic"].isObject();
    if (state == "panicked") {
        st.kind = State::Trouble;
        st.pill = QObject::tr("Kernel panic");
        st.words = QObject::tr("kernel panic");
        st.now = QObject::tr("The kernel panicked");
    } else if (state == "paused") {
        st.kind = State::Wait;
        st.paused = true;
        st.pill = QObject::tr("Paused");
        st.words = QObject::tr("paused");
        st.now = QObject::tr("Paused");
    } else if (state == "running") {
        // (a panic the guest went on after - on_panic=none, the kernel's own debugger - is still said)
        st.kind = panic ? State::Trouble : State::On;
        st.pill = panic ? QObject::tr("Running · kernel panic") : QObject::tr("Running");
        st.words = panic ? QObject::tr("kernel panic") : QObject::tr("running");
        st.now = QObject::tr("Running");
    } else {
        // QEMU's own word for a state the library has no name for
        st.kind = State::Wait;
        st.pill = st.words = st.now = state;
    }
    return st;
}

// the pill's colours for a kind of state
inline QColor pillBack(const Look &l, State::Kind k)
{
    return k == State::On ? l.okBack : k == State::Wait ? l.waitBack : k == State::Trouble ? l.badBack : l.offBack;
}
inline QColor pillText(const Look &l, State::Kind k)
{
    return k == State::On ? l.okText : k == State::Wait ? l.waitText : k == State::Trouble ? l.badText : l.offText;
}

// ---------------------------------------------------------------------------------------------
// The list

// (StateRole: the library's word for its state; KindRole: a State::Kind, for the mark's colour)
enum Role { IdRole = Qt::UserRole, StateRole, NameRole, WhatRole, WordsRole, KindRole };

class RowPainter : public QStyledItemDelegate
{
public:
    using QStyledItemDelegate::QStyledItemDelegate;
    QSize sizeHint(const QStyleOptionViewItem &o, const QModelIndex &) const override
    {
        return QSize(100, qMax(48, 2 * o.fontMetrics.height() + 16));
    }
    void paint(QPainter *p, const QStyleOptionViewItem &o, const QModelIndex &i) const override
    {
        const Look l = look();
        p->save();
        p->setRenderHint(QPainter::Antialiasing);
        QFont small = o.font;
        small.setPixelSize(l.small());
        const QRectF r = QRectF(o.rect).adjusted(0, 1, -4, -1);
        const bool picked = o.state & QStyle::State_Selected;
        if (picked || (o.state & QStyle::State_MouseOver)) {
            p->setPen(Qt::NoPen);
            p->setBrush(picked ? l.picked : l.over);
            p->drawRoundedRect(r, 6, 6);
        }
        if (picked && (o.state & QStyle::State_HasFocus)) {      // (the keyboard is here)
            p->setPen(QPen(l.mark, 1));
            p->setBrush(Qt::NoBrush);
            p->drawRoundedRect(r.adjusted(0.5, 0.5, -0.5, -0.5), 6, 6);
        }
        const int kind = i.data(KindRole).toInt();
        p->setPen(Qt::NoPen);
        p->setBrush(kind == State::On ? l.dotOn : kind == State::Wait ? l.dotWait : kind == State::Trouble ? l.dotBad : l.dotOff);
        p->drawEllipse(QPointF(r.left() + 13, r.center().y()), 5, 5);
        const int x = int(r.left()) + 28, w = int(r.width()) - 36;
        const int h1 = o.fontMetrics.height(), h2 = QFontMetrics(small).height();
        const int top = int(r.top() + (r.height() - h1 - h2 - 2) / 2);
        QFont name = o.font;
        name.setWeight(QFont::Medium);
        p->setFont(name);
        p->setPen(l.text);
        p->drawText(QRect(x, top, w, h1), Qt::AlignLeft | Qt::AlignVCenter, QFontMetrics(name).elidedText(i.data(NameRole).toString(), Qt::ElideRight, w));
        p->setFont(small);
        p->setPen(kind == State::Trouble ? l.badText : l.softer);      // (a kernel panic: the row's words in red)
        const QString what = i.data(WhatRole).toString(), words = i.data(WordsRole).toString();
        const QString second = what.isEmpty() ? words : words.isEmpty() ? what : what + QStringLiteral(" · ") + words;
        p->drawText(QRect(x, top + h1 + 2, w, h2), Qt::AlignLeft | Qt::AlignVCenter, QFontMetrics(small).elidedText(second, Qt::ElideRight, w));
        p->restore();
    }
};

// The left side: the field, New, and the machines by name
class MachineSide : public QWidget
{
public:
    QLineEdit *filter;
    QListWidget *list;
    QVBoxLayout *foot;      // under the list: what the launcher has to say whatever machine is marked (set-up running)

    explicit MachineSide(QAction *newAct)
    {
        const Look l = look();
        setAutoFillBackground(true);
        QPalette pal = palette();
        pal.setColor(QPalette::Window, l.side);
        setPalette(pal);
        setStyleSheet(sheet(l));
        auto *v = new QVBoxLayout(this);
        v->setContentsMargins(12, 14, 12, 8);
        v->setSpacing(12);
        auto *top = new QHBoxLayout;
        top->setSpacing(8);
        filter = new QLineEdit;
        filter->setProperty("shell", "find");
        filter->setPlaceholderText(tr("Find a machine"));
        filter->setAccessibleName(tr("Find a machine"));
        filter->setClearButtonEnabled(true);
        top->addWidget(filter, 1);
        auto *add = new QPushButton(tr("New"));
        add->setProperty("shell", "main");
        add->setToolTip(newAct->toolTip());
        add->setCursor(Qt::PointingHandCursor);
        connect(add, &QPushButton::clicked, newAct, &QAction::trigger);
        top->addWidget(add);
        v->addLayout(top);
        list = new QListWidget;
        list->setFrameShape(QFrame::NoFrame);
        list->setItemDelegate(new RowPainter(list));
        list->setMouseTracking(true);
        list->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        list->setVerticalScrollMode(QAbstractItemView::ScrollPerPixel);
        list->setAccessibleName(tr("Machines"));
        QPalette lp = list->palette();
        lp.setColor(QPalette::Base, l.side);
        list->setPalette(lp);
        list->viewport()->setAutoFillBackground(false);
        list->setMinimumWidth(190);
        // (a slim bar of its own: the theme's draws a ruled strip beside a list without a frame)
        list->verticalScrollBar()->setStyleSheet(QStringLiteral(
            "QScrollBar:vertical { background: transparent; width: 8px; margin: 0; border: 0; }"
            "QScrollBar::handle:vertical { background: %1; border-radius: 4px; min-height: 28px; }"
            "QScrollBar::handle:vertical:hover { background: %2; }"
            "QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }"
            "QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical { background: transparent; }")
            .arg(blend(l.side, l.text, 0.22).name(), blend(l.side, l.text, 0.38).name()));
        v->addWidget(list, 1);
        foot = new QVBoxLayout;
        v->addLayout(foot);
        none = new QLabel;
        none->setWordWrap(true);
        none->setContentsMargins(8, 0, 8, 0);
        QPalette np = none->palette();
        np.setColor(QPalette::WindowText, l.softer);
        none->setPalette(np);
        none->hide();
        v->insertWidget(1, none);
        connect(filter, &QLineEdit::textChanged, this, [this] { applyFilter(); });
        // Down from the field goes into the list
        filter->installEventFilter(this);
    }

    // The machines as the library lists them, by name. Rows are made again only when their order
    // changed; the marked machine stays marked (`keep`). Signals are not sent: the caller reads
    // currentId() afterwards. Returns how many run.
    int setMachines(const QJsonArray &ms, const QString &startingId, const QString &keep)
    {
        QList<QJsonObject> all;
        for (const auto &v : ms)
            all << v.toObject();
        std::stable_sort(all.begin(), all.end(), [](const QJsonObject &a, const QJsonObject &b) {
            return QString::localeAwareCompare(a["name"].toString().toLower(), b["name"].toString().toLower()) < 0;
        });
        QStringList order;
        for (const QJsonObject &m : std::as_const(all))
            order << m["id"].toString();
        QSignalBlocker block(list);
        const int at = list->verticalScrollBar()->value();
        const bool same = order == shown;
        if (!same) {
            list->clear();
            shown = order;
            for (int k = 0; k < order.size(); k++)
                new QListWidgetItem(list);
        }
        int row = -1, running = 0;
        for (int i = 0; i < all.size(); i++) {
            const QJsonObject &m = all[i];
            QListWidgetItem *it = list->item(i);
            const QString id = m["id"].toString(), state = m["state"].toString();
            // (what was said of the marked one from its status - a panic the guest went on after - holds while its state is the same)
            const bool told = said.contains(id) && said[id].first == state && id != startingId;
            if (!told)
                said.remove(id);
            const State st = told ? said[id].second : describe(state, QJsonObject(), id == startingId);
            running += st.on;
            set(it, IdRole, id);
            set(it, StateRole, state);
            set(it, NameRole, m["name"].toString());
            // (which macOS is on its disk, short: "27.3 beta"; whole in the tip)
            const QJsonObject mac = m["macos"].toObject();
            QStringList what{kindName(m["kind"].toString()), mac["name"].toString().replace(QLatin1String("macOS "), QString())};
            what.removeAll(QString());
            set(it, WhatRole, what.join(QStringLiteral(" · ")));
            set(it, KindRole, int(st.kind));
            set(it, WordsRole, st.words);
            it->setData(Qt::AccessibleTextRole, QStringLiteral("%1, %2, %3").arg(m["name"].toString(), what.join(QStringLiteral(", ")), st.words));
            it->setToolTip(mac["label"].toString().isEmpty() ? m["name"].toString() : m["name"].toString() + '\n' + mac["label"].toString());
            if (id == keep)
                row = i;
        }
        list->setCurrentRow(row >= 0 ? row : all.isEmpty() ? -1 : 0);
        if (!same)
            list->verticalScrollBar()->setValue(at);
        block.unblock();
        applyFilter();
        return running;
    }

    QString currentId() const { return list->currentItem() ? list->currentItem()->data(IdRole).toString() : QString(); }

    // What is known of one machine beyond the list's word for it (the marked one's, from its status)
    void say(const QString &id, const QString &state, const State &st)
    {
        said.insert(id, {state, st});
        for (int i = 0; i < list->count(); i++)
            if (list->item(i)->data(IdRole).toString() == id && list->item(i)->data(StateRole).toString() == state) {
                set(list->item(i), KindRole, int(st.kind));
                set(list->item(i), WordsRole, st.words);
            }
    }

    // Only the machines whose name or kind has the field's text
    void applyFilter()
    {
        const QString want = filter->text().trimmed();
        int seen = 0;
        for (int i = 0; i < list->count(); i++) {
            QListWidgetItem *it = list->item(i);
            const bool hide = !want.isEmpty() && !(it->data(NameRole).toString() + ' ' + it->data(WhatRole).toString()).contains(want, Qt::CaseInsensitive);
            it->setHidden(hide);
            seen += !hide;
        }
        none->setText(list->count() ? tr("No machine matches.") : tr("No machines yet."));
        none->setVisible(!seen);
    }

protected:
    bool eventFilter(QObject *o, QEvent *e) override
    {
        if (o == filter && e->type() == QEvent::KeyPress && static_cast<QKeyEvent *>(e)->key() == Qt::Key_Down) {
            list->setFocus();
            return true;
        }
        return QWidget::eventFilter(o, e);
    }

private:
    static void set(QListWidgetItem *it, int role, const QVariant &v)
    {
        if (it->data(role) != v)
            it->setData(role, v);
    }
    QLabel *none;
    QStringList shown;                              // the rows as they are: the machines' ids
    QHash<QString, QPair<QString, State>> said;     // say()'s, for the rows made again
};

// ---------------------------------------------------------------------------------------------
// The marked machine's header

class MachineHeader : public QWidget
{
public:
    QMenu *menu;        // behind "···": the caller fills it

    // start: switches it on; pause: holds the guest still or lets it go on (the action's own text says
    // which); stop: pulls the plug; open: its own window
    MachineHeader(QAction *start, QAction *pause, QAction *stop, QAction *open) : startAct(start), pauseAct(pause), stopAct(stop), openAct(open)
    {
        const Look l = look();
        setStyleSheet(sheet(l));
        auto *h = new QHBoxLayout(this);
        h->setContentsMargins(28, 18, 28, 10);
        h->setSpacing(8);
        auto *v = new QVBoxLayout;
        v->setSpacing(6);
        name = new OneLine;
        QFont f = font();
        f.setPixelSize(qRound(l.base * 1.7));
        f.setWeight(QFont::DemiBold);
        name->setFont(f);
        v->addWidget(name);
        auto *row = new QHBoxLayout;
        row->setSpacing(10);
        pill = new QLabel;
        pill->setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Fixed);
        row->addWidget(pill);
        sub = new OneLine;
        sub->setColor(l.softer);
        row->addWidget(sub, 1);
        v->addLayout(row);
        h->addLayout(v, 1);
        h->addSpacing(8);
        // off: Start, Open window; on: Open window, Pause or Resume, Stop
        startB = button(startAct, "main");
        h->addWidget(startB, 0, Qt::AlignVCenter);
        openMain = button(openAct, "main");
        h->addWidget(openMain, 0, Qt::AlignVCenter);
        openPlain = button(openAct, "plain");
        h->addWidget(openPlain, 0, Qt::AlignVCenter);
        pauseB = button(pauseAct, "plain");
        h->addWidget(pauseB, 0, Qt::AlignVCenter);
        stopB = button(stopAct, "plain");
        h->addWidget(stopB, 0, Qt::AlignVCenter);
        auto *more = new QToolButton;
        more->setProperty("shell", "plain");
        more->setText(QStringLiteral("···"));
        more->setAccessibleName(tr("More actions"));
        more->setToolTip(tr("More actions"));
        more->setPopupMode(QToolButton::InstantPopup);
        menu = new QMenu(more);
        more->setMenu(menu);
        h->addWidget(more, 0, Qt::AlignVCenter);
        for (QAction *a : {startAct, pauseAct, stopAct, openAct})
            connect(a, &QAction::changed, this, [this] { follow(); });
        follow();
    }

    // what: "Desktop · 4 processors · 6G"; whole: its tip
    void show(const QString &title, const State &st, const QString &what, const QString &whole)
    {
        const Look l = look();
        name->setText(title);
        const QColor back = pillBack(l, st.kind), text = pillText(l, st.kind);
        const QString css = QStringLiteral("background: %1; color: %2; border-radius: 10px; padding: 3px 10px; font-size: %3px; font-weight: 600;").arg(back.name(), text.name()).arg(l.small());
        if (css != pill->styleSheet())
            pill->setStyleSheet(css);
        pill->setText(st.pill);
        pill->setVisible(!st.pill.isEmpty());
        sub->setText(what);
        sub->setFixed(true);
        sub->setToolTip(whole);
        on = st.on;
        follow();
    }

private:
    // a button of the frame's own look that does what the action does, and says what it says
    QPushButton *button(QAction *a, const char *look)
    {
        auto *b = new QPushButton;
        b->setProperty("shell", look);
        if (!qstrcmp(look, "main"))
            b->setCursor(Qt::PointingHandCursor);
        connect(b, &QPushButton::clicked, a, &QAction::trigger);
        return b;
    }
    void follow()
    {
        for (auto [b, a] : {std::pair<QPushButton *, QAction *>{startB, startAct}, {openMain, openAct}, {openPlain, openAct}, {pauseB, pauseAct}, {stopB, stopAct}}) {
            b->setText(QString(a->text()).remove('&'));
            b->setToolTip(a->toolTip());
            b->setEnabled(a->isEnabled());
        }
        startB->setVisible(!on);
        openPlain->setVisible(!on);
        openMain->setVisible(on);
        pauseB->setVisible(on);
        stopB->setVisible(on);
    }
    QAction *startAct, *pauseAct, *stopAct, *openAct;
    OneLine *name, *sub;
    QLabel *pill;
    QPushButton *startB, *openMain, *openPlain, *pauseB, *stopB;
    bool on = false;
};

// The tab row under the header: words with a line under the one in front
// (bars: the selector of the tab bars meant, e.g. "#shellTabs > QTabBar")
inline QString tabSheet(const Look &l, const QString &bars)
{
    return QStringLiteral(
        "%1::tab { background: transparent; color: %2; border: 0; border-bottom: 2px solid transparent; padding: 8px 14px; margin: 0; }"
        "%1::tab:hover { color: %3; }"
        "%1::tab:selected { color: %3; border-bottom: 2px solid %4; }"
        "%1::tab:focus { color: %3; border-bottom: 2px solid %5; }"
        "%1::tab:selected:focus { border-bottom: 2px solid %4; }")
        .arg(bars, l.soft.name(), l.text.name(), l.mark.name(), l.line.name());
}

inline void styleTabs(QTabWidget *tabs)
{
    const Look l = look();
    tabs->setObjectName(QStringLiteral("shellTabs"));
    tabs->setDocumentMode(true);
    tabs->setStyleSheet(QStringLiteral("#shellTabs::tab-bar { left: 20px; } #shellTabs::pane { border: 0; border-top: 1px solid %1; }").arg(l.line.name())
                        + tabSheet(l, QStringLiteral("#shellTabs > QTabBar")));
}

// A page of plain widgets as a tab: inside the frame's margins; with `scroll`, a page too high
// for the window scrolls rather than make the window higher than the screen
inline QWidget *framed(QWidget *page, bool scroll = false)
{
    auto *box = new QWidget;
    auto *l = new QVBoxLayout(box);
    l->setContentsMargins(22, 12, 22, 12);
    if (scroll) {
        auto *area = new QScrollArea;
        area->setWidgetResizable(true);
        area->setFrameShape(QFrame::NoFrame);
        area->setWidget(page);
        l->addWidget(area);
    } else {
        l->addWidget(page);
    }
    box->setProperty("shellInner", QVariant::fromValue<QWidget *>(page));
    return box;
}

// the page framed() was given (or the tab itself)
inline QWidget *inner(QWidget *tab)
{
    QWidget *page = tab ? tab->property("shellInner").value<QWidget *>() : nullptr;
    return page ? page : tab;
}

} // namespace shell
