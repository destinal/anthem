// The window's own widgets: the helpers every page uses (an answer of the library taken, work done on
// a worker thread), a list's columns, and the machine's screen with the pointer and the keyboard given
// to the guest.
//
// From scribbler's widgets.h (same author, GPL-2.0-or-later); the screen's pointer buttons, wheel and
// keyboard are new here.
#pragma once
#include <QtWidgets>
#include <QtConcurrent>
#include <QtMath>
#include <cmath>
#include <functional>
#include "anthem.h"
#include "env.h"

inline QJsonObject take(char *s)
{
    QJsonObject o = QJsonDocument::fromJson(QByteArray(s)).object();
    anthem_string_free(s);
    return o;
}

// Runs work on a worker thread and hands its answer to done on the thread of ctx; nothing
// happens if ctx is gone by then.
template <class Work>
void async(QObject *ctx, Work work, std::function<void(const QJsonObject &)> done)
{
    auto *w = new QFutureWatcher<QJsonObject>(ctx);
    QObject::connect(w, &QFutureWatcher<QJsonObject>::finished, ctx, [w, done] {
        done(w->result());
        w->deleteLater();
    });
    w->setFuture(QtConcurrent::run(work));
}

inline QIcon themed(const char *name, QStyle::StandardPixmap fallback)
{
    return QIcon::fromTheme(QString::fromLatin1(name), qApp->style()->standardIcon(fallback));
}

// A list's columns as a person wants them: every divider can be dragged, a double click on one
// fits its column to what is in it, one column (`fill`, the describing one) takes the width
// that is left, the others are as wide as their contents until they are dragged, and what was
// dragged is remembered under `key` for the next window. A list too narrow for all of it
// scrolls sideways rather than squeeze the filling column under `least`. Call fit() after the
// rows changed.
class Columns : public QObject
{
public:
    Columns(QTreeWidget *tree, int fill, const QString &key, int least = 180)
        : QObject(tree), tree(tree), fill(fill), key("columns/" + key), least(least)
    {
        auto *h = tree->header();
        h->setStretchLastSection(false);
        h->setSectionResizeMode(QHeaderView::Interactive);
        h->setSectionsMovable(false);
        tree->setTextElideMode(Qt::ElideMiddle);
        const QStringList saved = QSettings().value(this->key).toStringList();
        for (int c = 0; c < tree->columnCount(); c++) {
            chosen << (c < saved.size() && c != fill ? saved[c].toInt() : 0);
            grown << 0;
        }
        connect(h, &QHeaderView::sectionResized, this, [this](int c, int was, int now) { dragged(c, was, now); });
        // (the view's own answer to the double click has fitted the column already: it is no longer one dragged)
        connect(h, &QHeaderView::sectionHandleDoubleClicked, this, [this](int c) {
            if (c >= 0 && c < chosen.size()) {
                chosen[c] = 0;
                grown[c] = 0;
                remember();
                fit();
            }
        });
        tree->viewport()->installEventFilter(this);
    }

    // The columns nobody dragged, as wide as their contents (while `growing`, never narrower
    // than a moment ago: a state that changes as work goes on would make the dividers dance);
    // the filling column, what is left.
    void fit(bool growing = false)
    {
        const int room = tree->viewport()->width();
        QList<int> widths;
        int all = least;
        for (int c = 0; c < chosen.size(); c++) {
            int w = c == fill ? 0 : chosen[c];
            if (c != fill && w <= 0) {
                // (a column's contents may be long: not more than half of the list)
                w = qMin(qMax(static_cast<QAbstractItemView *>(tree)->sizeHintForColumn(c), tree->header()->sectionSizeHint(c)) + 6, qMax(120, room / 2));
                grown[c] = w = growing ? qMax(w, grown[c]) : w;
            }
            widths << w;
            all += w;
        }
        // more than the list is wide: the widest of the columns nobody dragged give way, down
        // to a width that still says something, before the list has to scroll sideways
        while (all > room) {
            int widest = -1;
            for (int c = 0; c < widths.size(); c++)
                if (c != fill && chosen[c] <= 0 && widths[c] > 90 && (widest < 0 || widths[c] > widths[widest]))
                    widest = c;
            if (widest < 0)
                break;
            const int less = qMin(all - room, qMin(widths[widest] - 90, 24));
            widths[widest] -= less;
            all -= less;
        }
        own = true;
        for (int c = 0; c < widths.size(); c++)
            if (c != fill)
                tree->header()->resizeSection(c, widths[c]);
        own = false;
        rest();
    }

    bool eventFilter(QObject *o, QEvent *e) override
    {
        if (e->type() == QEvent::Resize)
            QTimer::singleShot(0, this, [this] { rest(); });
        return QObject::eventFilter(o, e);
    }

private:
    void rest()
    {
        int others = 0;
        for (int c = 0; c < chosen.size(); c++)
            if (c != fill)
                others += tree->header()->sectionSize(c);
        own = true;
        tree->header()->resizeSection(fill, qMax(least, tree->viewport()->width() - others));
        own = false;
    }

    void dragged(int c, int was, int now)
    {
        if (own || c < 0 || c >= chosen.size())
            return;
        if (c == fill) {
            // the filling column's own divider: the column after it gives or takes
            const int next = c + 1;
            if (next < chosen.size()) {
                chosen[next] = qMax(40, tree->header()->sectionSize(next) - (now - was));
                own = true;
                tree->header()->resizeSection(next, chosen[next]);
                own = false;
            }
        } else {
            chosen[c] = qMax(30, now);
        }
        remember();
        rest();
    }

    void remember()
    {
        QStringList l;
        for (int w : chosen)
            l << QString::number(w);
        QSettings().setValue(key, l);
    }

    QTreeWidget *tree;
    int fill;
    QString key;
    int least;
    QList<int> chosen, grown;      // widths chosen by dragging (0: as the contents), and the widest fitted
    bool own = false;
};

// A cell of a list that can show work going on: BusyRole on the item's column is -1 for work
// without a measure (a block that moves), 0 to 100 for a share done (a bar), unset for none.
// The list is to be repainted while anything is busy (Busy::watch does that).
class Busy : public QStyledItemDelegate
{
public:
    enum { Role = Qt::UserRole + 40, Width = 64 };
    using QStyledItemDelegate::QStyledItemDelegate;

    // On these columns of a list; the list is repainted ten times a second while a cell is busy.
    static void watch(QTreeWidget *tree, std::initializer_list<int> columns)
    {
        auto *d = new Busy(tree);
        for (int c : columns)
            tree->setItemDelegateForColumn(c, d);
        auto *t = new QTimer(tree);
        connect(t, &QTimer::timeout, tree, [tree, columns = QList<int>(columns)] {
            for (QTreeWidgetItemIterator it(tree); *it; ++it)
                for (int c : columns)
                    if ((*it)->data(c, Role).isValid()) {
                        tree->viewport()->update();
                        return;
                    }
        });
        t->start(100);
    }

    static void set(QTreeWidgetItem *it, int column, bool busy, int percent = -1)
    {
        const QVariant v = busy ? QVariant(qBound(-1, percent, 100)) : QVariant();
        if (it->data(column, Role) != v)
            it->setData(column, Role, v);
    }

    QSize sizeHint(const QStyleOptionViewItem &o, const QModelIndex &i) const override
    {
        QSize s = QStyledItemDelegate::sizeHint(o, i);
        if (i.data(Role).isValid())
            s.rwidth() += Width + 10;
        return s;
    }

    void paint(QPainter *p, const QStyleOptionViewItem &option, const QModelIndex &i) const override
    {
        const QVariant v = i.data(Role);
        if (!v.isValid()) {
            // (what is said of a thing is cut at its end, not in its middle as a path is)
            QStyleOptionViewItem plain = option;
            plain.textElideMode = Qt::ElideRight;
            QStyledItemDelegate::paint(p, plain, i);
            return;
        }
        QStyleOptionViewItem o = option;
        initStyleOption(&o, i);
        const QWidget *w = option.widget;
        QStyle *style = w ? w->style() : QApplication::style();
        // the row's own background under all of the cell, the text in what the bar leaves
        QStyleOptionViewItem back = o;
        back.text.clear();
        back.icon = QIcon();
        style->drawControl(QStyle::CE_ItemViewItem, &back, p, w);
        QStyleOptionViewItem words = option;
        words.rect.setRight(option.rect.right() - Width - 10);
        words.textElideMode = Qt::ElideRight;
        words.state &= ~QStyle::State_HasFocus;
        QStyledItemDelegate::paint(p, words, i);
        const QRectF track(option.rect.right() - Width - 4, option.rect.center().y() - 3, Width, 7);
        const bool marked = option.state & QStyle::State_Selected;
        QColor ink = o.palette.color(marked ? QPalette::HighlightedText : QPalette::Highlight);
        QColor bed = o.palette.color(marked ? QPalette::HighlightedText : QPalette::Text);
        bed.setAlphaF(0.22);
        p->save();
        p->setRenderHint(QPainter::Antialiasing);
        p->setPen(Qt::NoPen);
        p->setBrush(bed);
        p->drawRoundedRect(track, 3.5, 3.5);
        p->setBrush(ink);
        const int percent = v.toInt();
        if (percent >= 0) {
            if (percent > 0)
                p->drawRoundedRect(QRectF(track.left(), track.top(), qMax(7.0, track.width() * percent / 100.0), track.height()), 3.5, 3.5);
        } else {
            // a block that goes to and fro, once in a second and a half
            const double phase = (QDateTime::currentMSecsSinceEpoch() % 1500) / 750.0;      // 0 .. 2
            const double at = phase < 1 ? phase : 2 - phase, block = track.width() * 0.3;
            p->drawRoundedRect(QRectF(track.left() + (track.width() - block) * at, track.top(), block, track.height()), 3.5, 3.5);
        }
        p->restore();
    }
};

// The machine's screen, live. The pointer over it is the guest's pointer (its buttons and its wheel
// too), and while it has the keyboard's focus - after a click on it - every key goes to the guest:
// Tab, Escape and the shortcuts the window would otherwise take as well. Ctrl+Alt+G gives the
// keyboard back. Keys are sent as the keys they are (the number Linux has for the key), so the
// guest's own keyboard layout decides what they type; the Super key is the guest's Command key.
// Whatever is held when the focus goes - keys, buttons - is let go in the guest.
class ScreenView : public QWidget
{
public:
    // display: 0 the machine's first, 1 its second ... (the place in its status's run.displays)
    explicit ScreenView(const QString &id, int display = 0, QWidget *parent = nullptr) : QWidget(parent)
    {
        screen = anthem_screen_open(id.toUtf8().constData(), display);
        setMinimumSize(160, 120);
        setFocusPolicy(Qt::ClickFocus);     // (not by Tab, nor at the window's start: it keeps the keys it gets)
        setMouseTracking(true);
        setAttribute(Qt::WA_InputMethodEnabled, false);
        trace = envSet("INPUT_TRACE");      // (ANTHEM_INPUT_TRACE: what is sent to the guest, said on standard error)
        auto *t = new QTimer(this);
        connect(t, &QTimer::timeout, this, [this] { refresh(); });
        t->start(33);
    }
    ~ScreenView() override
    {
        letGo();
        anthem_screen_close(screen);
    }

    static QString wayOut() { return QStringLiteral("Ctrl+Alt+G"); }

    // Whether the desktop's own shortcuts (Super, Alt+Tab ...) go to the guest too while the screen has
    // the keyboard: asked of the window system, which may say no (Preferences)
    static bool takesDesktopKeys() { return QSettings().value("preferences/desktop-keys-to-guest", true).toBool(); }
    static void setTakesDesktopKeys(bool on) { QSettings().setValue("preferences/desktop-keys-to-guest", on); }

    // 0: as large as the widget allows, the picture's shape kept; else screen pixels times this
    void setZoom(double z)
    {
        zoom = z;
        setMinimumSize(z > 0 && !img.isNull() ? img.size() * z : QSize(160, 120));
        updateGeometry();
        update();
    }
    double zoomNow() const { return zoom; }
    // What to say in the picture's place while there is none (the machine is off, or its display does not answer yet)
    void setNote(const QString &text)
    {
        if (text != note) {
            note = text;
            update();
        }
    }
    // A laptop's lid: closed, the picture is in the dark (it is still the machine's, and takes the pointer and keys)
    void setShut(bool on)
    {
        if (on != shut) {
            shut = on;
            update();
        }
    }
    // the point of the widget at x, y from 0 to 1 across the picture (the selftest's hand)
    QPointF pictureAt(double x, double y) const
    {
        const QRectF r = target();
        return r.topLeft() + QPointF(x * r.width(), y * r.height());
    }
    bool connected() const { return anthem_screen_connected(screen); }
    bool live() const { return !img.isNull(); }
    QImage image() const { return img.copy(); }
    QSize screenSize() const { return img.isNull() ? fallback : img.size(); }
    // the keys go to the guest now
    bool hasKeyboard() const { return hasFocus(); }
    void takeKeyboard() { setFocus(Qt::OtherFocusReason); }
    void giveKeyboardBack()
    {
        if (hasFocus())
            clearFocus();
    }
    std::function<void()> onResize;         // the screen's own size became known or changed
    std::function<void(bool)> onKeyboard;   // the keys go to the guest from now on, or no longer

    QSize sizeHint() const override { return zoom > 0 ? screenSize() * zoom : screenSize(); }

    // For pictures and tests, done to the view as a hand would (the events go the way real ones do):
    // "move X Y" (0 to 1 across the picture), "press left|middle|right", "release left|middle|right",
    // "click X Y [BUTTON]", "wheel NOTCHES", "key NAME down|up" (a letter, a digit, or ctrl alt shift meta enter
    // esc tab space backspace up down left right), "type TEXT" (US keys), "focus", "unfocus", "save FILE.png"
    // (the guest's picture as it is)
    void play(const QString &what, const QString &arg)
    {
        const QStringList a = arg.split(' ', Qt::SkipEmptyParts);
        const auto button = [](const QString &n) { return n == "right" ? Qt::RightButton : n == "middle" ? Qt::MiddleButton : Qt::LeftButton; };
        const auto mouse = [this](QEvent::Type t, Qt::MouseButton b, Qt::MouseButtons all) {
            QMouseEvent e(t, playAt, mapToGlobal(playAt), b, all, Qt::NoModifier);
            QApplication::sendEvent(this, &e);
        };
        if (what == "move" && a.size() >= 2) {
            playAt = pictureAt(a[0].toDouble(), a[1].toDouble());
            mouse(QEvent::MouseMove, Qt::NoButton, playHeld);
        } else if (what == "press") {
            playHeld |= button(arg);
            setFocus(Qt::MouseFocusReason);
            mouse(QEvent::MouseButtonPress, button(arg), playHeld);
        } else if (what == "release") {
            playHeld &= ~Qt::MouseButtons(button(arg));
            mouse(QEvent::MouseButtonRelease, button(arg), playHeld);
        } else if (what == "click" && a.size() >= 2) {
            play("move", arg);
            play("press", a.value(2));
            QTimer::singleShot(120, this, [this, b = a.value(2)] { play("release", b); });
        } else if (what == "wheel") {
            QWheelEvent e(playAt, mapToGlobal(playAt), QPoint(), QPoint(0, 120 * arg.toInt()), playHeld, Qt::NoModifier, Qt::NoScrollPhase, false);
            QApplication::sendEvent(this, &e);
        } else if (what == "key" && a.size() >= 2) {
            playKey(a[0], a[1] == "down");
        } else if (what == "type") {
            // one key every 60 ms: pressed, let go 30 ms later (with Shift around it where the character needs it)
            int at = 0;
            for (const QChar c : arg) {
                bool shift = false;
                const QString name = keyOf(c, &shift);
                if (name.isEmpty())
                    continue;
                QTimer::singleShot(at, this, [this, name, shift] {
                    if (shift)
                        playKey("shift", true);
                    playKey(name, true);
                });
                QTimer::singleShot(at + 30, this, [this, name, shift] {
                    playKey(name, false);
                    if (shift)
                        playKey("shift", false);
                });
                at += 60;
            }
        } else if (what == "focus") {
            setFocus(Qt::OtherFocusReason);
        } else if (what == "unfocus") {
            clearFocus();
        } else if (what == "save") {
            img.save(arg);
        }
    }

protected:
    void refresh()
    {
        const quint64 g = anthem_screen_generation(screen);
        if (g == generation)
            return;
        generation = g;
        int w = 0, h = 0;
        anthem_screen_size(screen, &w, &h);
        if (!connected() || w <= 0 || h <= 0) {
            if (!img.isNull()) {
                letGo();
                img = QImage();
                unsetCursor();
                update();
            }
            return;
        }
        const bool resized = img.size() != QSize(w, h);
        if (resized)
            img = QImage(w, h, QImage::Format_RGB32);
        anthem_screen_copy(screen, img.bits(), quint64(img.sizeInBytes()));
        if (resized) {
            fallback = img.size();      // (the picture's place keeps its shape when the machine goes off)
            if (zoom > 0)
                setMinimumSize(img.size() * zoom);
            updateGeometry();
            if (onResize)
                onResize();
        }
        update();
    }

    QRectF target() const
    {
        QSizeF s = screenSize();
        if (zoom > 0)
            s *= zoom;
        else
            s.scale(size(), Qt::KeepAspectRatio);
        return QRectF(QPointF((width() - s.width()) / 2, (height() - s.height()) / 2), s);
    }

    void paintEvent(QPaintEvent *) override
    {
        QPainter p(this);
        // around the screen: dark, or a shade under the window's colour in a light set (the screen itself is as
        // the guest draws it, black while off)
        const QColor around = palette().color(QPalette::Window);
        p.fillRect(rect(), around.lightness() < 128 ? QColor(24, 24, 26) : around.darker(108));
        const QRectF r = target();
        if (img.isNull()) {
            p.fillRect(r, Qt::black);
            p.setPen(QColor(150, 150, 155));
            // (within what is in view of the picture's place: the window may show less than all of it)
            const QRectF seen = QRectF(visibleRegion().boundingRect()) & r;
            p.drawText(seen.adjusted(12, 12, -12, -12), Qt::AlignCenter | Qt::TextWordWrap, note);
            return;
        }
        // whole multiples stay crisp; anything else is smoothed
        const double f = r.width() / img.width();
        p.setRenderHint(QPainter::SmoothPixmapTransform, qAbs(f - qRound(f)) > 0.01);
        p.drawImage(r, img);
        if (shut) {
            p.fillRect(r, QColor(0, 0, 0, 190));
            p.setPen(QColor(200, 200, 205));
            p.drawText(QRectF(visibleRegion().boundingRect()) & r, Qt::AlignCenter, tr("The lid is closed"));
        }
        if (hasFocus()) {       // the keys go to the guest: a line around the picture, where there is room for one
            p.setPen(QPen(palette().color(QPalette::Highlight), 2));
            p.setBrush(Qt::NoBrush);
            p.setClipRegion(QRegion(rect()) - QRegion(r.toAlignedRect()));
            p.drawRect(r.adjusted(-1, -1, 1, 1));
        }
    }

    // ---- the pointer

    // the picture's pixel under a point of the widget (the nearest one of the picture, for a point beside it)
    QPoint pixelAt(const QPointF &at) const
    {
        const QRectF r = target();
        const int x = int(std::floor((at.x() - r.x()) * img.width() / r.width()));
        const int y = int(std::floor((at.y() - r.y()) * img.height() / r.height()));
        return QPoint(qBound(0, x, img.width() - 1), qBound(0, y, img.height() - 1));
    }
    static int mask(Qt::MouseButtons b)
    {
        return (b & Qt::LeftButton ? 1 : 0) | (b & Qt::MiddleButton ? 2 : 0) | (b & Qt::RightButton ? 4 : 0);
    }
    void pointer(QMouseEvent *e)
    {
        if (img.isNull())
            return;
        const int now = mask(e->buttons());
        const bool over = target().contains(e->position());
        // the guest draws its own pointer: this computer's is hidden over the picture
        if (over != hidden) {
            hidden = over;
            over ? setCursor(Qt::BlankCursor) : unsetCursor();
        }
        // (beside the picture with nothing held: not the guest's business; with a button held, a drag that left it)
        if (!over && !now && !buttons)
            return;
        if (trace && now != buttons)
            fprintf(stderr, "screen: buttons %d at %d,%d\n", now, pixelAt(e->position()).x(), pixelAt(e->position()).y());
        buttons = now;
        pointerAt = pixelAt(e->position());
        anthem_screen_pointer(screen, pointerAt.x(), pointerAt.y(), buttons);
        e->accept();
    }
    void mousePressEvent(QMouseEvent *e) override { pointer(e); }
    void mouseMoveEvent(QMouseEvent *e) override { pointer(e); }
    void mouseReleaseEvent(QMouseEvent *e) override { pointer(e); }
    void mouseDoubleClickEvent(QMouseEvent *e) override { pointer(e); }      // (the second press of two: a press as any other)
    void leaveEvent(QEvent *) override
    {
        if (hidden) {
            hidden = false;
            unsetCursor();
        }
    }
    void wheelEvent(QWheelEvent *e) override
    {
        if (img.isNull() || !target().contains(e->position()))
            return QWidget::wheelEvent(e);
        wheelTurn += e->angleDelta().y();
        const int notches = wheelTurn / 120;
        wheelTurn -= notches * 120;
        if (notches) {
            pointerAt = pixelAt(e->position());
            if (trace)
                fprintf(stderr, "screen: wheel %d at %d,%d\n", notches, pointerAt.x(), pointerAt.y());
            anthem_screen_wheel(screen, pointerAt.x(), pointerAt.y(), notches);
            // (on the wire a notch is a button of its own pressed and let go, with no other held: said again)
            if (buttons)
                anthem_screen_pointer(screen, pointerAt.x(), pointerAt.y(), buttons);
        }
        e->accept();
    }
    void contextMenuEvent(QContextMenuEvent *e) override { e->accept(); }       // (the right button is the guest's)

    // ---- the keyboard

    bool focusNextPrevChild(bool next) override { return img.isNull() ? QWidget::focusNextPrevChild(next) : false; }

    bool event(QEvent *e) override
    {
        // the window's shortcuts (Ctrl+Q quits, Alt+F opens a menu) are keys for the guest while
        // the screen has the keyboard
        if (e->type() == QEvent::ShortcutOverride && !img.isNull()) {
            e->accept();
            return true;
        }
        return QWidget::event(e);
    }

    void keyPressEvent(QKeyEvent *e) override
    {
        if (img.isNull())
            return QWidget::keyPressEvent(e);
        const Qt::KeyboardModifiers m = e->modifiers() & (Qt::ControlModifier | Qt::AltModifier | Qt::ShiftModifier | Qt::MetaModifier);
        if (e->key() == Qt::Key_G && m == (Qt::ControlModifier | Qt::AltModifier)) {      // the way out
            giveKeyboardBack();
            return;
        }
        key(e, true);
    }
    void keyReleaseEvent(QKeyEvent *e) override
    {
        // (a held key's repeats come as a release and a press each: the guest is told of the presses only)
        if (img.isNull() || e->isAutoRepeat())
            return;
        key(e, false);
    }
    // evdev: the key's number as Linux names keys - what X11 and Wayland report, less 8; keysym: the X11
    // symbol it makes here (for a display server that takes no key numbers)
    void key(QKeyEvent *e, bool down)
    {
        const int evdev = qMax(0, int(e->nativeScanCode()) - 8), sym = int(e->nativeVirtualKey());
        e->accept();
        if (!evdev && !sym)
            return;
        const QPair<int, int> k(evdev, sym);
        if (!down && !held.contains(k))
            return;         // (pressed before the keys were the guest's: not the guest's to let go)
        const int sent = anthem_screen_key(screen, evdev, sym, down);
        if (trace)
            fprintf(stderr, "screen: key %d (keysym 0x%x) %s%s%s\n", evdev, sym, down ? "down" : "up", e->isAutoRepeat() ? ", a repeat" : "", sent ? "" : ", not sent");
        if (down && !held.contains(k))
            held << k;
        else if (!down)
            held.removeAll(k);
    }

    void focusInEvent(QFocusEvent *) override
    {
        if (takesDesktopKeys() && window()->windowHandle())
            desktopKeys = window()->windowHandle()->setKeyboardGrabEnabled(true);
        update();
        if (onKeyboard)
            onKeyboard(true);
    }
    void focusOutEvent(QFocusEvent *) override
    {
        letGo();
        if (desktopKeys && window()->windowHandle())
            window()->windowHandle()->setKeyboardGrabEnabled(false);
        desktopKeys = false;
        update();
        if (onKeyboard)
            onKeyboard(false);
    }

private:
    // every key and button held in the guest is let go there
    void letGo()
    {
        if (trace && (!held.isEmpty() || buttons))
            fprintf(stderr, "screen: %d key(s) and buttons %d let go\n", int(held.size()), buttons);
        for (const auto &k : std::as_const(held))
            anthem_screen_key(screen, k.first, k.second, 0);
        held.clear();
        if (buttons) {
            buttons = 0;
            anthem_screen_pointer(screen, pointerAt.x(), pointerAt.y(), 0);
        }
    }

    // ---- for play(): a key by its name, as the window system would report it

    struct PlayKey {
        const char *name;
        int evdev, sym, qt;
    };
    static const PlayKey *playKeyNamed(const QString &name)
    {
        static const PlayKey keys[] = {
            {"esc", 1, 0xff1b, Qt::Key_Escape}, {"backspace", 14, 0xff08, Qt::Key_Backspace}, {"tab", 15, 0xff09, Qt::Key_Tab},
            {"enter", 28, 0xff0d, Qt::Key_Return}, {"ctrl", 29, 0xffe3, Qt::Key_Control}, {"shift", 42, 0xffe1, Qt::Key_Shift},
            {"alt", 56, 0xffe9, Qt::Key_Alt}, {"space", 57, 0x20, Qt::Key_Space}, {"meta", 125, 0xffeb, Qt::Key_Meta},
            {"up", 103, 0xff52, Qt::Key_Up}, {"left", 105, 0xff51, Qt::Key_Left}, {"right", 106, 0xff53, Qt::Key_Right},
            {"down", 108, 0xff54, Qt::Key_Down}, {"-", 12, '-', Qt::Key_Minus}, {"=", 13, '=', Qt::Key_Equal},
            {"[", 26, '[', Qt::Key_BracketLeft}, {"]", 27, ']', Qt::Key_BracketRight}, {";", 39, ';', Qt::Key_Semicolon},
            {"'", 40, '\'', Qt::Key_Apostrophe}, {"`", 41, '`', Qt::Key_QuoteLeft}, {"\\", 43, '\\', Qt::Key_Backslash},
            {",", 51, ',', Qt::Key_Comma}, {".", 52, '.', Qt::Key_Period}, {"/", 53, '/', Qt::Key_Slash},
        };
        for (const PlayKey &k : keys)
            if (name == QLatin1String(k.name))
                return &k;
        // the letters and the digits, by where they are on the keyboard
        static PlayKey one;
        static const char *rows[] = {"1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm"};
        static const int first[] = {2, 16, 30, 44};
        if (name.size() == 1)
            for (int r = 0; r < 4; r++)
                if (const char *at = strchr(rows[r], name[0].toLatin1()); at && *at) {
                    one = {"", first[r] + int(at - rows[r]), *at, r ? Qt::Key_A + (*at - 'a') : Qt::Key_0 + (*at - '0')};
                    return &one;
                }
        return nullptr;
    }
    // the key that types a character on a US keyboard, and whether with Shift
    static QString keyOf(QChar c, bool *shift)
    {
        static const char plain[] = "`1234567890-=[]\\;',./", shifted[] = "~!@#$%^&*()_+{}|:\"<>?";
        *shift = false;
        if (c == ' ')
            return QStringLiteral("space");
        if (c == '\n')
            return QStringLiteral("enter");
        if (c.isUpper()) {
            *shift = true;
            return QString(c.toLower());
        }
        if (const char *at = c.unicode() < 128 ? strchr(shifted, c.toLatin1()) : nullptr; at && *at) {
            *shift = true;
            return QString(QLatin1Char(plain[at - shifted]));
        }
        return playKeyNamed(QString(c)) ? QString(c) : QString();
    }
    void playKey(const QString &name, bool down)
    {
        const PlayKey *k = playKeyNamed(name);
        if (!k)
            return;
        const Qt::KeyboardModifier mod = name == "ctrl" ? Qt::ControlModifier : name == "alt" ? Qt::AltModifier : name == "shift" ? Qt::ShiftModifier
                                         : name == "meta" ? Qt::MetaModifier : Qt::NoModifier;
        if (!down)
            playMods &= ~Qt::KeyboardModifiers(mod);
        QKeyEvent e(down ? QEvent::KeyPress : QEvent::KeyRelease, k->qt, playMods, quint32(k->evdev + 8), quint32(k->sym), 0);
        QApplication::sendEvent(this, &e);
        if (down)
            playMods |= mod;
    }

    anthem_screen *screen;
    QImage img;
    QString note;                       // said in the picture's place while there is none (setNote)
    int wheelTurn = 0;                  // eighths of a degree not yet made a notch of
    QSize fallback{1920, 1080};         // the picture's shape while there is none
    quint64 generation = ~quint64(0);
    double zoom = 0;
    int buttons = 0;                    // the buttons held in the guest (1 left, 2 middle, 4 right)
    QPoint pointerAt;                   // where the guest's pointer was put last, in its pixels
    QList<QPair<int, int>> held;        // the keys held in the guest: (evdev, keysym)
    bool shut = false;                  // the machine's lid is closed (setShut)
    bool hidden = false;                // this computer's pointer is hidden (it is over the picture)
    bool trace = false;                 // what is sent to the guest is said on standard error
    bool desktopKeys = false;           // the window system gives us the desktop's own shortcuts too
    QPointF playAt;                     // play(): where its hand is
    Qt::MouseButtons playHeld;
    Qt::KeyboardModifiers playMods;
};
