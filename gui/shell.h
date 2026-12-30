// The launcher window's frame: the list of machines on the left (a filter, New, the machines by state,
// the host's RAM and disk at its foot), the marked machine's header (name, state, what can be done with
// it) and the look of the tab row under it. What the tabs hold is elsewhere (overview.h, settings.h, logview.h, main.cpp).
// The colours come from the user's theme; only the accents (the blue of the main button, the
// green, amber, red and grey of a state) are this program's own, in a dark and a light set.
//
// From scribbler's shell.h (same author, GPL-2.0-or-later).
#pragma once
#include <QtWidgets>
#include <QIconEngine>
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
    // a measure of the design (drawn for text of 16 pixels) at the size of the theme's text
    int px(double at16) const { return qMax(1, qRound(at16 * qMax(base, 13) / 16.0)); }
    QColor button, buttonLine, buttonOver, field, meter;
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
    l.accentOver = QColor(0x28, 0x61, 0xb8);
    l.link = l.dark ? QColor(0x7d, 0xb8, 0xff) : QColor(0x1d, 0x58, 0xb0);
    l.mark = l.dark ? QColor(0x5a, 0xa9, 0xff) : l.accent;
    l.picked = l.dark ? blend(l.window, QColor(0x3a, 0x6d, 0xb5), 0.38) : blend(l.window, l.accent, 0.20);
    l.over = blend(l.side, l.text, 0.06);
    l.button = l.dark ? blend(l.window, l.text, 0.055) : blend(l.window, Qt::white, 0.6);
    l.buttonLine = blend(l.window, l.text, l.dark ? 0.27 : 0.32);
    l.buttonOver = l.dark ? blend(l.window, l.text, 0.115) : QColor(Qt::white);
    l.field = p.color(QPalette::Base);
    l.meter = l.dark ? QColor(0x5b, 0x93, 0xff) : l.accent;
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
// The keyboard's focus is the text's colour round a button, never {mark}: that is what is chosen.
inline QString sheet(const Look &l)
{
    // {name}: a colour; {n}: a measure of the design
    QString s = QStringLiteral(R"(
QPushButton[shell="main"], QPushButton[shell="hero"] { background: {accent}; color: white; border: 1px solid {accent}; border-radius: 6px; padding: 0 {16}px; min-height: {40}px; font-weight: 500; }
QPushButton[shell="hero"] { padding: 0 {24}px; min-height: {46}px; font-size: {17}px; font-weight: 600; }
QPushButton[shell="main"]:hover, QPushButton[shell="hero"]:hover { background: {accentOver}; border-color: {accentOver}; }
QPushButton[shell="main"]:focus, QPushButton[shell="hero"]:focus { border-color: {text}; }
QPushButton[shell="main"]:disabled, QPushButton[shell="hero"]:disabled { background: {line}; border-color: {line}; color: {softer}; }
QPushButton[shell="plain"], QToolButton[shell="plain"] { background: {button}; color: {text}; border: 1px solid {buttonLine}; border-radius: 6px; padding: 0 {16}px; min-height: {40}px; font-weight: 500; }
QPushButton[shell="plain"]:hover, QToolButton[shell="plain"]:hover { background: {buttonOver}; }
QPushButton[shell="plain"]:checked, QToolButton[shell="plain"]:checked { background: {picked}; border-color: {accent}; }
QPushButton[shell="plain"]:focus, QToolButton[shell="plain"]:focus { border-color: {text}; }
QPushButton[shell="plain"]:disabled, QToolButton[shell="plain"]:disabled { color: {softer}; border-color: {line}; background: transparent; }
QToolButton[shell="plain"]::menu-indicator, QPushButton[shell="plain"]::menu-indicator { image: none; width: 0; }
QPushButton[shell="ghost"], QToolButton[shell="ghost"] { background: transparent; color: {text}; border: 1px solid transparent; border-radius: 6px; padding: 0 {16}px; min-height: {40}px; font-weight: 500; text-align: left; }
QPushButton[shell="ghost"]:hover, QToolButton[shell="ghost"]:hover { background: {buttonOver}; }
QPushButton[shell="ghost"]:checked, QToolButton[shell="ghost"]:checked { background: {picked}; border-color: {accent}; }
QPushButton[shell="ghost"]:focus, QToolButton[shell="ghost"]:focus { border-color: {text}; }
QPushButton[shell="ghost"]:disabled, QToolButton[shell="ghost"]:disabled { color: {softer}; }
QToolButton[shell="ghost"]::menu-indicator { image: none; width: 0; }
QPushButton[shell="chip"] { background: transparent; color: {text}; border: 1px solid {buttonLine}; border-radius: {17}px; padding: 0 {13}px; min-height: {32}px; font-weight: 500; }
QPushButton[shell="chip"]:hover { border-color: {mark}; }
QPushButton[shell="chip"]:checked { background: {picked}; border-color: {mark}; }
QPushButton[shell="chip"]:focus { border-color: {text}; }
QPushButton[shell="chip"]:disabled { color: {softer}; border-color: {line}; }
QPushButton[shell="bar"] { background: transparent; color: {text}; border: 1px solid transparent; border-radius: 6px; padding: 0 {10}px; min-height: {30}px; font-weight: 500; }
QPushButton[shell="bar"]:hover { background: {buttonOver}; }
QPushButton[shell="bar"]:focus { border-color: {text}; }
QPushButton[shell="small"] { background: {button}; color: {link}; border: 1px solid {line}; border-radius: 6px; padding: 0 {10}px; min-height: {28}px; }
QPushButton[shell="small"]:hover { background: {buttonOver}; }
QPushButton[shell="small"]:focus { border-color: {text}; }
QPushButton[shell="link"] { background: transparent; color: {link}; border: 0; padding: 4px 0; text-align: left; font-weight: 500; }
QPushButton[shell="link"]:hover, QPushButton[shell="link"]:focus { text-decoration: underline; }
QPushButton[shell="notelink"] { background: transparent; color: {noteTitle}; border: 0; padding: 6px 0; font-weight: 500; }
QPushButton[shell="notelink"]:hover, QPushButton[shell="notelink"]:focus { text-decoration: underline; }
QLineEdit[shell="find"] { background: {field}; color: {text}; border: 1px solid {buttonLine}; border-radius: 6px; padding: 0 {10}px; min-height: {40}px; selection-background-color: {accent}; }
QLineEdit[shell="find"]:focus { border-color: {mark}; }
QLineEdit[shell="find"]:disabled { color: {softer}; border-color: {line}; }
QSpinBox[shell="find"] { background: {field}; color: {text}; border: 1px solid {buttonLine}; border-radius: 6px; padding: 0 {6}px 0 {10}px; min-height: {40}px; }
QSpinBox[shell="find"]:focus { border-color: {mark}; }
QSpinBox[shell="find"]::up-button, QSpinBox[shell="find"]::down-button { width: 0; border: 0; }
QCheckBox[shell="check"] { spacing: {10}px; color: {text}; }
QFrame#shellCard { background: {card}; border: 1px solid {line}; border-radius: 8px; }
QFrame#shellNote { background: {noteBack}; border: 1px solid {noteLine}; border-radius: 8px; }
QFrame#shellBad { background: {badBack}; border: 1px solid {badLine}; border-radius: 8px; }
QFrame#shellBad QPushButton[shell="notelink"] { color: {badText}; }
QPushButton[shell="bad"] { background: transparent; color: {text}; border: 1px solid {badLine}; border-radius: 6px; padding: 0 {12}px; min-height: {34}px; }
QPushButton[shell="bad"]:hover, QPushButton[shell="bad"]:focus { border-color: {badText}; }
)");
    const std::pair<const char *, QColor> colours[] = {
        {"accentOver", l.accentOver}, {"accent", l.accent}, {"line", l.line}, {"softer", l.softer}, {"text", l.text}, {"buttonLine", l.buttonLine},
        {"buttonOver", l.buttonOver}, {"button", l.button}, {"mark", l.mark}, {"picked", l.picked}, {"link", l.link}, {"noteTitle", l.noteTitle},
        {"field", l.field}, {"card", l.card}, {"noteBack", l.noteBack}, {"noteLine", l.noteLine}, {"badBack", l.badBack}, {"badLine", l.badLine}, {"badText", l.badText}};
    for (const auto &[name, c] : colours)
        s.replace('{' + QLatin1String(name) + '}', c.name());
    static const QRegularExpression measure(QStringLiteral("\\{(\\d+)\\}"));
    for (QRegularExpressionMatch m = measure.match(s); m.hasMatch(); m = measure.match(s, m.capturedStart()))
        s.replace(m.capturedStart(), m.capturedLength(), QString::number(l.px(m.captured(1).toInt())));
    return s;
}

// ---------------------------------------------------------------------------------------------
// The pictures: a machine that shows no screen has a picture of its own colours

inline int artOf(const QString &id)
{
    uint n = 0;
    for (const QChar c : id)
        n = n * 31 + c.unicode();
    return int(n % 4);
}

inline void paintArt(QPainter *p, const QRectF &r, int which, double radius)
{
    static const QRgb sets[4][5] = {{0x1b2a5c, 0x5b8cff, 0xb06bff, 0x3a3fb8, 0x161d45}, {0x0f3b3f, 0x36d6a8, 0x3a8dff, 0x176f74, 0x0b2a30},
                                    {0x4a1f2e, 0xffb25b, 0xf0567a, 0x8e2f5c, 0x2b1226}, {0x2a1b4f, 0xc58bff, 0x5b6cff, 0x5a2fa6, 0x1a1036}};
    const QRgb *c = sets[qBound(0, which, 3)];
    p->save();
    p->setRenderHint(QPainter::Antialiasing);
    QPainterPath clip;
    clip.addRoundedRect(r, radius, radius);
    p->setClipPath(clip, Qt::IntersectClip);
    p->fillRect(r, QColor(c[0]));
    // (drawn on 640 x 400, filling the box)
    const double k = qMax(r.width() / 640, r.height() / 400);
    p->translate(r.center().x() - 320 * k, r.center().y() - 200 * k);
    p->scale(k, k);
    p->setPen(Qt::NoPen);
    const auto wave = [p](double y0, QPointF a, QPointF b, QPointF to, QPointF b2, QPointF end, const QBrush &brush) {
        QPainterPath w(QPointF(0, y0));
        w.cubicTo(a, b, to);
        w.cubicTo(2 * to - b, b2, end);      // (smooth: the first handle mirrors the last)
        w.lineTo(640, 400);
        w.lineTo(0, 400);
        w.closeSubpath();
        p->fillPath(w, brush);
    };
    QLinearGradient g(0, 90, 640, 400);
    g.setColorAt(0, QColor(c[1]));
    g.setColorAt(1, QColor(c[2]));
    wave(210, {120, 90}, {230, 120}, {340, 190}, {540, 250}, {640, 90}, g);
    QColor third(c[3]);
    third.setAlphaF(0.85f);
    wave(300, {130, 190}, {250, 230}, {370, 290}, {560, 330}, {640, 210}, third);
    wave(370, {150, 290}, {290, 320}, {410, 360}, {580, 380}, {640, 320}, QColor(c[4]));
    p->restore();
}

// The line drawings on the buttons (on a grid of 24)
inline QIcon glyph(const char *name, const QColor &c, int size)
{
    QIcon icon;
    for (int k : {1, 2, 3}) {
        QPixmap pm(size * k, size * k);
        pm.fill(Qt::transparent);
        QPainter p(&pm);
        p.setRenderHint(QPainter::Antialiasing);
        p.scale(size * k / 24.0, size * k / 24.0);
        p.setPen(QPen(c, 2, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
        const QByteArray n(name);
        if (n == "play") {
            p.drawPolygon(QPolygonF{{7, 4}, {7, 20}, {20, 12}});
        } else if (n == "screen") {
            p.drawRoundedRect(QRectF(3, 4, 18, 12), 1.5, 1.5);
            p.drawLine(QPointF(8, 20), QPointF(16, 20));
            p.drawLine(QPointF(12, 16), QPointF(12, 20));
        } else if (n == "home") {
            p.drawPolygon(QPolygonF{{4, 11}, {12, 4}, {20, 11}, {20, 20}, {4, 20}});
        } else if (n == "code") {
            p.drawPolyline(QPolygonF{{8, 7}, {3, 12}, {8, 17}});
            p.drawPolyline(QPolygonF{{16, 7}, {21, 12}, {16, 17}});
            p.drawLine(QPointF(13.5, 4), QPointF(10.5, 20));
        } else if (n == "chip") {
            p.drawRect(QRectF(7, 7, 10, 10));
            for (double x : {10.0, 14.0}) {
                p.drawLine(QPointF(x, 3), QPointF(x, 7));
                p.drawLine(QPointF(x, 17), QPointF(x, 21));
                p.drawLine(QPointF(3, x), QPointF(7, x));
                p.drawLine(QPointF(17, x), QPointF(21, x));
            }
        } else if (n == "bug") {
            p.drawRoundedRect(QRectF(8, 7, 8, 13), 4, 4);
            p.drawLine(QPointF(12, 11), QPointF(12, 20));
            for (double y : {10.0, 14.0, 18.0}) {
                p.drawLine(QPointF(4, y), QPointF(8, y));
                p.drawLine(QPointF(16, y), QPointF(20, y));
            }
            p.drawLine(QPointF(9, 7), QPointF(7, 4));
            p.drawLine(QPointF(15, 7), QPointF(17, 4));
        } else if (n == "gear") {
            p.drawLine(QPointF(4, 8), QPointF(20, 8));
            p.drawLine(QPointF(4, 16), QPointF(20, 16));
            p.setBrush(c);
            p.drawEllipse(QPointF(15, 8), 2, 2);
            p.drawEllipse(QPointF(9, 16), 2, 2);
        } else if (n == "full") {
            p.drawPolyline(QPolygonF{{4, 9}, {4, 4}, {9, 4}});
            p.drawPolyline(QPolygonF{{15, 4}, {20, 4}, {20, 9}});
            p.drawPolyline(QPolygonF{{20, 15}, {20, 20}, {15, 20}});
            p.drawPolyline(QPolygonF{{9, 20}, {4, 20}, {4, 15}});
        } else if (n == "power") {
            p.drawArc(QRectF(5, 6, 14, 14), 125 * 16, 290 * 16);
            p.drawLine(QPointF(12, 3), QPointF(12, 11));
        } else if (n == "panes") {
            p.drawRoundedRect(QRectF(3, 4, 18, 16), 1.5, 1.5);
            p.drawLine(QPointF(14, 4), QPointF(14, 20));
            p.drawLine(QPointF(3, 13), QPointF(14, 13));
        } else if (n == "sliders") {
            p.drawLine(QPointF(3, 8), QPointF(12, 8));
            p.drawLine(QPointF(18, 8), QPointF(21, 8));
            p.drawEllipse(QPointF(15, 8), 2.5, 2.5);
            p.drawLine(QPointF(3, 16), QPointF(6, 16));
            p.drawLine(QPointF(12, 16), QPointF(21, 16));
            p.drawEllipse(QPointF(9, 16), 2.5, 2.5);
        } else if (n == "menu") {
            for (double y : {7.0, 12.0, 17.0})
                p.drawLine(QPointF(4, y), QPointF(20, y));
        } else if (n == "more") {
            p.setBrush(c);
            p.setPen(Qt::NoPen);
            for (double x : {5.0, 12.0, 19.0})
                p.drawEllipse(QPointF(x, 12), 1.9, 1.9);
        } else if (n == "down") {
            p.drawPolyline(QPolygonF{{7, 10}, {12, 15}, {17, 10}});
        } else if (n == "close") {
            p.drawLine(QPointF(6, 6), QPointF(18, 18));
            p.drawLine(QPointF(18, 6), QPointF(6, 18));
        } else if (n == "out") {
            p.drawPolyline(QPolygonF{{10, 5}, {5, 5}, {5, 19}, {19, 19}, {19, 14}});
            p.drawPolyline(QPolygonF{{14, 4}, {20, 4}, {20, 10}});
            p.drawLine(QPointF(20, 4), QPointF(12, 12));
        } else if (n == "in") {
            p.drawRoundedRect(QRectF(3, 4, 18, 16), 1.5, 1.5);
            p.drawLine(QPointF(14, 4), QPointF(14, 20));
        }
        p.end();
        pm.setDevicePixelRatio(k);
        icon.addPixmap(pm);
    }
    return icon;
}

// The same in the text's colour, as it is when painted (the appearance can change while the window is open)
class TextGlyph : public QIconEngine {
public:
    explicit TextGlyph(const char *name) : name(name) {}
    void paint(QPainter *p, const QRect &r, QIcon::Mode mode, QIcon::State) override
    {
        const Look l = look();
        glyph(name, mode == QIcon::Disabled ? l.softer : l.text, qMin(r.width(), r.height())).paint(p, r);
    }
    QPixmap pixmap(const QSize &size, QIcon::Mode mode, QIcon::State state) override
    {
        QPixmap pm(size);
        pm.fill(Qt::transparent);
        QPainter p(&pm);
        paint(&p, QRect(QPoint(), size), mode, state);
        return pm;
    }
    QIconEngine *clone() const override { return new TextGlyph(name); }

private:
    const char *name;
};
inline QIcon glyph(const char *name) { return QIcon(new TextGlyph(name)); }

// A line between two rows
class Rule : public QWidget {
public:
    Rule() { setFixedHeight(1); }

protected:
    void paintEvent(QPaintEvent *) override
    {
        const Look l = look();
        QPainter(this).fillRect(rect(), blend(l.window, l.line, 0.6));
    }
};

// How much of something is taken: a bar
class Meter : public QWidget
{
public:
    Meter() { setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Fixed); }
    void set(double part) { of = qBound(0.0, part, 1.0); update(); }
    QSize sizeHint() const override { return QSize(60, look().px(8)); }

protected:
    void paintEvent(QPaintEvent *) override
    {
        const Look l = look();
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        p.setPen(Qt::NoPen);
        const QRectF r = rect();
        QPainterPath whole;
        whole.addRoundedRect(r, r.height() / 2, r.height() / 2);
        p.fillPath(whole, l.line);
        if (of > 0) {
            QPainterPath part;
            part.addRoundedRect(QRectF(0, 0, qMax(r.height(), r.width() * of), r.height()), r.height() / 2, r.height() / 2);
            p.fillPath(part.intersected(whole), l.meter);
        }
    }

private:
    double of = 0;
};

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
        st.more = at.isEmpty() ? QObject::tr("RAM and device state saved")
                               : QObject::tr("Suspended %1, saved state %2").arg(at, human(saved["bytes"].toDouble()));
        return st;
    }
    if (state == "suspended" || state == "resuming") {
        st.kind = State::Wait;
        st.on = state == "resuming";
        st.pill = QObject::tr("Resuming");
        st.words = QObject::tr("resuming");
        st.now = QObject::tr("Resuming");
        st.more = QObject::tr("Restoring RAM and device state");
        return st;
    }
    if (state == "suspending") {
        st.kind = State::Wait;
        st.on = true;
        st.pill = QObject::tr("Suspending");
        st.words = QObject::tr("suspending");
        st.now = QObject::tr("Suspending");
        st.more = QObject::tr("Saving RAM and device state");
        return st;
    }
    if (state.isEmpty() || state == "off") {
        if (starting) {
            st.kind = State::Wait;
            st.pill = QObject::tr("Starting");
            st.words = QObject::tr("starting");
            st.now = QObject::tr("Starting");
            st.more = QObject::tr("Waiting for QEMU");
            // (a PCI device is bound to vfio-pci first: polkit asks for that, and no QEMU runs before it is answered)
            if (!status["pci"].toArray().isEmpty()) {
                st.pill = QObject::tr("Waiting for authorization");
                st.now = QObject::tr("Waiting for authorization");
                st.more = QObject::tr("Attaching PCI devices requires administrator privileges");
            }
        } else {
            st.pill = QObject::tr("Powered off");
            st.words = QObject::tr("powered off");
            st.now = QObject::tr("Powered off");
            const QString last = whenShort(status["started"].toDouble());
            st.more = status.isEmpty() ? QString() : last.isEmpty() ? QObject::tr("Never powered on") : QObject::tr("Last power-on: %1").arg(last);
        }
        return st;
    }
    st.on = true;
    const QString since = whenShort(run["started"].toDouble(status["started"].toDouble()));
    st.more = since.isEmpty() ? QString() : QObject::tr("Powered on: %1").arg(since);
    const bool panic = run["panic"].isObject();
    if (state == "panicked") {
        st.kind = State::Trouble;
        st.pill = QObject::tr("Kernel panic");
        st.words = QObject::tr("kernel panic");
        st.now = QObject::tr("Kernel panic");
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
enum Role { IdRole = Qt::UserRole, StateRole, NameRole, WhatRole, WordsRole, KindRole, HeadRole };      // (HeadRole: a heading of the list, no machine)

class RowPainter : public QStyledItemDelegate
{
public:
    using QStyledItemDelegate::QStyledItemDelegate;
    QSize sizeHint(const QStyleOptionViewItem &o, const QModelIndex &i) const override
    {
        const Look l = look();
        if (i.data(HeadRole).isValid())
            return QSize(100, o.fontMetrics.height() + l.px(i.row() ? 16 : 6));
        return QSize(100, qMax(l.px(62), 2 * o.fontMetrics.height() + l.px(14)) + 4);
    }
    void paint(QPainter *p, const QStyleOptionViewItem &o, const QModelIndex &i) const override
    {
        const Look l = look();
        p->save();
        p->setRenderHint(QPainter::Antialiasing);
        QFont small = o.font;
        small.setPixelSize(l.small());
        if (i.data(HeadRole).isValid()) {
            p->setFont(small);
            p->setPen(l.soft);
            p->drawText(o.rect.adjusted(l.px(8), 0, 0, -l.px(4)), Qt::AlignLeft | Qt::AlignBottom, i.data(HeadRole).toString());
            p->restore();
            return;
        }
        const QRectF r = QRectF(o.rect).adjusted(0, 1, -2, -3);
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
        const QRectF pic(r.left() + l.px(9), r.center().y() - l.px(42) / 2.0, l.px(64), l.px(42));
        paintArt(p, pic, artOf(i.data(IdRole).toString()), 5);
        const int x = int(pic.right()) + l.px(12), w = int(r.right()) - x - l.px(8);
        const int h1 = o.fontMetrics.height(), h2 = QFontMetrics(small).height();
        const int top = int(r.top() + (r.height() - h1 - h2 - 2) / 2);
        QFont name = o.font;
        name.setWeight(QFont::DemiBold);
        p->setFont(name);
        p->setPen(l.text);
        p->drawText(QRect(x, top, w, h1), Qt::AlignLeft | Qt::AlignVCenter, QFontMetrics(name).elidedText(i.data(NameRole).toString(), Qt::ElideRight, w));
        // (the state is the heading's; one that the heading does not say - paused, a kernel panic - is said here)
        p->setFont(small);
        p->setPen(kind == State::Trouble ? l.badText : kind == State::Wait ? l.waitText : l.soft);
        const QString words = kind == State::Trouble || kind == State::Wait ? i.data(WordsRole).toString() : i.data(WhatRole).toString();
        p->drawText(QRect(x, top + h1 + 2, w, h2), Qt::AlignLeft | Qt::AlignVCenter, QFontMetrics(small).elidedText(words, Qt::ElideRight, w));
        p->restore();
    }
};

// "12 GB RAM, 8 vCPUs"; memory as the setting has it: "12G", "1536M"
inline double gigabytes(const QString &memory)
{
    static const QRegularExpression re(QStringLiteral("^\\s*(\\d+(?:\\.\\d+)?)\\s*([KMGT]?)i?B?\\s*$"), QRegularExpression::CaseInsensitiveOption);
    const QRegularExpressionMatch m = re.match(memory);
    if (!m.hasMatch())
        return 0;
    const QString u = m.captured(2).toUpper();
    return m.captured(1).toDouble() * (u == "K" ? 1 / 1048576.0 : u == "M" || u.isEmpty() ? 1 / 1024.0 : u == "T" ? 1024.0 : 1.0);
}
inline QString gbWords(double gb)
{
    return gb > 0 && gb < 1 ? QObject::tr("%1 MB").arg(qRound(gb * 1024)) : QObject::tr("%1 GB").arg(QLocale().toString(gb, 'f', std::abs(gb - std::round(gb)) < 0.05 ? 0 : 1));
}
inline QString hardware(const QString &memory, const QString &cpus)
{
    QStringList w;
    if (!memory.isEmpty())
        w << QObject::tr("%1 RAM").arg(gbWords(gigabytes(memory)));
    if (!cpus.isEmpty())
        w << (cpus == "1" ? QObject::tr("1 vCPU") : QObject::tr("%1 vCPUs").arg(cpus));
    return w.join(QStringLiteral(", "));
}

// The host: RAM the running machines have, and the free space where the machines are
class HostMeters : public QWidget
{
public:
    HostMeters()
    {
        const Look l = look();
        auto *v = new QVBoxLayout(this);
        v->setContentsMargins(l.px(8), 0, l.px(8), l.px(6));
        v->setSpacing(l.px(7));
        auto *rule = new QFrame;
        rule->setFixedHeight(1);
        rule->setStyleSheet(QStringLiteral("background: %1;").arg(l.line.name()));
        v->addWidget(rule);
        v->addSpacing(l.px(6));
        auto *t = new QLabel(tr("Host"));
        QFont f = font();
        f.setPixelSize(l.small());
        setFont(f);
        QFont tf = f;
        tf.setWeight(QFont::DemiBold);
        t->setFont(tf);
        v->addWidget(t);
        row(v, tr("RAM allocated"), &ram, &ramBar);
        v->addSpacing(l.px(4));
        row(v, tr("Disk"), &disk, &diskBar);
    }
    void setAllocated(double gb)
    {
        allocated = gb;
        follow();
    }
    void setFolder(const QString &path)
    {
        folder = path;
        follow();
    }
    // the host's RAM in GiB
    static double hostRam()
    {
        static const double gb = [] {
            QFile f(QStringLiteral("/proc/meminfo"));
            const QByteArray all = f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
            const qsizetype at = all.indexOf("MemTotal:");
            return at < 0 ? 0.0 : all.mid(at + 9).simplified().split(' ').value(0).toDouble() / 1048576.0;
        }();
        return gb;
    }
    void follow()
    {
        const double all = hostRam();
        ram->setText(all > 0 ? tr("%1 of %2 GB").arg(QLocale().toString(allocated, 'f', std::abs(allocated - std::round(allocated)) < 0.05 ? 0 : 1)).arg(qRound(all)) : gbWords(allocated));
        ramBar->set(all > 0 ? allocated / all : 0);
        const QStorageInfo s(folder);
        if (!folder.isEmpty() && s.isValid() && s.bytesTotal() > 0) {
            disk->setText(tr("%1 GB free").arg(qRound(s.bytesAvailable() / 1073741824.0)));
            diskBar->set(1 - double(s.bytesAvailable()) / double(s.bytesTotal()));
        } else {
            disk->setText(QString());
            diskBar->set(0);
        }
    }

private:
    void row(QVBoxLayout *v, const QString &name, QLabel **value, Meter **bar)
    {
        auto *h = new QHBoxLayout;
        h->addWidget(new QLabel(name));
        h->addStretch(1);
        *value = new QLabel;
        QPalette p = (*value)->palette();
        p.setColor(QPalette::WindowText, look().soft);
        (*value)->setPalette(p);
        h->addWidget(*value);
        v->addLayout(h);
        v->addWidget(*bar = new Meter);
    }
    QLabel *ram, *disk;
    Meter *ramBar, *diskBar;
    double allocated = 0;
    QString folder;
};

// The left side: the filter, New, the machines by state and name, and the host
class MachineSide : public QWidget
{
public:
    QLineEdit *filter;
    QListWidget *list;
    QVBoxLayout *foot;      // under the list: what the launcher has to say whatever machine is marked (set-up running)
    HostMeters *host;
    QToolButton *program;   // the program's own menu (the caller gives it one)

    explicit MachineSide(QAction *newAct)
    {
        const Look l = look();
        setAutoFillBackground(true);
        QPalette pal = palette();
        pal.setColor(QPalette::Window, l.side);
        setPalette(pal);
        setStyleSheet(sheet(l));
        auto *v = new QVBoxLayout(this);
        v->setContentsMargins(12, 16, 12, 8);
        v->setSpacing(l.px(10));
        auto *top = new QHBoxLayout;
        top->setSpacing(8);
        filter = new QLineEdit;
        filter->setProperty("shell", "find");
        filter->setPlaceholderText(tr("Filter VMs"));
        filter->setAccessibleName(tr("Filter VMs"));
        filter->setClearButtonEnabled(true);
        top->addWidget(filter, 1);
        auto *add = new QPushButton(tr("New"));
        add->setProperty("shell", "main");
        add->setToolTip(newAct->toolTip());
        add->setCursor(Qt::PointingHandCursor);
        connect(add, &QPushButton::clicked, newAct, &QAction::trigger);
        top->addWidget(add);
        program = new QToolButton;
        program->setProperty("shell", "ghost");
        program->setIcon(glyph("menu"));
        program->setIconSize(QSize(l.px(20), l.px(20)));
        program->setStyleSheet(QStringLiteral("QToolButton { padding: 0 %1px; }").arg(l.px(6)));
        program->setPopupMode(QToolButton::InstantPopup);
        program->setToolTip(tr("Menu"));
        program->setAccessibleName(tr("Menu"));
        top->addWidget(program);
        v->addLayout(top);
        list = new QListWidget;
        list->setFrameShape(QFrame::NoFrame);
        list->setItemDelegate(new RowPainter(list));
        list->setMouseTracking(true);
        list->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        list->setVerticalScrollMode(QAbstractItemView::ScrollPerPixel);
        list->setAccessibleName(tr("Virtual machines"));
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
        host = new HostMeters;
        v->addWidget(host);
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

    QStringList names() const
    {
        QStringList n;
        for (int i = 0; i < list->count(); i++)
            if (!list->item(i)->data(IdRole).toString().isEmpty())
                n << list->item(i)->data(NameRole).toString();
        return n;
    }

    // The machines as the library lists them: under a heading for each state (running, suspended, powered
    // off), by name. Rows are made again only when their order changed; the marked machine stays marked
    // (`keep`). Signals are not sent: the caller reads currentId() afterwards. Returns how many run.
    int setMachines(const QJsonArray &ms, const QString &startingId, const QString &keep)
    {
        struct One { QJsonObject m; State st; int group; };
        QList<One> all;
        double ram = 0;
        int running = 0;
        for (const auto &v : ms) {
            const QJsonObject m = v.toObject();
            const QString id = m["id"].toString(), state = m["state"].toString();
            // (what was said of the marked one from its status - a panic the guest went on after - holds while its state is the same)
            const bool told = said.contains(id) && said[id].first == state && id != startingId;
            if (!told)
                said.remove(id);
            const State st = told ? said[id].second : describe(state, QJsonObject(), id == startingId);
            running += st.on;
            if (st.on)
                ram += gigabytes(m["memory"].toString());
            all << One{m, st, st.on || st.kind != State::Off ? 0 : st.suspended ? 1 : 2};
        }
        host->setAllocated(ram);
        std::stable_sort(all.begin(), all.end(), [](const One &a, const One &b) {
            return a.group != b.group ? a.group < b.group : QString::localeAwareCompare(a.m["name"].toString().toLower(), b.m["name"].toString().toLower()) < 0;
        });
        const QString heads[] = {tr("Running"), tr("Suspended"), tr("Powered off")};
        QStringList order;      // (a heading: its place among the three)
        for (int i = 0; i < all.size(); i++) {
            if (!i || all[i].group != all[i - 1].group)
                order << QStringLiteral("#%1").arg(all[i].group);
            order << all[i].m["id"].toString();
        }
        QSignalBlocker block(list);
        const int at = list->verticalScrollBar()->value();
        const bool same = order == shown;
        if (!same) {
            list->clear();
            shown = order;
            for (int k = 0; k < order.size(); k++) {
                auto *it = new QListWidgetItem(list);
                if (order[k].startsWith('#')) {
                    it->setData(HeadRole, heads[order[k].mid(1).toInt()]);
                    it->setData(Qt::AccessibleTextRole, it->data(HeadRole));
                    it->setFlags(Qt::NoItemFlags);
                }
            }
        }
        int row = -1, first = -1;
        for (int i = 0, k = 0; k < order.size(); k++) {
            if (order[k].startsWith('#'))
                continue;
            const One &o = all[i++];
            QListWidgetItem *it = list->item(k);
            const QString id = o.m["id"].toString();
            set(it, IdRole, id);
            set(it, StateRole, o.m["state"].toString());
            set(it, NameRole, o.m["name"].toString());
            const QString what = hardware(o.m["memory"].toString(), o.m["cpus"].toString());
            set(it, WhatRole, what);
            set(it, KindRole, int(o.st.kind));
            set(it, WordsRole, o.st.pill);
            it->setData(Qt::AccessibleTextRole, QStringLiteral("%1, %2, %3").arg(o.m["name"].toString(), what, o.st.pill));
            const QString mac = o.m["macos"].toObject()["label"].toString();
            it->setToolTip(mac.isEmpty() ? o.m["name"].toString() : o.m["name"].toString() + '\n' + mac);
            if (first < 0)
                first = k;
            if (id == keep)
                row = k;
        }
        list->setCurrentRow(row >= 0 ? row : first);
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
                set(list->item(i), WordsRole, st.pill);
            }
    }

    // Only the machines whose name has the field's text, and the headings that have one
    void applyFilter()
    {
        const QString want = filter->text().trimmed();
        int seen = 0, under = 0;
        QListWidgetItem *head = nullptr;
        for (int i = 0; i < list->count(); i++) {
            QListWidgetItem *it = list->item(i);
            if (it->data(HeadRole).isValid()) {
                if (head)
                    head->setHidden(!under);
                head = it;
                under = 0;
                continue;
            }
            const bool hide = !want.isEmpty() && !it->data(NameRole).toString().contains(want, Qt::CaseInsensitive);
            it->setHidden(hide);
            seen += !hide;
            under += !hide;
        }
        if (head)
            head->setHidden(!under);
        none->setText(list->count() ? tr("No matching VM.") : tr("No virtual machines."));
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
    QMenu *menu;        // behind "...": the caller fills it

    // start: powers it on or resumes it; open: its console window. Which of the two is the main button
    // follows from the machine's state; the rest is in the menu.
    MachineHeader(QAction *start, QAction *open) : startAct(start), openAct(open)
    {
        const Look l = look();
        setStyleSheet(sheet(l));
        auto *h = new QHBoxLayout(this);
        h->setContentsMargins(l.px(28), l.px(20), l.px(28), l.px(8));
        h->setSpacing(l.px(10));
        auto *v = new QVBoxLayout;
        v->setSpacing(l.px(8));
        name = new OneLine;
        QFont f = font();
        f.setPixelSize(l.px(28));
        f.setWeight(QFont::Bold);
        name->setFont(f);
        v->addWidget(name);
        auto *row = new QHBoxLayout;
        row->setSpacing(l.px(10));
        pill = new QLabel;
        pill->setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Fixed);
        row->addWidget(pill);
        sub = new OneLine;
        sub->setColor(l.soft);
        row->addWidget(sub, 1);
        v->addLayout(row);
        h->addLayout(v, 1);
        auto *more = new QToolButton;
        more->setProperty("shell", "plain");
        more->setIcon(glyph("more"));
        more->setIconSize(QSize(l.px(20), l.px(20)));
        more->setAccessibleName(tr("More actions"));
        more->setToolTip(tr("More actions"));
        more->setPopupMode(QToolButton::InstantPopup);
        menu = new QMenu(more);
        more->setMenu(menu);
        h->addWidget(more, 0, Qt::AlignVCenter);
        // off: Open console beside Start (the firmware's messages of the last run, the panes); on: Open console alone
        openPlain = button(openAct, "plain", nullptr);
        h->addWidget(openPlain, 0, Qt::AlignVCenter);
        for (QWidget *w : {static_cast<QWidget *>(more), static_cast<QWidget *>(openPlain)})
            w->setFixedHeight(l.px(48));
        startB = button(startAct, "hero", "play");
        h->addWidget(startB, 0, Qt::AlignVCenter);
        openMain = button(openAct, "hero", "screen");
        h->addWidget(openMain, 0, Qt::AlignVCenter);
        for (QAction *a : {startAct, openAct})
            connect(a, &QAction::changed, this, [this] { follow(); });
        follow();
    }

    // what: "Guest OS: macOS 27.3 (26C62)"; whole: its tip
    void show(const QString &title, const State &st, const QString &what, const QString &whole)
    {
        const Look l = look();
        name->setText(title);
        const QColor back = pillBack(l, st.kind), text = pillText(l, st.kind);
        const QString css = QStringLiteral("background: %1; color: %2; border-radius: %4px; padding: %5px %6px; font-size: %3px; font-weight: 600;")
                                .arg(back.name(), text.name()).arg(l.px(13)).arg(l.px(11)).arg(l.px(2)).arg(l.px(12));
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
    QPushButton *button(QAction *a, const char *kind, const char *icon)
    {
        const Look l = look();
        auto *b = new QPushButton;
        b->setProperty("shell", kind);
        b->setCursor(Qt::PointingHandCursor);
        if (icon) {
            b->setIcon(glyph(icon, Qt::white, l.px(20)));
            b->setIconSize(QSize(l.px(20), l.px(20)));
        }
        connect(b, &QPushButton::clicked, a, &QAction::trigger);
        return b;
    }
    void follow()
    {
        for (auto [b, a] : {std::pair<QPushButton *, QAction *>{startB, startAct}, {openMain, openAct}, {openPlain, openAct}}) {
            b->setText(QString(a->text()).remove('&'));
            b->setToolTip(a->toolTip());
            b->setEnabled(a->isEnabled());
        }
        startB->setVisible(!on);
        openPlain->setVisible(!on);
        openMain->setVisible(on);
    }
    QAction *startAct, *openAct;
    OneLine *name, *sub;
    QLabel *pill;
    QPushButton *startB, *openMain, *openPlain;
    bool on = false;
};

// The tab row under the header: words with a line under the one in front
// (bars: the selector of the tab bars meant, e.g. "#shellTabs > QTabBar")
inline QString tabSheet(const Look &l, const QString &bars)
{
    return QStringLiteral(
        "%1::tab { background: transparent; color: %2; border: 0; border-bottom: 3px solid transparent; padding: %6px %7px; margin: 0; font-weight: 500; }"
        "%1::tab:hover { color: %3; }"
        "%1::tab:selected { color: %3; border-bottom: 3px solid %4; }"
        "%1::tab:focus { color: %3; border-bottom: 3px solid %5; }"
        "%1::tab:selected:focus { border-bottom: 3px solid %4; }")
        .arg(bars, l.soft.name(), l.text.name(), l.mark.name(), l.line.name()).arg(l.px(10)).arg(l.px(14));
}

inline void styleTabs(QTabWidget *tabs)
{
    const Look l = look();
    tabs->setObjectName(QStringLiteral("shellTabs"));
    tabs->setDocumentMode(true);
    tabs->setStyleSheet(QStringLiteral("#shellTabs::tab-bar { left: %2px; } #shellTabs::pane { border: 0; border-top: 1px solid %1; }").arg(l.line.name()).arg(l.px(14))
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
