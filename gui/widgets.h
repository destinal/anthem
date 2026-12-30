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
#include <QOpenGLWidget>
#include <QOpenGLFunctions>
#include <QOpenGLShaderProgram>
#include <atomic>
// the D-Bus display's picture as a dma-buf, imported into GL as it is (Linux with EGL; elsewhere the picture is pixels)
#if defined(Q_OS_LINUX) && __has_include(<EGL/egl.h>)
#define ANTHEM_DMABUF 1
#define EGL_NO_X11
#define MESA_EGL_NO_X11_HEADERS
#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <unistd.h>
#include <sys/stat.h>
#endif
#ifndef GL_TEXTURE_EXTERNAL_OES
#define GL_TEXTURE_EXTERNAL_OES 0x8D65
#endif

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
//
// A machine on QEMU's D-Bus display (screen=native) gives its picture as a dma-buf in the graphics card's memory:
// it is imported as a GL texture (EGL_EXT_image_dma_buf_import) and drawn as it is, repainted when QEMU says it
// changed - no copy through the processor. Over VNC the picture is pixels, drawn as an image.
class ScreenView : public QOpenGLWidget, protected QOpenGLFunctions
{
public:
    // display: 0 the machine's first, 1 its second ... (the place in its status's run.displays)
    explicit ScreenView(const QString &id, int display = 0, QWidget *parent = nullptr) : QOpenGLWidget(parent)
    {
        screen = anthem_screen_open(id.toUtf8().constData(), display);
        stats = envSet("SCREEN_STATS");     // (ANTHEM_SCREEN_STATS: frames drawn a second and their cost, on standard error)
        // a new frame of the D-Bus display: drawn at once (from QEMU's thread: one repaint queued at a time)
        anthem_screen_notify(screen, [](void *v) {
            auto *self = static_cast<ScreenView *>(v);
            if (!self->framePending.exchange(true))
                QMetaObject::invokeMethod(self, [self] { self->framePending = false; self->refresh(); }, Qt::QueuedConnection);
        }, this);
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
        anthem_screen_notify(screen, nullptr, nullptr);     // (waits for a call under way)
        letGo();
        // The base widget may destroy the context after our members are gone.
        if (context())
            disconnect(context(), &QOpenGLContext::aboutToBeDestroyed, this, nullptr);
        makeCurrent();
        dropAll();
        doneCurrent();
        anthem_screen_close(screen);
    }

    static QString wayOut() { return QStringLiteral("Ctrl+Alt+G"); }
    static QString fullScreenKeys() { return QStringLiteral("Ctrl+Alt+F"); }

    // Whether the desktop's own shortcuts (Super, Alt+Tab ...) go to the guest too while the screen has
    // the keyboard: asked of the window system, which may say no (Preferences)
    static bool takesDesktopKeys() { return QSettings().value("preferences/desktop-keys-to-guest", true).toBool(); }
    static void setTakesDesktopKeys(bool on) { QSettings().setValue("preferences/desktop-keys-to-guest", on); }

    // 0: as large as the widget allows, the picture's shape kept; else screen pixels times this
    void setZoom(double z)
    {
        zoom = z;
        setMinimumSize(z > 0 && live() ? pic * z : QSize(160, 120));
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
    // A laptop's backlight level as the guest set it, in percent: the picture is dimmed with it
    void setBright(int percent)
    {
        if (std::exchange(bright, qBound(0, percent, 100)) != percent)
            update();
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
    bool live() const { return !pic.isEmpty(); }
    // the guest's picture as it is (a dma-buf is read back for it)
    QImage image() const
    {
        if (!onGpu())
            return img.copy();
        QImage i(pic, QImage::Format_RGB32);
        return anthem_screen_copy(screen, i.bits(), quint64(i.sizeInBytes())) ? i : QImage();
    }
    QSize screenSize() const { return live() ? pic : fallback; }
    // the picture comes as a dma-buf and is drawn by the graphics card
    bool onGpu() const { return native && !glFailed; }
    // changes of the picture in the last second; -1 where nothing counts them (VNC)
    int rate() const { return native ? anthem_screen_rate(screen) : -1; }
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
    std::function<void()> onFullScreen;     // Ctrl+Alt+F: full screen on or off (the window's to do)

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
            image().save(arg);
        } else if (what == "drawn") {
            // what the view drew, as drawn (a window's grab() of a GL child is garbled at fractional scales)
            grabFramebuffer().save(arg);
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
            if (live()) {
                letGo();
                img = QImage();
                pic = QSize();
                unsetCursor();
                update();
            }
            return;
        }
        native = anthem_screen_native(screen);
        takeCursor();
        const bool resized = pic != QSize(w, h);
        pic = QSize(w, h);
        if (onGpu()) {
            if (!texUnreadable)
                img = QImage();     // (drawn from the dma-buf: paintGL)
        } else {
            // pixels: VNC's, or the dma-buf read back where it cannot be drawn here (see glFailed)
            if (img.size() != pic)
                img = QImage(w, h, QImage::Format_RGB32);
            if (!anthem_screen_copy(screen, img.bits(), quint64(img.sizeInBytes())))
                img.fill(Qt::black);
        }
        if (resized) {
            fallback = pic;     // (the picture's place keeps its shape when the machine goes off)
            if (zoom > 0)
                setMinimumSize(pic * zoom);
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

    void initializeGL() override
    {
        initializeOpenGLFunctions();
        // (a new context when the view moves to another window: the texture goes with the old one)
        connect(context(), &QOpenGLContext::aboutToBeDestroyed, this, [this] {
            makeCurrent();
            dropAll();
            doneCurrent();
        });
    }

    void paintGL() override
    {
        QElapsedTimer took;
        took.start();
        QPainter p(this);
        // around the screen: dark, or a shade under the window's colour in a light set (the screen itself is as
        // the guest draws it, black while off)
        const QColor around = palette().color(QPalette::Window);
        p.fillRect(rect(), around.lightness() < 128 ? QColor(24, 24, 26) : around.darker(108));
        const QRectF r = target();
        if (!live()) {
            p.fillRect(r, Qt::black);
            p.setPen(QColor(150, 150, 155));
            // (within what is in view of the picture's place: the window may show less than all of it)
            const QRectF seen = QRectF(visibleRegion().boundingRect()) & r;
            p.drawText(seen.adjusted(12, 12, -12, -12), Qt::AlignCenter | Qt::TextWordWrap, note);
            return;
        }
        // whole multiples stay crisp; anything else is smoothed
        const double f = r.width() / pic.width();
        const bool smooth = qAbs(f - qRound(f)) > 0.01;
        const quint64 painting = generation;
        const bool fromGpu = onGpu();
        if (onGpu() && !drawDmabuf(p, r, smooth)) {
            // (no import here - no EGL, or the driver refused this buffer: pixels from now on, read back for us)
            glFailed = true;
            generation = ~quint64(0);
            QTimer::singleShot(0, this, [this] { refresh(); });
        }

        if (!onGpu())
            drawPixels(p, r, smooth);
        if (shut) {
            p.setPen(QColor(200, 200, 205));
            p.drawText(QRectF(visibleRegion().boundingRect()) & r, Qt::AlignCenter, tr("The lid is closed"));
        }
        if (hasFocus()) {       // the keys go to the guest: a line around the picture, where there is room for one
            p.setPen(QPen(palette().color(QPalette::Highlight), 2));
            p.setBrush(Qt::NoBrush);
            p.setClipRegion(QRegion(rect()) - QRegion(r.toAlignedRect()));
            p.drawRect(r.adjusted(-1, -1, 1, 1));
        }
        p.end();
        if (native) {
            // the guest takes its previous buffer back only once this frame is drawn and the graphics card no longer
            // reads that one (it waits up to 40 ms, anthem_screen_open)
            if (fromGpu)
                glFinish();
            if (fromGpu == onGpu() && painting != ~quint64(0))
                anthem_screen_drawn(screen, painting);
        }
        if (stats) {
            drawn++;
            drawNs += took.nsecsElapsed();
            if (!statsClock.isValid())
                statsClock.start();
            if (statsClock.elapsed() >= 1000) {
                fprintf(stderr, "screen: %s, %d frames drawn in %.1f s (%.2f ms each), %d frames from the display\n",
                        onGpu() ? "dma-buf" : "pixels", drawn, statsClock.elapsed() / 1000.0, drawn ? drawNs / 1e6 / drawn : 0.0,
                        anthem_screen_rate(screen));
                drawn = 0;
                drawNs = 0;
                statsClock.restart();
            }
        }
    }

    // The dma-buf as a texture over r (QEMU's new buffer imported first); false where it cannot be.
    bool drawDmabuf(QPainter &p, const QRectF &r, bool smooth)
    {
#ifdef ANTHEM_DMABUF
        p.beginNativePainting();
        anthem_dmabuf d;
        if (anthem_screen_dmabuf(screen, texSerial, &d)) {
            dropTexture();
            const bool ok = importDmabuf(d);
            ::close(d.fd);      // (EGL holds the buffer itself)
            texSerial = d.serial;
            if (!ok) {
                p.endNativePainting();
                return false;
            }
        }
        bool ok = true;
        if (texUnreadable && !texExternal) {
            // the buffer's pixels (glread.rs reads them back), into a texture of our own
            if (img.size() != pic)
                img = QImage(pic, QImage::Format_RGB32);
            if (anthem_screen_copy(screen, img.bits(), quint64(img.sizeInBytes())))
                ok = drawQuad(uploadPixels(), false, false, true, r, smooth);
        } else if (tex) {
            ok = drawQuad(tex, texExternal, texFlip, false, r, smooth, texPart);
        }       // (else none yet: the next frame brings it)
        p.endNativePainting();
        return ok;
#else
        Q_UNUSED(p);
        Q_UNUSED(r);
        Q_UNUSED(smooth);
        return false;
#endif
    }

    // The picture's pixels (img: blue, green, red, nothing) drawn over r: as a texture of our own, swapped back in the
    // shader. (Not QPainter::drawImage: Qt's GL painting takes RGB32's fourth byte for alpha, and it is 0 here.)
    void drawPixels(QPainter &p, const QRectF &r, bool smooth)
    {
        p.beginNativePainting();
        drawQuad(uploadPixels(), false, false, true, r, smooth);
        p.endNativePainting();
    }

    // img into pixTex (with the view's context current, in native painting)
    GLuint uploadPixels()
    {
        if (!pixTex)
            glGenTextures(1, &pixTex);
        glBindTexture(GL_TEXTURE_2D, pixTex);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 4);
        if (pixSize != img.size()) {
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, img.width(), img.height(), 0, GL_RGBA, GL_UNSIGNED_BYTE, img.constBits());
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
            pixSize = img.size();
        } else {
            glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, img.width(), img.height(), GL_RGBA, GL_UNSIGNED_BYTE, img.constBits());
        }
        glBindTexture(GL_TEXTURE_2D, 0);
        return pixTex;
    }

    // Texture t over r (in native painting). external: GL_TEXTURE_EXTERNAL_OES; flip: its first row is the bottom
    // one; bgr: red and blue swapped (our own pixels). False where the shader cannot be made.
    // part: which of the texture is the picture, in its own coordinates (0 to 1; t from the texture's first row)
    bool drawQuad(GLuint t, bool external, bool flip, bool bgr, const QRectF &r, bool smooth, const QRectF &part = QRectF(0, 0, 1, 1))
    {
        if (!program) {
            program = new QOpenGLShaderProgram(this);
            program->addShaderFromSourceCode(QOpenGLShader::Vertex,
                "attribute vec2 pos; attribute vec2 uv; varying vec2 v;\n"
                "void main() { v = uv; gl_Position = vec4(pos, 0.0, 1.0); }\n");
            program->addShaderFromSourceCode(QOpenGLShader::Fragment,
                "#ifdef GL_ES\nprecision mediump float;\n#endif\n"
                "uniform sampler2D tex; uniform float bgr; uniform float level; varying vec2 v;\n"
                "void main() { vec4 c = texture2D(tex, v); gl_FragColor = vec4(mix(c.rgb, c.bgr, bgr) * level, 1.0); }\n");
            program->bindAttributeLocation("pos", 0);
            program->bindAttributeLocation("uv", 1);
            program->link();
        }
        QOpenGLShaderProgram *prog = external ? oesProgram : program;
        if (!prog || !prog->isLinked())
            return false;
        // the widget's rectangle in GL's coordinates (-1 to 1, up), and which way up the buffer is: seen on QEMU's
        // virgl scanouts, y0_top set and the buffer's first row the picture's bottom one (glread.rs says the same)
        const float x0 = float(2 * r.left() / width() - 1), x1 = float(2 * r.right() / width() - 1);
        const float y0 = float(1 - 2 * r.top() / height()), y1 = float(1 - 2 * r.bottom() / height());
        const float s0 = float(part.left()), s1 = float(part.right());
        const float top = float(flip ? part.bottom() : part.top()), bottom = float(flip ? part.top() : part.bottom());
        const GLfloat pos[] = {x0, y0, x1, y0, x0, y1, x1, y1};
        const GLfloat uv[] = {s0, top, s1, top, s0, bottom, s1, bottom};
        glDisable(GL_BLEND);
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_SCISSOR_TEST);
        const GLenum kind = external ? GL_TEXTURE_EXTERNAL_OES : GL_TEXTURE_2D;
        prog->bind();
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(kind, t);
        const GLint filter = smooth ? GL_LINEAR : GL_NEAREST;
        glTexParameteri(kind, GL_TEXTURE_MIN_FILTER, filter);
        glTexParameteri(kind, GL_TEXTURE_MAG_FILTER, filter);
        prog->setUniformValue("tex", 0);
        // a closed lid, or a laptop's backlight level (never black, not even at 0: the machine is still to be seen)
        prog->setUniformValue("level", shut ? 0.25f : 0.35f + 0.65f * float(bright) / 100.f);
        if (!external)
            prog->setUniformValue("bgr", bgr ? 1.f : 0.f);
        prog->enableAttributeArray(0);
        prog->enableAttributeArray(1);
        prog->setAttributeArray(0, GL_FLOAT, pos, 2);
        prog->setAttributeArray(1, GL_FLOAT, uv, 2);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        prog->disableAttributeArray(0);
        prog->disableAttributeArray(1);
        prog->release();
        glBindTexture(kind, 0);
        return true;
    }

#ifdef ANTHEM_DMABUF
    // a buffer imported (EGL) and made a texture
    struct Imported {
        quint64 dev, ino;               // the dma-buf
        quint32 width, height, stride, fourcc, offset;
        quint64 modifier;
        EGLImageKHR image;
        GLuint tex;
        bool external, unreadable;
    };

    bool importDmabuf(const anthem_dmabuf &d)
    {
        auto *egl = context()->nativeInterface<QNativeInterface::QEGLContext>();
        auto create = reinterpret_cast<PFNEGLCREATEIMAGEKHRPROC>(context()->getProcAddress("eglCreateImageKHR"));
        auto target = reinterpret_cast<PFNGLEGLIMAGETARGETTEXTURE2DOESPROC>(context()->getProcAddress("glEGLImageTargetTexture2DOES"));
        if (!egl || !create || !target) {
            fprintf(stderr, "screen: the window's GL has no EGL dma-buf import (%s): the picture is read back\n",
                    !egl ? "not EGL" : "no eglCreateImageKHR or glEGLImageTargetTexture2DOES");
            return false;
        }
        // the guest flips between a few buffers of its own (direct scanout): each one is imported once and kept, known
        // by the dma-buf's identity (its inode: one per buffer, and not reused while the import holds it)
        struct stat st = {};
        fstat(d.fd, &st);
        for (int i = 0; i < imports.size(); i++) {
            const Imported &m = imports[i];
            if (m.dev == st.st_dev && m.ino == st.st_ino && m.width == d.backing_width && m.height == d.backing_height && m.stride == d.stride && m.offset == d.offset
                && m.fourcc == d.fourcc && m.modifier == d.modifier) {
                imports.move(i, 0);
                select(imports[0], d);
                return true;
            }
        }
        // (the whole buffer; the picture is the part of it drawn, select)
        QList<EGLint> a = {EGL_WIDTH, EGLint(d.backing_width), EGL_HEIGHT, EGLint(d.backing_height), EGL_LINUX_DRM_FOURCC_EXT, EGLint(d.fourcc),
                           EGL_DMA_BUF_PLANE0_FD_EXT, d.fd, EGL_DMA_BUF_PLANE0_OFFSET_EXT, EGLint(d.offset), EGL_DMA_BUF_PLANE0_PITCH_EXT, EGLint(d.stride)};
        if (d.modifier != 0x00ffffffffffffffULL)    // (DRM_FORMAT_MOD_INVALID: none said)
            a << EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT << EGLint(d.modifier & 0xffffffff) << EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT << EGLint(d.modifier >> 32);
        a << EGL_NONE;
        eglDisplay = egl->display();
        const EGLImageKHR eglImage = create(eglDisplay, EGL_NO_CONTEXT, EGL_LINUX_DMA_BUF_EXT, nullptr, a.constData());
        if (eglImage == EGL_NO_IMAGE_KHR) {
            fprintf(stderr, "screen: the dma-buf (%ux%u, fourcc %08x, modifier %llx) was not imported: the picture is read back\n",
                    d.width, d.height, d.fourcc, (unsigned long long)d.modifier);
            return false;
        }
        GLuint tex = 0;
        bool texExternal = false;
        // A driver may import a buffer it cannot read as a 2D texture: NVIDIA's, with a linear one such as the guest's
        // own scanout buffer (a Vulkan program's, scanned out directly) - black when drawn. It cannot back a
        // framebuffer then either, which is what is asked, once for each kind of buffer. Such a buffer is drawn as an
        // external texture (GL_OES_EGL_image_external), which NVIDIA's driver reads; else from its pixels.
        const QPair<quint32, quint64> kind(d.fourcc, d.modifier);
        bool texUnreadable = unreadable.contains(kind);
        if (!texUnreadable) {
            glGenTextures(1, &tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
            target(GL_TEXTURE_2D, eglImage);
            GLuint fb = 0;
            glGenFramebuffers(1, &fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
            texUnreadable = glCheckFramebufferStatus(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE;
            glBindFramebuffer(GL_FRAMEBUFFER, defaultFramebufferObject());
            glDeleteFramebuffers(1, &fb);
            glBindTexture(GL_TEXTURE_2D, 0);
            if (texUnreadable) {
                unreadable.insert(kind);
                fprintf(stderr, "screen: dma-buf fourcc %08x modifier %llx cannot be read as a texture here: drawn as an external one\n",
                        d.fourcc, (unsigned long long)d.modifier);
            }
        }
        if (texUnreadable) {
            while (glGetError() != GL_NO_ERROR) {}
            GLuint t = 0;
            glGenTextures(1, &t);
            glBindTexture(GL_TEXTURE_EXTERNAL_OES, t);
            target(GL_TEXTURE_EXTERNAL_OES, eglImage);
            const GLenum e = glGetError();
            glBindTexture(GL_TEXTURE_EXTERNAL_OES, 0);
            if (e == GL_NO_ERROR && oesShader()) {
                if (tex)
                    glDeleteTextures(1, &tex);
                tex = t;
                texExternal = true;
            } else {
                glDeleteTextures(1, &t);
                if (!saidPixels) {
                    saidPixels = true;
                    fprintf(stderr, "screen: no external textures here (GL error %#x): such buffers are drawn from their pixels\n", e);
                }
            }
        }
        if (trace || stats)
            fprintf(stderr, "screen: dma-buf %ux%u fourcc %08x modifier %llx imported\n", d.width, d.height, d.fourcc, (unsigned long long)d.modifier);
        imports.prepend(Imported{quint64(st.st_dev), quint64(st.st_ino), d.backing_width, d.backing_height, d.stride, d.fourcc, d.offset, d.modifier, eglImage,
                                 tex, texExternal, texUnreadable});
        while (imports.size() > 8)
            forget(imports.takeLast());
        select(imports[0], d);
        return true;
    }

    // the buffer drawn from now on
    void select(const Imported &m, const anthem_dmabuf &d)
    {
        tex = m.tex;
        texExternal = m.external;
        texUnreadable = m.unreadable;
        texFlip = d.y0_top;
        // the picture's rectangle in the buffer, in texture coordinates (its y from the picture's top, the buffer's
        // last row where the buffer is upside down: drawQuad turns t round then)
        const double bw = qMax(1u, d.backing_width), bh = qMax(1u, d.backing_height);
        texPart = QRectF(d.x / bw, d.y / bh, d.width / bw, d.height / bh);
        if (d.y0_top)
            texPart = QRectF(texPart.x(), 1 - texPart.bottom(), texPart.width(), texPart.height());
    }

    void forget(const Imported &m)
    {
        if (m.tex)
            glDeleteTextures(1, &m.tex);
        if (auto destroy = reinterpret_cast<PFNEGLDESTROYIMAGEKHRPROC>(context()->getProcAddress("eglDestroyImageKHR")))
            destroy(eglDisplay, m.image);
    }
#endif

    // the program that draws an external texture; false where the GL has none
    bool oesShader()
    {
        if (oesProgram)
            return oesProgram->isLinked();
        oesProgram = new QOpenGLShaderProgram(this);
        oesProgram->addShaderFromSourceCode(QOpenGLShader::Vertex,
            "attribute vec2 pos; attribute vec2 uv; varying vec2 v;\n"
            "void main() { v = uv; gl_Position = vec4(pos, 0.0, 1.0); }\n");
        oesProgram->addShaderFromSourceCode(QOpenGLShader::Fragment,
            "#extension GL_OES_EGL_image_external : require\n"
            "#ifdef GL_ES\nprecision mediump float;\n#endif\n"
            "uniform samplerExternalOES tex; uniform float level; varying vec2 v;\n"
            "void main() { gl_FragColor = vec4(texture2D(tex, v).rgb * level, 1.0); }\n");
        oesProgram->bindAttributeLocation("pos", 0);
        oesProgram->bindAttributeLocation("uv", 1);
        return oesProgram->link();
    }

    // (with the view's context current)
    void dropAll()
    {
        dropTexture();
        delete program;
        program = nullptr;
        delete oesProgram;
        oesProgram = nullptr;
#ifdef ANTHEM_DMABUF
        unreadable.clear();
        if (context())
            for (const Imported &m : imports)
                forget(m);
        imports.clear();
#endif
        if (pixTex) {
            glDeleteTextures(1, &pixTex);
            pixTex = 0;
            pixSize = QSize();
        }
    }
    // no buffer drawn (the imports stay)
    void dropTexture()
    {
        tex = 0;
        texUnreadable = false;
        texExternal = false;
        texSerial = 0;
    }

    // ---- the pointer

    // the picture's pixel under a point of the widget (the nearest one of the picture, for a point beside it)
    QPoint pixelAt(const QPointF &at) const
    {
        const QRectF r = target();
        const int x = int(std::floor((at.x() - r.x()) * pic.width() / r.width()));
        const int y = int(std::floor((at.y() - r.y()) * pic.height() / r.height()));
        return QPoint(qBound(0, x, pic.width() - 1), qBound(0, y, pic.height() - 1));
    }
    // The guest's pointer picture, where its display gives one (QEMU's D-Bus display, a guest with a hardware
    // cursor): over the screen this computer's pointer looks like it, and nothing is drawn twice.
    void takeCursor()
    {
        int w = 0, h = 0, hx = 0, hy = 0, shown = 0;
        const quint64 serial = anthem_screen_cursor(screen, &w, &h, &hx, &hy, &shown, nullptr, 0);
        if (serial != cursorSerial && serial && w > 0 && h > 0) {
            QImage c(w, h, QImage::Format_ARGB32);
            // A newer cursor may have a different size. Its notification will retry.
            if (anthem_screen_cursor(screen, &w, &h, &hx, &hy, &shown, c.bits(), quint64(c.sizeInBytes())) != serial)
                return;
            guestCursor = QCursor(QPixmap::fromImage(c), hx, hy);
            if (trace)
                fprintf(stderr, "screen: the guest's pointer picture %dx%d, hot spot %d,%d\n", w, h, hx, hy);
        }
        const bool changed = serial != cursorSerial || guestCursorShown != (serial && shown);
        cursorSerial = serial;
        guestCursorShown = serial && shown;
        if (hidden && changed)
            overCursor();
    }
    void overCursor()
    {
        if (trace)
            fprintf(stderr, "screen: this computer's pointer over the screen: %s\n", guestCursorShown ? "the guest's picture" : "hidden");
        if (guestCursorShown)
            setCursor(guestCursor);
        else
            setCursor(Qt::BlankCursor);
    }
    static int mask(Qt::MouseButtons b)
    {
        return (b & Qt::LeftButton ? 1 : 0) | (b & Qt::MiddleButton ? 2 : 0) | (b & Qt::RightButton ? 4 : 0);
    }
    void pointer(QMouseEvent *e)
    {
        if (!live())
            return;
        const int now = mask(e->buttons());
        const bool over = target().contains(e->position());
        // the guest draws its own pointer: this computer's is hidden over the picture (or is the guest's picture of
        // it, where the guest gives one: takeCursor)
        if (over != hidden) {
            hidden = over;
            over ? overCursor() : unsetCursor();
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
        if (!live() || !target().contains(e->position()))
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

    bool focusNextPrevChild(bool next) override { return !live() ? QWidget::focusNextPrevChild(next) : false; }

    bool event(QEvent *e) override
    {
        // the window's shortcuts (Ctrl+Q quits, Alt+F opens a menu) are keys for the guest while
        // the screen has the keyboard
        if (e->type() == QEvent::ShortcutOverride && live()) {
            e->accept();
            return true;
        }
        return QOpenGLWidget::event(e);
    }

    void keyPressEvent(QKeyEvent *e) override
    {
        if (!live())
            return QWidget::keyPressEvent(e);
        const Qt::KeyboardModifiers m = e->modifiers() & (Qt::ControlModifier | Qt::AltModifier | Qt::ShiftModifier | Qt::MetaModifier);
        if (e->key() == Qt::Key_G && m == (Qt::ControlModifier | Qt::AltModifier)) {      // the way out
            giveKeyboardBack();
            return;
        }
        if (e->key() == Qt::Key_F && m == (Qt::ControlModifier | Qt::AltModifier) && onFullScreen) {
            if (!e->isAutoRepeat())
                QTimer::singleShot(0, this, onFullScreen);
            return;
        }
        key(e, true);
    }
    void keyReleaseEvent(QKeyEvent *e) override
    {
        // (a held key's repeats come as a release and a press each: the guest is told of the presses only)
        if (!live() || e->isAutoRepeat())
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
    QImage img;                         // the picture as pixels (VNC), or nothing while it is a dma-buf
    QSize pic;                          // the picture's size; empty while there is none
    bool native = false;                // the display is QEMU's D-Bus one: the picture a dma-buf
    bool glFailed = false;              // the dma-buf could not be drawn here: read back as pixels instead
    GLuint tex = 0;                     // the dma-buf drawn, as a texture (one of imports)
    quint64 texSerial = 0;              // which buffer of QEMU's it is (anthem_dmabuf.serial)
    bool texFlip = false;               // drawn upside down (y0_top)
    QRectF texPart{0, 0, 1, 1};         // the picture's part of the buffer, in texture coordinates
    bool texUnreadable = false;         // the GL imports the buffer but cannot read it: drawn from its pixels
    GLuint pixTex = 0;                  // those pixels as a texture
    QSize pixSize;                      // its size
    quint64 cursorSerial = 0;           // the guest's pointer picture taken (anthem_screen_cursor); 0: none
    QCursor guestCursor;                // that picture, as this computer's pointer over the screen
    bool guestCursorShown = false;      // the guest has a pointer picture and shows it
#ifdef ANTHEM_DMABUF
    EGLDisplay eglDisplay = EGL_NO_DISPLAY;
    QList<Imported> imports;            // the buffers imported, the last drawn first (at most 8)
#endif
    QOpenGLShaderProgram *program = nullptr;
    QOpenGLShaderProgram *oesProgram = nullptr;   // draws an external texture
    bool texExternal = false;           // tex is an external texture (GL_TEXTURE_EXTERNAL_OES)
    QSet<QPair<quint32, quint64>> unreadable;   // kinds of buffer (fourcc, modifier) found unreadable as 2D textures
    bool saidPixels = false;
    std::atomic<bool> framePending{false};
    bool stats = false;                 // ANTHEM_SCREEN_STATS
    int drawn = 0;
    qint64 drawNs = 0;
    QElapsedTimer statsClock;
    QString note;                       // said in the picture's place while there is none (setNote)
    int wheelTurn = 0;                  // eighths of a degree not yet made a notch of
    QSize fallback{1920, 1080};         // the picture's shape while there is none
    quint64 generation = ~quint64(0);
    double zoom = 0;
    int buttons = 0;                    // the buttons held in the guest (1 left, 2 middle, 4 right)
    QPoint pointerAt;                   // where the guest's pointer was put last, in its pixels
    QList<QPair<int, int>> held;        // the keys held in the guest: (evdev, keysym)
    bool shut = false;                  // the machine's lid is closed (setShut)
    int bright = 100;                   // its panel's brightness in percent (setBright)
    bool hidden = false;                // this computer's pointer is hidden (it is over the picture)
    bool trace = false;                 // what is sent to the guest is said on standard error
    bool desktopKeys = false;           // the window system gives us the desktop's own shortcuts too
    QPointF playAt;                     // play(): where its hand is
    Qt::MouseButtons playHeld;
    Qt::KeyboardModifiers playMods;
};
