// The Laptop page of a machine with laptop mode on: its battery with a level that is dragged, the power
// adapter, the lid, the screen's brightness, the sleep and power buttons, the touchpad, and a few usual
// situations in one click. What is shown is what the machine's run writes down of it (anthem_laptop_json,
// asked eight times a second while the page is in view), so a change made elsewhere - by macOS, by
// `anthem laptop`, in another window - is here at once. What is changed here goes through LaptopLink: one
// command at a time, the newest value of each thing only, and the last one always.
#pragma once
#include "widgets.h"
#include "shell.h"
#include "settings.h"

// The state of one machine's laptop, read and changed. Until a change made here has been answered, its own
// value is the one shown; what is read meanwhile is of before it.
class LaptopLink : public QObject
{
public:
    std::function<void()> onState;          // what there is to show changed
    QString wrong;                          // why the last change failed (empty: it did not)

    LaptopLink(const QString &id, QWidget *of) : QObject(of), id(id.toUtf8()), of(of)
    {
        auto *t = new QTimer(this);
        connect(t, &QTimer::timeout, this, [this] { read(); });
        t->start(125);
        pace.setSingleShot(true);
        connect(&pace, &QTimer::timeout, this, [this] { send(); });
    }

    // as it is to be shown: what was read, and over it what was set here and not answered yet
    QJsonObject state() const
    {
        QJsonObject s = known;
        for (auto i = mine.begin(); i != mine.end(); ++i)
            s[i.key()] = i.value();
        return s;
    }

    void change(const QJsonObject &what)
    {
        for (auto i = what.begin(); i != what.end(); ++i) {
            mine[i.key()] = i.value();
            waiting[i.key()] = i.value();
        }
        say();
        send();
    }
    void press(const QString &button)
    {
        presses << button;
        send();
    }
    // A hand is on it (the charge): its value here stays until the hand lets go
    void hold(const QString &key) { held = key; }
    void letGo()
    {
        const QString key = std::exchange(held, QString());
        if (!waiting.contains(key) && !sending.contains(key) && mine.contains(key)) {
            mine.remove(key);
            say();
        }
    }

private:
    void read()
    {
        if (reading || !sending.isEmpty() || !of->isVisible())
            return;
        reading = true;
        const quint64 before = answers;
        async(this, [id = id] { return take(anthem_laptop_json(id.constData())); }, [this, before](const QJsonObject &r) {
            reading = false;
            // (a change was answered meanwhile: what was read may be of before it)
            if (before != answers || !r["ok"].toBool() || !r["laptop"].isObject())
                return;
            const QJsonObject s = r["laptop"].toObject();
            if (s["running"] != known["running"])
                wrong.clear();
            if (s != known) {
                known = s;
                say();
            }
        });
    }

    void send()
    {
        if (!sending.isEmpty() || pace.isActive() || (waiting.isEmpty() && presses.isEmpty()))
            return;
        sending = std::exchange(waiting, QJsonObject());
        if (!presses.isEmpty())
            sending["press"] = presses.takeFirst();
        const QByteArray j = QJsonDocument(sending).toJson(QJsonDocument::Compact);
        async(this, [id = id, j] { return take(anthem_laptop_set_json(id.constData(), j.constData())); }, [this](const QJsonObject &r) {
            answers++;
            for (const QString &k : sending.keys())
                if (!waiting.contains(k) && k != held)
                    mine.remove(k);
            sending = QJsonObject();
            const bool ok = r["ok"].toBool();
            wrong = ok ? QString() : r["error"].toString(tr("Something went wrong."));
            if (ok)
                known = r["laptop"].toObject();
            else
                presses.clear();
            say();
            pace.start(40);
        });
    }
    void say()
    {
        if (onState)
            onState();
    }

    const QByteArray id;
    QWidget *of;
    QJsonObject known;              // the state as read last
    QJsonObject mine;               // set here: shown over it until answered
    QJsonObject waiting, sending;   // ... not sent yet; sent, not answered yet
    QStringList presses;
    QString held;
    QTimer pace;                    // (at most 25 commands a second)
    quint64 answers = 0;
    bool reading = false;
};

// Something from 0 to 100 % that is dragged: the base of the battery. A click puts it
// there, the arrow keys move it by 1, Page Up and Page Down by 10, the wheel by 2.
class DragBar : public QAbstractSlider
{
public:
    std::function<void(int)> onDrag;        // the hand's value
    std::function<void(bool)> onHand;       // a hand is on it, or no longer

    explicit DragBar(int least) : least(least)
    {
        setRange(0, 100);
        setPageStep(10);
        setFocusPolicy(Qt::StrongFocus);
        setCursor(Qt::PointingHandCursor);
        connect(this, &QAbstractSlider::valueChanged, this, [this](int v) {
            if (v < this->least)
                return setValue(this->least);
            update();
            if (onDrag)
                onDrag(v);
        });
    }
    // the value from outside: nobody is told
    void show(int v)
    {
        QSignalBlocker b(this);
        setValue(v);
        update();
    }
    // for the tests' hand: the point of the widget for a value
    QPointF at(int v) const
    {
        const QRectF t = track();
        return QPointF(t.left() + t.width() * v / 100, t.center().y());
    }

protected:
    virtual QRectF track() const = 0;       // where 0 is at the left, 100 at the right
    void mousePressEvent(QMouseEvent *e) override
    {
        if (e->button() != Qt::LeftButton)
            return;
        setSliderDown(true);
        if (onHand)
            onHand(true);
        follow(e);
    }
    void mouseMoveEvent(QMouseEvent *e) override
    {
        if (isSliderDown())
            follow(e);
    }
    void mouseReleaseEvent(QMouseEvent *e) override
    {
        if (e->button() != Qt::LeftButton || !isSliderDown())
            return;
        follow(e);
        setSliderDown(false);
        if (onHand)
            onHand(false);
    }
    void wheelEvent(QWheelEvent *e) override
    {
        turn += e->angleDelta().y();
        const int notches = turn / 120;
        turn -= notches * 120;
        if (notches)
            setValue(value() + 2 * notches);
        e->accept();
    }
    void focusInEvent(QFocusEvent *) override { update(); }
    void focusOutEvent(QFocusEvent *) override { update(); }
    void changeEvent(QEvent *e) override
    {
        QAbstractSlider::changeEvent(e);
        if (e->type() == QEvent::EnabledChange)
            setCursor(isEnabled() ? Qt::PointingHandCursor : Qt::ArrowCursor);
    }

private:
    void follow(QMouseEvent *e)
    {
        const QRectF t = track();
        setValue(qMax(least, qRound((e->position().x() - t.left()) * 100 / t.width())));
    }
    const int least;
    int turn = 0;
};

// The battery, as a picture: filled as far as it is charged
class BatteryView : public DragBar
{
public:
    BatteryView() : DragBar(0)
    {
        setAccessibleName(tr("Battery charge, in percent"));
        setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Fixed);
        QFont f = font();
        f.setPixelSize(qRound(shell::look().base * 1.7));
        f.setWeight(QFont::DemiBold);
        setFont(f);
    }
    QSize sizeHint() const override { return QSize(300, 92); }
    QSize minimumSizeHint() const override { return QSize(180, 92); }

    void show(int charge, bool in, bool charging, bool low, bool critical)
    {
        this->in = in;
        this->charging = charging;
        this->low = low;
        this->critical = critical;
        setEnabled(in);
        DragBar::show(charge);
    }

protected:
    QRectF track() const override { return body().adjusted(6, 6, -6, -6); }
    void paintEvent(QPaintEvent *) override
    {
        const shell::Look l = shell::look();
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        const QRectF b = body();
        QPen edge(in ? l.softer : shell::blend(l.card, l.text, 0.3), 2);
        if (!in)
            edge.setStyle(Qt::DashLine);
        p.setPen(edge);
        p.setBrush(Qt::NoBrush);
        p.drawRoundedRect(b, 14, 14);
        // its terminal
        p.setPen(Qt::NoPen);
        p.setBrush(edge.color());
        p.drawRoundedRect(QRectF(b.right() + 3, b.center().y() - 12, 5, 24), 2.5, 2.5);
        const QRectF t = track();
        if (in) {
            p.save();
            QPainterPath inside;
            inside.addRoundedRect(t, 9, 9);
            p.setClipPath(inside);
            p.fillRect(t, shell::blend(l.card, l.text, 0.07));
            const QColor fill = critical ? l.dotBad : low ? l.dotWait : charging ? l.dotOn : l.mark;
            p.fillRect(QRectF(t.left(), t.top(), t.width() * value() / 100, t.height()), shell::blend(l.card, fill, l.dark ? 0.62 : 0.55));
            p.restore();
        }
        const QString words = in ? tr("%1 %").arg(value()) : tr("Taken out");
        const double bolt = in && charging ? 20 : 0, w = fontMetrics().horizontalAdvance(words), x = b.center().x() - (w + bolt) / 2;
        p.setPen(in ? l.text : l.softer);
        p.drawText(QRectF(x + bolt, b.top(), w + 4, b.height()), Qt::AlignLeft | Qt::AlignVCenter, words);
        if (bolt > 0) {
            const QPointF o(x, b.center().y() - 11);
            QPolygonF z;
            for (const QPointF &q : {QPointF(8, 0), QPointF(0, 12.5), QPointF(5.5, 12.5), QPointF(4, 22), QPointF(13, 8.5), QPointF(7, 8.5)})
                z << o + q;
            p.setPen(Qt::NoPen);
            p.setBrush(l.text);
            p.drawPolygon(z);
        }
        if (hasFocus()) {
            p.setPen(QPen(l.mark, 1.5));
            p.setBrush(Qt::NoBrush);
            p.drawRoundedRect(b.adjusted(-3.5, -3.5, 3.5, 3.5), 17, 17);
        }
    }

private:
    QRectF body() const { return QRectF(5, 5, qMin(width(), 460) - 18, height() - 10); }
    bool in = true, charging = false, low = false, critical = false;
};

// The screen's brightness as macOS has set it, as a bar between a dim and a bright sun: to be read, not dragged
class BrightnessBar : public QWidget
{
public:
    BrightnessBar()
    {
        setAccessibleName(tr("Backlight level, set by the guest"));
        setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Fixed);
    }
    void show(int v)
    {
        value = v;
        setAccessibleDescription(tr("%1 %").arg(v));
        update();
    }
    QSize sizeHint() const override { return QSize(300, 26); }
    QSize minimumSizeHint() const override { return QSize(160, 26); }

protected:
    void paintEvent(QPaintEvent *) override
    {
        const shell::Look l = shell::look();
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        const QRectF t(36, height() / 2.0 - 3, qMin(width(), 460) - 76, 6);
        sun(p, QPointF(14, t.center().y()), 3.2, l.softer);
        sun(p, QPointF(t.right() + 22, t.center().y()), 4.8, l.softer);
        p.setPen(Qt::NoPen);
        p.setBrush(shell::blend(l.card, l.text, 0.16));
        p.drawRoundedRect(t, 3, 3);
        if (!value)
            return;         // (the display is off: no level)
        p.setBrush(l.softer);
        p.drawRoundedRect(QRectF(t.left(), t.top(), qMax(6.0, t.width() * value / 100), t.height()), 3, 3);
    }

private:
    static void sun(QPainter &p, const QPointF &at, double r, const QColor &c)
    {
        p.setPen(Qt::NoPen);
        p.setBrush(c);
        p.drawEllipse(at, r, r);
        p.setPen(QPen(c, 1.5, Qt::SolidLine, Qt::RoundCap));
        for (int i = 0; i < 8; i++) {
            const QPointF d(std::cos(i * M_PI / 4), std::sin(i * M_PI / 4));
            p.drawLine(at + d * (r + 2.2), at + d * (r + 4.2));
        }
    }
    int value = 100;
};

// A laptop, as a picture, whose lid opens and closes; a click on it does that. Its screen is as bright as the
// machine's is.
class LidView : public QAbstractButton
{
public:
    LidView()
    {
        setCursor(Qt::PointingHandCursor);
        setFocusPolicy(Qt::StrongFocus);
        setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Fixed);
        turn.setDuration(320);
        turn.setEasingCurve(QEasingCurve::InOutCubic);
        connect(&turn, &QVariantAnimation::valueChanged, this, [this](const QVariant &v) {
            up = v.toDouble();
            update();
        });
    }
    QSize sizeHint() const override { return QSize(152, 92); }

    void show(bool open, int brightness)
    {
        setAccessibleName(open ? tr("The lid is open: close it") : tr("The lid is closed: open it"));
        setToolTip(open ? tr("Close the lid") : tr("Open the lid"));
        if (brightness != bright) {
            bright = brightness;
            update();
        }
        const double to = open ? 1 : 0;
        if (turn.state() == QAbstractAnimation::Running ? turn.endValue().toDouble() == to : up == to)
            return;
        turn.stop();
        if (!isVisible()) {
            up = to;
            return update();
        }
        turn.setStartValue(up);
        turn.setEndValue(to);
        turn.start();
    }

protected:
    void paintEvent(QPaintEvent *) override
    {
        const shell::Look l = shell::look();
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        const QColor metal = l.dark ? QColor(0x8d, 0x94, 0xa0) : QColor(0xb9, 0xbf, 0xc9), shade = metal.darker(l.dark ? 150 : 125);
        p.scale(0.8, 0.8);
        const double hinge = 98, cx = width() / 1.6, half = 66;
        // the lid turns about its hinge: less high, and wider towards the viewer, as it comes down
        const double angle = up * M_PI / 2, high = 84 * std::sin(angle), wider = 12 * std::cos(angle);
        const auto corner = [&](double x, double y) {      // x -1 .. 1, y 0 (the hinge) .. 1 (the lid's edge)
            return QPointF(cx + x * (half + wider * y), hinge - high * y);
        };
        const auto face = [&](double in) {
            const double ix = in / half, iy = in / 84;
            return QPolygonF({corner(-1 + ix, iy), corner(1 - ix, iy), corner(1 - ix, 1 - iy), corner(-1 + ix, 1 - iy)});
        };
        if (high > 3) {
            p.setPen(QPen(shade, 4, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
            p.setBrush(shade);
            p.drawPolygon(face(2));
            p.setPen(Qt::NoPen);
            const QColor dark(0x0c, 0x0e, 0x12);
            p.setBrush(bright > 0 ? shell::blend(dark, QColor(0x9c, 0xc8, 0xff), 0.25 + 0.75 * bright / 100) : dark);
            p.drawPolygon(face(6));
        } else {
            p.setPen(Qt::NoPen);
            p.setBrush(shade);
            p.drawRoundedRect(QRectF(cx - half - 8, hinge - 5, 2 * half + 16, 6), 3, 3);
        }
        // the base
        p.setPen(Qt::NoPen);
        p.setBrush(metal);
        QPainterPath base;
        base.moveTo(cx - half - 12, hinge);
        base.lineTo(cx + half + 12, hinge);
        base.lineTo(cx + half + 12, hinge + 4);
        base.quadTo(cx + half + 10, hinge + 10, cx + half, hinge + 10);
        base.lineTo(cx - half, hinge + 10);
        base.quadTo(cx - half - 10, hinge + 10, cx - half - 12, hinge + 4);
        p.drawPath(base);
        p.setBrush(shade);
        p.drawRoundedRect(QRectF(cx - 14, hinge, 28, 3.5), 1.7, 1.7);
        if (hasFocus()) {
            p.resetTransform();
            p.setPen(QPen(l.mark, 1.5));
            p.setBrush(Qt::NoBrush);
            p.drawRoundedRect(QRectF(rect()).adjusted(1, 1, -1, -1), 8, 8);
        }
    }

private:
    QVariantAnimation turn;
    double up = 1;          // 1: open, 0: closed
    int bright = 80;
};

// The machine's touchpad: the mouse held down here is a finger on it, a short click a tap, the right button a tap
// with two fingers, the wheel two fingers that move. What it means is the pad's and the guest's business.
class TouchArea : public QWidget
{
public:
    explicit TouchArea(const QString &id) : id(id.toUtf8())
    {
        setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Fixed);
        setAccessibleName(tr("Touchpad"));
        rest.setSingleShot(true);
        rest.setInterval(150);
        connect(&rest, &QTimer::timeout, this, [this] { two("end"); });
    }
    QSize sizeHint() const override { return QSize(300, 170); }
    QSize minimumSizeHint() const override { return QSize(160, 170); }

protected:
    void paintEvent(QPaintEvent *) override
    {
        const shell::Look l = shell::look();
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        p.setPen(QPen(l.line, 1));
        p.setBrush(shell::blend(l.card, l.text, isEnabled() ? 0.06 : 0.02));
        p.drawRoundedRect(pad(), 12, 12);
        if (down) {
            p.setPen(Qt::NoPen);
            QColor c = l.mark;
            c.setAlphaF(0.45);
            p.setBrush(c);
            p.drawEllipse(finger, 13, 13);
        }
    }
    void mousePressEvent(QMouseEvent *e) override
    {
        if (e->button() == Qt::RightButton) {
            two("begin");
            two("end");
        } else if (e->button() == Qt::LeftButton && pad().contains(e->position())) {
            down = true;
            one("begin", e->position());
        }
    }
    void mouseDoubleClickEvent(QMouseEvent *e) override { mousePressEvent(e); }
    void mouseMoveEvent(QMouseEvent *e) override
    {
        if (down)
            one("move", e->position());
    }
    void mouseReleaseEvent(QMouseEvent *e) override
    {
        if (e->button() != Qt::LeftButton || !down)
            return;
        down = false;
        one("end", e->position());
    }
    void wheelEvent(QWheelEvent *e) override
    {
        e->accept();
        if (down)
            return;
        if (!scrolling)
            two("begin");
        // the fingers take the page with them, as macOS has it from the start: the wheel turned down moves them up.
        // (a notch is a twelfth of the pad; at its edge the fingers are lifted and put down again)
        const QPointF by = QPointF(e->angleDelta()) / 120 / 12;
        if (!QRectF(0.1, 0.1, 0.6, 0.8).contains(at + by)) {
            two("end");
            two("begin");
        }
        at += by;
        two("move");
        rest.start();
    }

private:
    QRectF pad() const { return QRectF(0.5, 0.5, qMin(width() - 1.0, (height() - 1) * 11 / 7.0), height() - 1); }      // (110 x 70 mm)
    static QJsonObject touch(int slot, const char *what, double x, double y)
    {
        return {{"slot", slot}, {"what", what}, {"x", qBound(0.0, x, 1.0)}, {"y", qBound(0.0, y, 1.0)}};
    }
    void one(const char *what, const QPointF &p)
    {
        finger = p;
        update();
        const QRectF r = pad();
        queue(!qstrcmp(what, "move"), {touch(0, what, (p.x() - r.x()) / r.width(), (p.y() - r.y()) / r.height())});
    }
    void two(const char *what)
    {
        if (!qstrcmp(what, "begin"))
            at = QPointF(0.4, 0.5);
        scrolling = qstrcmp(what, "end") != 0;
        queue(!qstrcmp(what, "move"), {touch(0, what, at.x(), at.y()), touch(1, what, at.x() + 0.2, at.y())});
    }

    // One command at a time; of fingers that only moved meanwhile, where they are now
    void queue(bool moved, const QJsonArray &fingers)
    {
        if (moved && !waiting.isEmpty() && waiting.last().first)
            waiting.last().second = fingers;
        else
            waiting << QPair<bool, QJsonArray>(moved, fingers);
        next();
    }
    void next()
    {
        if (sending || waiting.isEmpty())
            return;
        sending = true;
        const QByteArray j = QJsonDocument(waiting.takeFirst().second).toJson(QJsonDocument::Compact);
        async(this, [id = id, j] { return take(anthem_laptop_touch_json(id.constData(), j.constData())); }, [this](const QJsonObject &) {
            sending = false;
            next();
        });
    }

    const QByteArray id;
    bool down = false, scrolling = false, sending = false;
    QPointF finger;             // where the one finger is, in the widget
    QPointF at;                 // ... the first of the two, on the pad
    QTimer rest;
    QList<QPair<bool, QJsonArray>> waiting;
};

class LaptopPane : public QScrollArea
{
public:
    std::function<void(bool)> onLid;        // the lid was closed (true) or opened
    std::function<void(int)> onBright;      // the backlight level the guest set, in percent

    void openLid() { link->change({{"lid", "open"}}); }

    explicit LaptopPane(const QString &id)
    {
        const shell::Look l = shell::look();
        setWidgetResizable(true);
        setFrameShape(QFrame::NoFrame);
        setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        link = new LaptopLink(id, this);
        link->onState = [this] { refresh(); };
        auto *page = new QWidget;
        page->setStyleSheet(shell::sheet(l));
        outer = new QVBoxLayout(page);
        outer->setSpacing(12);
        lead = words(QString(), l.soft);
        outer->addWidget(lead);
        wrong = words(QString(), l.badText);
        outer->addWidget(wrong);
        grid = new QGridLayout;
        outer->addLayout(grid);
        outer->addStretch(1);

        // ---- the battery
        QVBoxLayout *c = card(tr("Battery"), &batteryCard);
        battery = new BatteryView;
        battery->onDrag = [this](int v) { link->change({{"charge", v}}); };
        battery->onHand = [this](bool on) { on ? link->hold("charge") : link->letGo(); };
        c->addWidget(battery);
        doing = words(QString(), l.text, QFont::Medium);
        c->addWidget(doing);
        worn = words(QString(), l.softer);
        c->addWidget(worn);
        c->addSpacing(2);
        plugged = option(c, tr("AC adapter connected"), [this](bool on) { link->change({{"ac", on ? "on" : "off"}}); });
        fitted = option(c, tr("Battery present"), [this](bool on) { link->change({{"battery", on ? "in" : "out"}}); });
        outNote = words(tr("macOS keeps showing it in the menu bar."), l.softer);
        c->addWidget(outNote);
        speed = new QComboBox;
        speed->setAccessibleName(tr("Simulation speed"));
        for (int n : {1, 10, 60})
            speed->addItem(n == 1 ? tr("1x, real time") : tr("%1x").arg(n), n);
        connect(speed, &QComboBox::activated, this, [this] { link->change({{"speed", speed->currentData().toInt()}}); });
        moves = option(c, tr("Simulate charge and discharge"), [this](bool on) { link->change({{"auto", on ? "on" : "off"}}); }, speed);

        // ---- usual situations
        c = card(tr("Presets"), &quickCard);
        auto *quick = new QGridLayout;
        quick->setSpacing(8);
        c->addLayout(quick);
        const auto preset = [&](const QString &text, std::function<QJsonObject()> what) {
            auto *b = small(text, [this, what] { link->change(what()); });
            quick->addWidget(b, quick->count() / 2, quick->count() % 2);
            presets << b;
        };
        preset(tr("5 % remaining"), [] { return QJsonObject{{"battery", "in"}, {"ac", "off"}, {"charge", 5}}; });
        preset(tr("On battery"), [] { return QJsonObject{{"battery", "in"}, {"ac", "off"}}; });
        preset(tr("Lid closed, charging"), [this] {
            QJsonObject w{{"battery", "in"}, {"ac", "on"}, {"lid", "closed"}};
            // (a full battery does not charge)
            if (link->state()["charge"].toInt() > 95)
                w["charge"] = 80;
            return w;
        });
        preset(tr("100 %, on AC"), [] { return QJsonObject{{"battery", "in"}, {"ac", "on"}, {"charge", 100}}; });

        // ---- the lid
        c = card(tr("Lid"), &lidCard);
        lid = new LidView;
        const auto flip = [this] { link->change({{"lid", link->state()["lid"] == "closed" ? "open" : "closed"}}); };
        connect(lid, &QAbstractButton::clicked, this, flip);
        auto *lidRow = new QHBoxLayout;
        lidRow->setSpacing(14);
        lidRow->addWidget(lid);
        auto *lidSide = new QVBoxLayout;
        lidSide->addStretch(1);
        lidWord = words(QString(), l.text, QFont::Medium);
        lidSide->addWidget(lidWord);
        lidButton = small(QString(), flip);
        lidSide->addWidget(lidButton, 0, Qt::AlignLeft);
        lidSide->addStretch(1);
        lidRow->addLayout(lidSide, 1);
        c->addLayout(lidRow);
        c->addWidget(words(tr("The guest sees the lid switch; macOS does not sleep on lid close yet."), l.softer));

        // ---- the screen
        // (macOS's to set, as on any laptop: shown here, and the picture is dimmed with it)
        c = card(tr("Backlight level (read-only)"), &screenCard);
        brightness = new BrightnessBar;
        c->addWidget(brightness);
        c->addWidget(shines = words(QString(), l.text, QFont::Medium));
        c->addWidget(words(tr("Set by the guest through the ACPI backlight device. The brightness keys work; the brightness slider in macOS has no effect yet."), l.softer));

        // ---- the buttons
        c = card(tr("Buttons"), &buttonCard);
        auto *both = new QHBoxLayout;
        both->setSpacing(8);
        both->addWidget(sleep = small(tr("Sleep"), [this] { link->press("sleep"); }));
        both->addWidget(power = small(tr("Power"), [this] { link->press("power"); }));
        both->addStretch(1);
        c->addLayout(both);
        c->addWidget(words(tr("One press of the ACPI button. macOS does not handle them yet."), l.softer));
        keyRow = new QWidget;
        auto *keys = new QHBoxLayout(keyRow);
        keys->setContentsMargins(0, 0, 0, 0);
        keys->setSpacing(8);
        keys->addWidget(small(tr("Brightness down"), [this] { link->press("brightness-down"); }));
        keys->addWidget(small(tr("Brightness up"), [this] { link->press("brightness-up"); }));
        keys->addWidget(words(tr("Sends the brightness key to the guest"), l.softer), 1);
        c->addWidget(keyRow);

        // ---- the touchpad
        c = card(tr("Touchpad"), &padCard);
        pad = new TouchArea(id);
        c->addWidget(pad);
        c->addWidget(words(tr("Drag to move the pointer, click to click; the wheel scrolls with two fingers, the right button taps with two."), l.softer));

        setWidget(page);
        refresh();
    }
    QSize sizeHint() const override { return QSize(360, 620); }

    // For pictures and tests, done as a hand would: "drag charge FROM TO [SECONDS]" (a press, the way
    // there, the release), "press BUTTON" (a button or a switch by its words), "lid" (a click on the picture), "stroke X Y X Y"
    // (a finger on the touchpad, 0 to 1), "wheel NOTCHES" (on the touchpad), "show battery|quick|lid|screen|buttons|touchpad"
    void play(const QString &what, const QString &arg)
    {
        const QStringList a = arg.split(' ', Qt::SkipEmptyParts);
        if (what == "drag" && a.size() >= 3 && a[0] == "charge") {
            const QPointF from = battery->at(a[1].toInt()), to = battery->at(a[2].toInt());
            hand(battery, from, to, a.value(3, "0.6").toDouble());
        } else if (what == "stroke" && a.size() >= 4) {
            const QSizeF s(qMin(pad->width(), pad->height() * 11 / 7), pad->height());
            hand(pad, QPointF(a[0].toDouble() * s.width(), a[1].toDouble() * s.height()), QPointF(a[2].toDouble() * s.width(), a[3].toDouble() * s.height()), a.value(4, "0.4").toDouble());
        } else if (what == "wheel") {
            QWheelEvent e(QPointF(40, 40), pad->mapToGlobal(QPointF(40, 40)), QPoint(), QPoint(0, 120 * arg.toInt()), Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
            QApplication::sendEvent(pad, &e);
        } else if (what == "lid") {
            lid->click();
        } else if (what == "press") {
            for (QAbstractButton *b : findChildren<QAbstractButton *>())
                if (b->text() == arg || b->accessibleName() == arg)
                    b->click();
        } else if (what == "show") {
            for (const auto &[name, box] : {std::pair<const char *, QFrame *>{"battery", batteryCard}, {"quick", quickCard}, {"lid", lidCard}, {"screen", screenCard}, {"buttons", buttonCard}, {"touchpad", padCard}})
                if (arg == QLatin1String(name))
                    ensureWidgetVisible(box);
        }
    }

protected:
    void resizeEvent(QResizeEvent *e) override
    {
        QScrollArea::resizeEvent(e);
        place();
    }
    // (rows come and go with the machine's state: the buttons' while it runs)
    bool eventFilter(QObject *o, QEvent *e) override
    {
        const bool r = QScrollArea::eventFilter(o, e);
        if (o == widget() && e->type() == QEvent::LayoutRequest)
            fit();
        return r;
    }

private:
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
    QPushButton *small(const QString &text, std::function<void()> go)
    {
        auto *b = new QPushButton(text);
        b->setProperty("shell", "small");
        b->setCursor(Qt::PointingHandCursor);
        connect(b, &QPushButton::clicked, this, go);
        return b;
    }
    QVBoxLayout *card(const QString &title, QFrame **box)
    {
        const shell::Look l = shell::look();
        auto *f = new QFrame;
        f->setObjectName(QStringLiteral("shellCard"));
        auto *v = new QVBoxLayout(f);
        v->setContentsMargins(16, 14, 16, 14);
        v->setSpacing(10);
        QLabel *t = words(title, l.softer, QFont::Medium);
        QFont tf = t->font();
        tf.setPixelSize(l.small());
        t->setFont(tf);
        v->addWidget(t);
        *box = f;
        return v;
    }
    // a row with a switch at its right end (and something to choose before it)
    Switch *option(QVBoxLayout *to, const QString &text, std::function<void(bool)> go, QWidget *beside = nullptr)
    {
        auto *h = new QHBoxLayout;
        h->setSpacing(10);
        h->addWidget(words(text, shell::look().text), 1);
        auto *s = new Switch;
        s->setAccessibleName(text);
        connect(s, &QAbstractButton::clicked, this, go);
        h->addWidget(s);
        to->addLayout(h);
        if (beside)
            to->addWidget(beside, 0, Qt::AlignLeft);
        return s;
    }

    // the boxes the machine has, in two columns where there is room for them: the battery and what belongs to it at
    // the left; without one, the lid and the screen
    void place()
    {
        const bool wide = viewport()->width() >= 2 * 320 + 60;
        const QJsonObject s = link->state();
        const bool some[] = {s["charge"].isDouble(), s["charge"].isDouble() && s["ac"].isString(), s["lid"].isString(), s["brightness"].isDouble(), s["running"].toBool(), s["touchpad"].isString()};
        QFrame *const boxes[] = {batteryCard, quickCard, lidCard, screenCard, buttonCard, padCard};
        QString now = wide ? "w" : "n";
        for (bool b : some)
            now += b ? '1' : '0';
        if (now == placed)
            return;
        placed = now;
        const int edge = wide ? 28 : 12;
        outer->setContentsMargins(edge, wide ? 22 : 12, edge, wide ? 22 : 12);
        grid->setSpacing(wide ? 16 : 12);
        // (a column is a layout of its own: boxes of different heights stay close together)
        for (QVBoxLayout *&col : columns) {
            delete col;
            col = new QVBoxLayout;
            col->setSpacing(grid->spacing());
        }
        for (int i = 0; i < 6; i++) {
            const int side = !wide ? 0 : some[0] ? (i >= 2 && i <= 4) : i >= 4;
            columns[side]->addWidget(boxes[i]);
            boxes[i]->setVisible(some[i]);
        }
        for (int i = 0; i < 2; i++) {
            columns[i]->addStretch(1);
            grid->addLayout(columns[i], 0, i);
            grid->setColumnStretch(i, i == 0 || wide ? 1 : 0);
        }
        fit();
    }
    // One column is never too narrow for what is in it: there is no scroll bar for the width, so the right-hand
    // edge with the switches would be out of reach.
    void fit()
    {
        if (widget() && placed.startsWith('n'))
            setMinimumWidth(widget()->minimumSizeHint().width() + verticalScrollBar()->sizeHint().width());
    }

    static QString duration(int minutes)
    {
        return minutes < 60 ? tr("%1 min").arg(minutes) : tr("%1 h %2 min").arg(minutes / 60).arg(minutes % 60, 2, 10, QLatin1Char('0'));
    }
    static void set(QLabel *l, const QString &text)
    {
        if (l->text() != text)
            l->setText(text);
        l->setVisible(!text.isEmpty());
    }

    void refresh()
    {
        const QJsonObject s = link->state(), told = s["told"].toObject();
        const bool on = s["running"].toBool();
        set(wrong, link->wrong);
        set(lead, s.isEmpty() || s["starting"].toBool() ? tr("Waiting for the VM") : on ? QString() : tr("The VM is powered off: these are the values at power-on."));

        const int charge = s["charge"].toInt();
        const bool in = s["battery"] != "out", ac = s["ac"] == "on";
        const bool charging = in && ac && charge < 100 && told["status"] != "idle", use = in && !ac;
        const bool critical = use && charge <= told["critical"].toInt(4), low = use && charge <= told["low"].toInt(10);
        battery->show(charge, in, charging, low, critical);
        // (the time is the guest's own figure, once it is of this state)
        const int minutes = told["minutes"].toInt(-1);
        const bool fits = minutes >= 0 && told["status"] == (charging ? "charging" : "discharging");
        set(doing, !in ? (ac ? tr("On AC, no battery") : tr("No battery, no AC adapter"))
                   : charging ? (fits ? tr("Charging, %1 until full").arg(duration(minutes)) : tr("Charging"))
                   : use ? (critical ? tr("Critical") : low ? tr("Low") : tr("On battery")) + (fits ? tr(", %1 remaining").arg(duration(minutes)) : QString())
                   : charge >= 100 ? tr("Full, on AC") : tr("On AC, not charging"));
        set(worn, told.isEmpty() || !in ? QString() : tr("%1 cycles, health %2 %").arg(told["cycles"].toInt()).arg(told["full_capacity"].toInt() * 100LL / qMax(1, told["design_capacity"].toInt())));
        plugged->setChecked(ac);
        fitted->setChecked(in);
        outNote->setVisible(!in && on);
        moves->setChecked(s["auto"] == "on");
        speed->setVisible(s["auto"] == "on");
        const int n = qMax(1, s["speed"].toInt());
        if (speed->findData(n) < 0)         // (one set on the command line)
            speed->addItem(tr("%1x").arg(n), n);
        if (!speed->view()->isVisible())
            speed->setCurrentIndex(speed->findData(n));

        const bool closed = s["lid"] == "closed";
        const bool dark = s["brightness"].toInt() == 0 && s["brightness"].isDouble();
        lid->show(!closed, s["brightness"].toInt(80));
        set(lidWord, closed ? tr("Closed") : tr("Open"));
        lidButton->setText(closed ? tr("Open lid") : tr("Close lid"));
        presets[2]->setEnabled(s["lid"].isString());

        brightness->show(s["brightness"].toInt());
        set(shines, dark ? tr("Display off") : tr("%1 %").arg(s["brightness"].toInt()));
        keyRow->setVisible(s["brightness"].isDouble());
        place();
        if (onBright)
            onBright(s["brightness"].isDouble() && on ? s["brightness"].toInt() : 100);
        if (closed != wasClosed && onLid)
            onLid(closed);
        wasClosed = closed;
    }

    // a hand for play(): pressed at one point, drawn to another, let go
    void hand(QWidget *w, const QPointF &from, const QPointF &to, double seconds)
    {
        const auto send = [w](QEvent::Type t, const QPointF &p) {
            QMouseEvent e(t, p, w->mapToGlobal(p), t == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton, t == QEvent::MouseButtonRelease ? Qt::NoButton : Qt::LeftButton, Qt::NoModifier);
            QApplication::sendEvent(w, &e);
        };
        send(QEvent::MouseButtonPress, from);
        const int steps = qMax(1, int(seconds * 125));
        for (int i = 1; i <= steps; i++)
            QTimer::singleShot(i * 8, w, [=] { send(QEvent::MouseMove, from + (to - from) * i / steps); });
        QTimer::singleShot(steps * 8 + 8, w, [=] { send(QEvent::MouseButtonRelease, to); });
    }

    LaptopLink *link;
    QVBoxLayout *outer, *columns[2] = {nullptr, nullptr};
    QGridLayout *grid;
    QString placed;             // how the boxes are placed, and which there are
    QFrame *batteryCard, *quickCard, *lidCard, *screenCard, *buttonCard, *padCard;
    QLabel *lead, *wrong, *doing, *worn, *outNote, *lidWord, *shines;
    BatteryView *battery;
    BrightnessBar *brightness;
    LidView *lid;
    TouchArea *pad;
    Switch *plugged, *fitted, *moves;
    QComboBox *speed;
    QWidget *keyRow;
    QPushButton *lidButton, *sleep, *power;
    QList<QPushButton *> presets;
    bool wasClosed = false;
};
