// A new machine, as three steps in the launcher's right side: what it is for, its hardware, its devices
// and what it is made from. Every step has its defaults, so "Create with defaults" is there from the
// first one. Made from a system that is there (an overlay on its disk, a copy of its boot image) or from
// image files it is made here (anthem_create_json, as `anthem create`); a new installation of macOS goes
// on in the set-up (wizard.h), which takes along what was chosen here.
//
// A profile is the console's arrangement of panes (window-layout.json) and the few settings that belong
// to it; nothing of it is locked in: all of it is in the machine's settings afterwards.
#pragma once
#include "widgets.h"
#include "shell.h"
#include "names.h"
#include "settings.h"

namespace newmachine {

struct Profile {
    const char *id, *glyph, *layout;        // layout: the console's (machinewindow.h)
    QString name, about;
    QJsonObject settings;
};

inline const QList<Profile> &profiles()
{
    static const QList<Profile> all = {
        {"general", "home", "screen", QObject::tr("General use"), QObject::tr("Guest console only, no panes."), {}},
        {"app", "code", "appdev", QObject::tr("App development"), QObject::tr("adb shell and file transfer docked next to the console."), {{"adb", "on"}}},
        {"driver", "chip", "driver", QObject::tr("Driver development"), QObject::tr("Serial console docked below the guest screen, adb for loading kexts."), {{"adb", "on"}, {"pvpanic", "on"}}},
        {"kernel", "bug", "kernel", QObject::tr("Kernel debugging"), QObject::tr("Serial console and GDB stub. The VM is paused on a kernel panic."),
         {{"adb", "on"}, {"gdb", "on"}, {"pvpanic", "on"}, {"on_panic", "pause"}}},
    };
    return all;
}

// The arrangement a machine's console opens with the first time
inline void keepLayout(const QString &folder, const QString &layout)
{
    if (folder.isEmpty() || layout.isEmpty())
        return;
    QSaveFile f(folder + QStringLiteral("/window-layout.json"));
    if (f.open(QIODevice::WriteOnly)) {
        f.write(QJsonDocument(QJsonObject{{"layout", layout}}).toJson());
        f.commit();
    }
}

// ---------------------------------------------------------------------------------------------

class ProfileCard : public QAbstractButton
{
public:
    explicit ProfileCard(const Profile &p) : glyph(p.glyph), about(p.about)
    {
        setText(p.name);
        setCheckable(true);
        setCursor(Qt::PointingHandCursor);
        setFocusPolicy(Qt::StrongFocus);
        setAccessibleDescription(p.about);
        setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Fixed);
    }
    QSize sizeHint() const override
    {
        const shell::Look l = shell::look();
        return QSize(l.px(240), l.px(86) + 2 * QFontMetrics(small()).lineSpacing());
    }

protected:
    void paintEvent(QPaintEvent *) override
    {
        const shell::Look l = shell::look();
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        p.setPen(QPen(isChecked() || hasFocus() ? l.mark : l.line, hasFocus() ? 2 : 1));
        p.setBrush(isChecked() ? l.picked : underMouse() ? shell::blend(l.card, l.text, 0.05) : l.card);
        p.drawRoundedRect(QRectF(rect()).adjusted(1, 1, -1, -1), l.px(8), l.px(8));
        const int m = l.px(18), g = l.px(24);
        shell::glyph(glyph, l.text, g).paint(&p, QRect(m, l.px(16), g, g));
        p.setPen(l.text);
        QFont f = font();
        f.setWeight(QFont::DemiBold);
        p.setFont(f);
        const int y = l.px(48);
        p.drawText(QRect(m, y, width() - 2 * m, p.fontMetrics().height()), Qt::AlignLeft, text());
        const int below = y + p.fontMetrics().height() + l.px(4);
        p.setFont(small());
        p.setPen(isChecked() ? l.text : l.soft);
        p.drawText(QRect(m, below, width() - 2 * m, height() - below - 2), Qt::AlignLeft | Qt::TextWordWrap, about);
    }

private:
    QFont small() const
    {
        QFont f = font();
        if (f.pointSizeF() > 0)
            f.setPointSizeF(f.pointSizeF() * 0.92);
        else
            f.setPixelSize(int(f.pixelSize() * 0.92));
        return f;
    }
    const char *glyph;
    QString about;
};

// The left side: a picture, and over it what the machine will be
class Summary : public QWidget
{
public:
    void say(const QString &name, const QStringList &lines)
    {
        title = name;
        rows = lines;
        setAccessibleName(name + QStringLiteral(". ") + lines.join(QStringLiteral(". ")));
        update();
    }

protected:
    void paintEvent(QPaintEvent *) override
    {
        const shell::Look l = shell::look();
        QPainter p(this);
        shell::paintArt(&p, rect(), 0, 0);
        QFont big = font();
        big.setWeight(QFont::DemiBold);
        if (big.pointSizeF() > 0)
            big.setPointSizeF(big.pointSizeF() * 1.45);
        else
            big.setPixelSize(int(big.pixelSize() * 1.45));
        const QFontMetrics bm(big), fm(font());
        const int m = l.px(24), in = l.px(22), step = fm.height() + l.px(4);
        const int h = 2 * l.px(20) + bm.height() + l.px(6) + step * int(rows.size());
        const QRect box(m, height() - m - h, width() - 2 * m, h);
        p.setRenderHint(QPainter::Antialiasing);
        p.setPen(Qt::NoPen);
        p.setBrush(QColor(16, 18, 24, 225));
        p.drawRoundedRect(box, l.px(8), l.px(8));
        p.setPen(QColor(0xf2f4f8));
        p.setFont(big);
        int y = box.top() + l.px(20);
        const int w = box.width() - 2 * in;
        p.drawText(QRect(box.left() + in, y, w, bm.height()), Qt::AlignLeft, bm.elidedText(title, Qt::ElideRight, w));
        y += bm.height() + l.px(6);
        p.setFont(font());
        p.setPen(QColor(0xd5dae3));
        for (const QString &r : std::as_const(rows)) {
            p.drawText(QRect(box.left() + in, y, w, step), Qt::AlignLeft | Qt::AlignVCenter, fm.elidedText(r, Qt::ElideRight, w));
            y += step;
        }
    }

private:
    QString title;
    QStringList rows;
};

// One amount: its name, its value in large, a slider, and what is to be said about it
class Amount : public QFrame
{
public:
    std::function<void()> changed;

    explicit Amount(const QString &name, const QString &unit) : unit(unit)
    {
        const shell::Look l = shell::look();
        setObjectName(QStringLiteral("shellCard"));
        auto *v = new QVBoxLayout(this);
        v->setContentsMargins(l.px(20), l.px(16), l.px(20), l.px(16));
        v->setSpacing(l.px(10));
        auto *h = new QHBoxLayout;
        auto *n = new QLabel(name);
        n->setStyleSheet(QStringLiteral("font-weight: 600;"));
        h->addWidget(n, 1);
        shows = new QLabel;
        shows->setStyleSheet(QStringLiteral("font-weight: 600; font-size: %1px;").arg(l.px(24)));
        h->addWidget(shows);
        v->addLayout(h);
        slider = new QSlider(Qt::Horizontal);
        slider->setAccessibleName(name);
        slider->setPageStep(4);
        slider->setMinimumHeight(l.px(24));
        slider->setStyleSheet(QStringLiteral("QSlider::groove:horizontal { height: %1px; border-radius: %2px; background: %3; }"
                                             "QSlider::sub-page:horizontal { border-radius: %2px; background: %4; }"
                                             "QSlider::handle:horizontal { width: %5px; height: %5px; margin: -%6px 0; border-radius: %7px; background: %4; border: 1px solid %4; }"
                                             "QSlider::handle:horizontal:hover, QSlider::handle:horizontal:focus { background: %8; }"
                                             "QSlider:disabled { opacity: 0.5; }")
                                  .arg(l.px(6)).arg(l.px(6) / 2).arg(l.line.name(), l.mark.name()).arg(l.px(16)).arg((l.px(18) - l.px(6)) / 2).arg(l.px(18) / 2).arg(l.text.name()));
        v->addWidget(slider);
        note = new QLabel;
        note->setWordWrap(true);
        note->setTextFormat(Qt::PlainText);
        v->addWidget(note);
        connect(slider, &QSlider::valueChanged, this, [this] {
            draw();
            if (changed)
                changed();
        });
    }
    // the values there are, in their order
    void offer(const QList<int> &all, int now)
    {
        QSignalBlocker b(slider);
        stops = all;
        slider->setRange(0, qMax(0, int(stops.size()) - 1));
        set(now);
    }
    void set(int to)
    {
        int at = 0;
        while (at + 1 < stops.size() && stops[at] < to)
            at++;
        slider->setValue(at);
        draw();
    }
    int value() const { return stops.value(slider->value()); }
    void say(const QString &text, bool warning)
    {
        const shell::Look l = shell::look();
        note->setText(text);
        QPalette p = note->palette();
        p.setColor(QPalette::WindowText, warning ? l.waitText : l.soft);
        note->setPalette(p);
    }
    QSlider *slider;

private:
    void draw() { shows->setText(unit.isEmpty() ? QString::number(value()) : value() >= 1024 && value() % 1024 == 0 ? tr("%1 TB").arg(value() / 1024) : QStringLiteral("%1 %2").arg(value()).arg(unit)); }
    QString unit;
    QList<int> stops{0};
    QLabel *shows, *note;
};

// ---------------------------------------------------------------------------------------------

class Page : public QWidget
{
public:
    std::function<void()> onCancel;
    std::function<void(const QString &)> onMade;            // the machine's id
    std::function<void(const QJsonObject &)> onInstall;     // a new installation: {"name", "settings", "disk_size", "layout"}

    Page()
    {
        const shell::Look l = shell::look();
        setStyleSheet(shell::sheet(l));
        auto *whole = new QHBoxLayout(this);
        whole->setContentsMargins(0, 0, 0, 0);
        whole->setSpacing(0);
        summary = new Summary;
        whole->addWidget(summary);
        auto *right = new QWidget;
        whole->addWidget(right, 1);
        auto *v = new QVBoxLayout(right);
        v->setContentsMargins(l.px(44), l.px(34), l.px(44), l.px(22));
        v->setSpacing(l.px(18));
        // how far
        auto *bars = new QHBoxLayout;
        bars->setSpacing(l.px(10));
        for (const QString &s : {tr("Profile"), tr("Hardware"), tr("Devices")}) {
            auto *b = new QVBoxLayout;
            b->setSpacing(l.px(8));
            auto *bar = new QFrame;
            bar->setFixedHeight(l.px(4));
            auto *t = new QLabel(s);
            b->addWidget(bar);
            b->addWidget(t);
            bars->addLayout(b, 1);
            barList << bar;
            barNames << t;
        }
        v->addLayout(bars);
        title = new QLabel;
        title->setStyleSheet(QStringLiteral("font-size: %1px; font-weight: 700;").arg(l.px(34)));
        v->addWidget(title);
        steps = new QStackedWidget;
        v->addWidget(steps, 1);
        steps->addWidget(stepProfile());
        steps->addWidget(stepHardware());
        steps->addWidget(stepDevices());
        wrong = new QLabel;
        wrong->setWordWrap(true);
        wrong->setTextFormat(Qt::PlainText);
        wrong->setTextInteractionFlags(Qt::TextSelectableByMouse);
        wrong->hide();
        v->addWidget(wrong);
        auto *rule = new QFrame;
        rule->setFixedHeight(1);
        rule->setStyleSheet(QStringLiteral("background: %1;").arg(l.line.name()));
        v->addWidget(rule);
        auto *foot = new QHBoxLayout;
        foot->setSpacing(l.px(12));
        cancel = button(tr("Cancel"), "ghost");
        back = button(tr("Back"), "plain");
        quick = button(tr("Create with defaults"), "plain");
        next = button(tr("Next"), "main");
        foot->addWidget(cancel);
        foot->addStretch(1);
        foot->addWidget(back);
        foot->addWidget(quick);
        foot->addWidget(next);
        v->addLayout(foot);
        connect(cancel, &QPushButton::clicked, this, [this] { leave(); });
        connect(back, &QPushButton::clicked, this, [this] { goTo(steps->currentIndex() - 1); });
        connect(quick, &QPushButton::clicked, this, [this] { make(); });
        connect(next, &QPushButton::clicked, this, [this] { forward(); });
        auto *esc = new QShortcut(QKeySequence(Qt::Key_Escape), this);
        esc->setContext(Qt::WidgetWithChildrenShortcut);
        connect(esc, &QShortcut::activated, this, [this] { leave(); });
        goTo(0);
    }

    bool isMaking() const { return making; }

    // From the start again. plan: the set-up's (wizard.h planNow()): an installer made by hand is a source too
    void begin(const QJsonObject &plan)
    {
        if (making)
            return;
        wrong->hide();
        profile(0);
        name->setText(freeName());
        diskFile->clear();
        stickFile->clear();
        fillSources(plan);
        setHost(take(anthem_resources_json(nullptr)));
        for (QComboBox *c : std::as_const(boxes)) {
            QSignalBlocker b(c);
            c->clear();
        }
        followSource();
        goTo(0);
        name->setFocus();
        name->selectAll();
    }

    // For pictures and tests: "step 1..3", "profile general|app|driver|kernel", "name TEXT", "ram GB", "vcpus N", "size GB",
    // "source install|import|installer|SYSTEM'S NUMBER", "disk FILE", "stick FILE", "kind desktop|headless|", "from overlay|copy|link",
    // "set KEY=VALUE" (one of the devices' boxes), "next", "make", "say"
    void play(const QString &what, const QString &arg)
    {
        if (what == "step")
            goTo(arg.toInt() - 1);
        else if (what == "profile") {
            for (int n = 0; n < profiles().size(); n++)
                if (arg == QLatin1String(profiles()[n].id))
                    profile(n);
        } else if (what == "name")
            name->setText(arg);
        else if (what == "ram")
            ram->set(arg.toInt());
        else if (what == "vcpus")
            cpus->set(arg.toInt());
        else if (what == "size")
            size->set(arg.toInt());
        else if (what == "source")
            source->setCurrentIndex(arg == "files" ? source->findData("import") : arg == "setup" || arg.isEmpty() ? 0 : qMax(source->findData(arg), 0));
        else if (what == "disk")
            diskFile->setText(arg);
        else if (what == "stick")
            stickFile->setText(arg);
        else if (what == "kind")
            kind->setCurrentIndex(qMax(0, kind->findData(arg)));
        else if (what == "from")
            from->setCurrentIndex(qMax(0, from->findData(arg)));
        else if (what == "set") {
            if (QComboBox *c = boxes.value(arg.section('=', 0, 0)))
                c->setCurrentIndex(qMax(0, c->findData(arg.section('=', 1))));
        } else if (what == "next")
            forward();
        else if (what == "say")
            printf("new: step %d, name \"%s\", Next %s, \"%s\"\n", steps->currentIndex() + 1, qPrintable(name->text()), next->isEnabled() ? "on" : "off",
                    nameTaken->isHidden() ? "" : qPrintable(nameTaken->text()));
        else if (what == "devices")
            printf("new: graphics \"%s\", network \"%s\"\n", qPrintable(boxes["gpu"]->currentText()), qPrintable(boxes["nic"]->currentText()));
        else if (what == "disksize")
            printf("new: disk %d GB\n", size->value());
        else if (what == "make")
            make();
    }

    std::function<QStringList()> names;     // the names there are

protected:
    void resizeEvent(QResizeEvent *e) override
    {
        QWidget::resizeEvent(e);
        const shell::Look l = shell::look();
        // (a narrow window keeps its room for the steps)
        const bool room = width() >= l.px(960);
        summary->setVisible(room);
        summary->setFixedWidth(qBound(l.px(280), width() * 30 / 100, l.px(380)));
    }

private:
    QPushButton *button(const QString &text, const char *look)
    {
        auto *b = new QPushButton(text);
        b->setProperty("shell", look);
        b->setCursor(Qt::PointingHandCursor);
        b->setAutoDefault(true);
        return b;
    }
    static QScrollArea *scrolled(QWidget *w)
    {
        auto *s = new QScrollArea;
        s->setWidgetResizable(true);
        s->setFrameShape(QFrame::NoFrame);
        s->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        s->setWidget(w);
        return s;
    }
    QWidget *labelled(const QString &text, QWidget *field)
    {
        auto *w = new QWidget;
        auto *v = new QVBoxLayout(w);
        v->setContentsMargins(0, 0, 0, 0);
        v->setSpacing(shell::look().px(8));
        auto *t = new QLabel(text);
        t->setBuddy(field);
        v->addWidget(t);
        v->addWidget(field);
        field->setAccessibleName(text);
        return w;
    }
    ChoiceBox *box()
    {
        auto *c = new ChoiceBox;
        c->setSizeAdjustPolicy(QComboBox::AdjustToMinimumContentsLengthWithIcon);
        c->setMinimumContentsLength(8);
        return c;
    }

    // ---- the steps

    QWidget *stepProfile()
    {
        const shell::Look l = shell::look();
        auto *w = new QWidget;
        auto *v = new QVBoxLayout(w);
        v->setContentsMargins(0, 0, 0, 0);
        v->setSpacing(l.px(14));
        auto *g = new QGridLayout;
        g->setSpacing(l.px(14));
        auto *one = new QButtonGroup(this);
        for (int n = 0; n < profiles().size(); n++) {
            auto *c = new ProfileCard(profiles()[n]);
            one->addButton(c);
            cards << c;
            g->addWidget(c, n / 2, n % 2);
            connect(c, &QAbstractButton::toggled, this, [this](bool on) { if (on) draw(); });
        }
        v->addLayout(g);
        name = new QLineEdit;
        name->setObjectName("name");
        name->setProperty("shell", "find");
        name->setMaxLength(80);
        connect(name, &QLineEdit::textChanged, this, [this] { draw(); });
        connect(name, &QLineEdit::returnPressed, this, [this] { forward(); });
        v->addSpacing(l.px(8));
        v->addWidget(labelled(tr("Name"), name));
        nameTaken = new QLabel;
        nameTaken->setTextFormat(Qt::PlainText);
        nameTaken->setWordWrap(true);
        QPalette red = nameTaken->palette();
        red.setColor(QPalette::WindowText, l.badText);
        nameTaken->setPalette(red);
        nameTaken->hide();
        v->addWidget(nameTaken);
        v->addStretch(1);
        return scrolled(w);
    }

    QWidget *stepHardware()
    {
        auto *w = new QWidget;
        auto *v = new QVBoxLayout(w);
        v->setContentsMargins(0, 0, 0, 0);
        v->setSpacing(shell::look().px(14));
        ram = new Amount(tr("Memory (RAM)"), tr("GB"));
        cpus = new Amount(tr("Processors (vCPUs)"), QString());
        size = new Amount(tr("Virtual disk"), tr("GB"));
        for (Amount *a : {ram, cpus, size}) {
            a->changed = [this] { draw(); };
            v->addWidget(a);
        }
        size->changed = [this] {
            sizeChosen = true;
            draw();
        };
        v->addStretch(1);
        return scrolled(w);
    }

    QWidget *stepDevices()
    {
        const shell::Look l = shell::look();
        auto *w = new QWidget;
        auto *v = new QVBoxLayout(w);
        v->setContentsMargins(0, 0, 0, 0);
        v->setSpacing(l.px(14));
        auto *card = new QFrame;
        card->setObjectName(QStringLiteral("shellCard"));
        auto *g = new QGridLayout(card);
        g->setContentsMargins(l.px(20), l.px(16), l.px(20), l.px(20));
        g->setHorizontalSpacing(l.px(18));
        g->setVerticalSpacing(l.px(18));
        source = box();
        g->addWidget(labelled(tr("Source"), source), 0, 0, 1, 2);
        int n = 2;
        for (const char *key : {"gpu", "resolution", "network", "nic"}) {
            auto *c = box();
            boxes.insert(QString::fromLatin1(key), c);
            g->addWidget(labelled(names::of(QJsonObject{{"key", QLatin1String(key)}}).label, c), n / 2, n % 2);
            connect(c, &QComboBox::currentIndexChanged, this, [this] { draw(); });
            n++;
        }
        g->setColumnStretch(0, 1);
        g->setColumnStretch(1, 1);
        v->addWidget(card);
        // image files
        files = new QFrame;
        files->setObjectName(QStringLiteral("shellCard"));
        auto *f = new QGridLayout(files);
        f->setContentsMargins(l.px(20), l.px(16), l.px(20), l.px(20));
        f->setHorizontalSpacing(l.px(18));
        f->setVerticalSpacing(l.px(14));
        diskFile = new QLineEdit;
        diskFile->setObjectName("disk");
        stickFile = new QLineEdit;
        stickFile->setObjectName("stick");
        f->addWidget(labelled(tr("Virtual disk image"), picker(diskFile, tr("Virtual disk image"), tr("Disk images (*.qcow2 *.img *.raw);;All files (*)"))), 0, 0, 1, 2);
        f->addWidget(labelled(tr("Boot image"), picker(stickFile, tr("Boot image"), tr("Boot images (*.img *.raw);;All files (*)"))), 1, 0, 1, 2);
        stickFile->setPlaceholderText(tr("stick.img; empty if the disk boots by itself"));
        from = box();
        from->addItem(tr("Linked clone (overlay)"), QStringLiteral("overlay"));
        from->addItem(tr("Full copy"), QStringLiteral("copy"));
        from->addItem(tr("Use the image in place"), QStringLiteral("link"));
        kind = box();
        kind->addItem(tr("macOS desktop"), QStringLiteral("desktop"));
        kind->addItem(tr("Headless"), QStringLiteral("headless"));
        kind->addItem(tr("Unknown"), QString());
        f->addWidget(labelled(tr("Import mode"), from), 2, 0);
        f->addWidget(labelled(tr("Guest type"), kind), 2, 1);
        f->setColumnStretch(0, 1);
        f->setColumnStretch(1, 1);
        v->addWidget(files);
        about = new QLabel;
        about->setWordWrap(true);
        about->setTextFormat(Qt::PlainText);
        v->addWidget(about);
        said = new QPlainTextEdit;
        said->setReadOnly(true);
        said->setFont(QFontDatabase::systemFont(QFontDatabase::FixedFont));
        said->setFixedHeight(fontMetrics().height() * 6);
        said->hide();
        v->addWidget(said);
        v->addStretch(1);
        connect(source, &QComboBox::currentIndexChanged, this, [this] { followSource(); });
        connect(from, &QComboBox::currentIndexChanged, this, [this] { followSource(); });
        connect(diskFile, &QLineEdit::textChanged, this, [this] { followSource(); });
        connect(stickFile, &QLineEdit::textChanged, this, [this] { draw(); });
        return scrolled(w);
    }

    // a field for a file with Browse… beside it; the folder looked in last is where the next look starts
    QWidget *picker(QLineEdit *field, const QString &title, const QString &kinds)
    {
        auto *w = new QWidget;
        w->setFocusProxy(field);
        auto *h = new QHBoxLayout(w);
        h->setContentsMargins(0, 0, 0, 0);
        h->setSpacing(shell::look().px(10));
        field->setProperty("shell", "find");
        field->setAccessibleName(title);
        h->addWidget(field, 1);
        QPushButton *b = button(tr("Browse…"), "plain");
        b->setAccessibleName(tr("%1: browse").arg(title));
        connect(b, &QPushButton::clicked, this, [this, field, title, kinds] {
            const QString last = QSettings().value("new-machine/folder", QDir::homePath()).toString();
            const QString f = QFileDialog::getOpenFileName(this, title, field->text().isEmpty() ? last : field->text(), kinds);
            if (f.isEmpty())
                return;
            field->setText(f);
            QSettings().setValue("new-machine/folder", QFileInfo(f).absolutePath());
        });
        h->addWidget(b);
        return w;
    }

    // ---- what there is to choose from

    QString freeName() const
    {
        return ::names::freeName(tr("My Mac"), names ? names() : QStringList());
    }

    // The systems set-up made, of each macOS; a new installation; image files
    void fillSources(const QJsonObject &plan)
    {
        QSignalBlocker b(source);
        source->clear();
        systems.clear();
        int first = -1;
        for (const auto &x : take(anthem_versions_json())["versions"].toArray()) {
            const QJsonObject v = x.toObject();
            for (const auto &y : v["systems"].toArray()) {
                QJsonObject s = y.toObject();
                const QString k = s["kind"].toString();
                s["about"] = v["tested"].toBool() ? QString() : (v["about"].toString() + ' ' + tr("Not tested with Anthem yet.")).trimmed();
                if (first < 0 || (v["default"].toBool() && k == "desktop"))
                    first = int(systems.size());
                source->addItem(tr("Installed system: %1, %2").arg(v["label"].toString(), k == "desktop" ? tr("desktop") : k == "headless" ? tr("headless") : k), QString::number(systems.size()));
                systems << s;
            }
        }
        if (plan["installer"].isString())
            source->addItem(tr("Anathema installer medium"), QStringLiteral("installer"));
        source->addItem(tr("New installation of macOS"), QStringLiteral("install"));
        source->addItem(tr("Import disk image"), QStringLiteral("import"));
        source->setCurrentIndex(qMax(0, first));
    }

    void setHost(const QJsonObject &r)
    {
        host = r;
        const auto all = [](const QJsonObject &o, int min) {
            QList<int> l;
            for (int i = qMax(min, o["min"].toInt()); i <= o["max"].toInt(); i++)
                l << i;
            return l;
        };
        ram->offer(all(r["ram_gb"].toObject(), 1), r["ram_gb"].toObject()["default"].toInt());
        cpus->offer(all(r["vcpus"].toObject(), 1), r["vcpus"].toObject()["default"].toInt());
        sizeChosen = false;
        offerSizes(0);
    }

    // The sizes of the virtual disk; `least`: what the image it is made from has
    void offerSizes(int least)
    {
        const QJsonObject d = host["virtual_disk"].toObject();
        // (an image keeps the size it has, unless a larger one is chosen)
        const int min = least > 0 ? least : chosen() == "installer" ? d["min_installer_gb"].toInt() : d["min_gb"].toInt(), usual = least > 0 ? least : qMax(min, d["default_gb"].toInt());
        ofImage = least;
        const int now = sizeChosen ? size->value() : usual;
        QList<int> l{min};
        for (int s : {64, 80, 96, 128, 160, 192, 256, 320, 384, 512, 640, 768, 1024, 1536, 2048, 3072, 4096, 6144, 8192})
            if (s > min && s <= d["max_gb"].toInt())
                l << s;
        size->offer(l, qMax(now, min));
    }

    // The boxes of the devices: what the system of the chosen source has drivers for, each at the default it gives a new
    // machine; a choice made here stays, where it is still there
    void fillDevices()
    {
        const bool fresh = chosen() == "install";
        const QString from = chosen() == "installer" ? chosen() : chosen() == "import" ? diskFile->text().trimmed() : system()["disk"].toString();
        const QString which = fresh ? chosen() : from;
        if (which == devicesOf && boxes["gpu"]->count())
            return;
        devicesOf = which;
        const QJsonObject of = take(from.isEmpty() ? anthem_settings_json(nullptr) : anthem_new_settings_json(from.toUtf8().constData()));
        gpuAuto = of["gpu_auto"].toObject();
        gpuStd = of["gpu_std"].toString();
        const QJsonArray all = of["settings"].toArray();
        // (a setting this system leaves no choice in is not in the list: its box says what it is)
        for (auto it = boxes.cbegin(); it != boxes.cend(); ++it) {
            const bool there = std::any_of(all.begin(), all.end(), [&it](const auto &s) { return s.toObject()["key"].toString() == it.key(); });
            const QString only = of["defaults"].toObject()[it.key()].toString();
            if (there || only.isEmpty())
                continue;
            QSignalBlocker b(it.value());
            it.value()->clear();
            it.value()->addItem(names::choice(it.key(), only), only);
            it.value()->setProperty("usual", only);
        }
        for (const auto &x : all) {
            const QJsonObject s = x.toObject();
            const QString key = s["key"].toString();
            QComboBox *c = boxes.value(key);
            if (!c)
                continue;
            QSignalBlocker b(c);
            const QString mine = c->count() && c->currentData() != c->property("usual") ? c->currentData().toString() : QString();
            c->clear();
            QStringList values;
            for (const auto &ch : s["choices"].toArray())
                values << (ch.isObject() ? ch.toObject()["value"].toString() : ch.toString());
            if (key == "resolution" && values.isEmpty())
                values = {"1280x800", "1440x900", "1600x1000", "1920x1080", "1920x1200", "2560x1440", "2560x1600", "3840x2160"};
            // (a system still to be installed decides itself, by the drivers it turns out to have: "" leaves it to that one)
            const bool open = fresh && key == "nic";
            const QString usual = open ? QString() : fresh && key == "gpu" ? QStringLiteral("auto") : s["default"].toString();
            if (open)
                c->addItem(tr("Automatic"), usual);
            if (!usual.isEmpty() && !values.contains(usual))
                values.prepend(usual);
            for (const QString &v : std::as_const(values))
                c->addItem(key == "gpu" && v == "auto" && !gpuAuto["card"].toString().isEmpty() ? tr("Automatic: %1").arg(names::choice(key, gpuAuto["card"].toString())) : names::choice(key, v), v);
            c->setCurrentIndex(qMax(0, c->findData(!mine.isEmpty() && c->findData(mine) >= 0 ? mine : usual)));
            c->setProperty("usual", usual);
        }
    }

    QString chosen() const { return source->currentData().toString(); }
    QJsonObject system() const
    {
        bool number = false;
        const int n = chosen().toInt(&number);
        return number ? systems.value(n) : QJsonObject();
    }

    // The size an image has for its guest, in GB: a qcow2's header has it, a raw one's length is it
    static int imageSize(const QString &path)
    {
        QFile f(path);
        if (path.isEmpty() || !QFileInfo(path).isFile() || !f.open(QIODevice::ReadOnly))
            return 0;
        const QByteArray b = f.read(32);
        const quint64 bytes = b.size() == 32 && b.startsWith("QFI\xfb") ? qFromBigEndian<quint64>(b.constData() + 24) : quint64(f.size());
        // (rounded as everywhere else: the image of a set-up with 128 GB is some MB larger, and is no "129 GB")
        return bytes ? qMax(1, qRound(double(bytes) / (1ull << 30))) : 0;
    }

    void followSource()
    {
        const shell::Look l = shell::look();
        const bool import = chosen() == "import";
        fillDevices();
        files->setVisible(import);
        // (an image used in place keeps its size)
        const bool keeps = import && from->currentData() == "link";
        offerSizes(import ? imageSize(diskFile->text().trimmed()) : system().isEmpty() ? 0 : imageSize(system()["disk"].toString()));
        size->setEnabled(!keeps);
        QString w = system()["about"].toString();
        const bool warning = !w.isEmpty();
        if (chosen() == "install")
            w = tr("A host check and Apple's software licence agreement come next. Nothing is downloaded until you accept it.");
        else if (chosen() == "installer")
            w = tr("The VM boots from the installer medium onto a new, empty virtual disk.");
        else if (keeps)
            w = tr("The guest writes to the image itself. Its size is kept.");
        else if (!warning)
            w = gpuStd;
        about->setText(w);
        QPalette p = about->palette();
        p.setColor(QPalette::WindowText, warning ? l.waitText : l.soft);
        about->setPalette(p);
        draw();
    }

    // ---- what is shown

    int profileNow() const
    {
        for (int n = 0; n < cards.size(); n++)
            if (cards[n]->isChecked())
                return n;
        return 0;
    }
    void profile(int n) { cards[n]->setChecked(true); }

    void goTo(int n)
    {
        const shell::Look l = shell::look();
        n = qBound(0, n, 2);
        steps->setCurrentIndex(n);
        title->setText(QStringList{tr("New virtual machine"), tr("Hardware"), tr("Devices")}[n]);
        for (int i = 0; i < 3; i++) {
            barList[i]->setStyleSheet(QStringLiteral("background: %1; border-radius: %2px;").arg((i <= n ? l.mark : l.line).name()).arg(l.px(4) / 2));
            QPalette p = barNames[i]->palette();
            p.setColor(QPalette::WindowText, i == n ? l.text : l.soft);
            barNames[i]->setPalette(p);
        }
        draw();
        if (isVisible()) {
            QWidget *to = n == 0 ? static_cast<QWidget *>(name) : n == 1 ? ram->slider : static_cast<QWidget *>(source);
            to->setFocus(Qt::TabFocusReason);
        }
    }

    // Two machines of one name can't be told apart in the library
    bool taken() const { return names && names().contains(name->text().trimmed(), Qt::CaseInsensitive); }
    bool complete() const { return !name->text().trimmed().isEmpty() && !taken() && (chosen() != "import" || !diskFile->text().trimmed().isEmpty()); }

    void draw()
    {
        if (!next || !source->count() || host.isEmpty())
            return;
        const int step = steps->currentIndex();
        // the notes at the amounts
        const QJsonObject h = host["host"].toObject(), d = host["virtual_disk"].toObject(), r = host["ram_gb"].toObject(), c = host["vcpus"].toObject();
        const int has = int(std::round(h["ram_gb"].toDouble())), left = has - ram->value(), usualRam = r["default"].toInt();
        if (ram->value() > r["warn_above"].toInt())
            ram->say(tr("Leaves only %1 GB for the host.").arg(qMax(0, left)), true);
        else if (ram->value() < qMin(8, usualRam))
            ram->say(tr("Below the recommended size. Expect swapping with several apps open."), true);
        else
            ram->say(tr("Host has %1 GB. Left for the host: %2 GB.").arg(has).arg(left), false);
        const bool many = cpus->value() > c["warn_above"].toInt();
        cpus->say(many ? tr("Host has %1 threads. The host may stutter under load.").arg(h["threads"].toInt()) : tr("Host has %1 threads.").arg(h["threads"].toInt()), many);
        const int freeGb = d["free_gb"].toInt(-1);
        if (freeGb >= 0 && size->value() > freeGb)
            size->say(tr("Dynamically allocated (qcow2). Larger than the %1 GB free on the host: the guest is paused if the host's storage fills up.").arg(freeGb), true);
        else
            size->say(freeGb < 0 ? tr("Dynamically allocated (qcow2). Can be expanded later, not shrunk.") : tr("Dynamically allocated (qcow2). %1 GB free on the host. Can be expanded later, not shrunk.").arg(freeGb), false);
        // the network card only where there is a network; the resolution only where the adapter takes one
        boxes["nic"]->setEnabled(!making && boxes["network"]->currentData() != "none");
        const QString gpu = boxes["gpu"]->currentData().toString();
        const bool sized = gpu != "std" && !(gpu == "auto" && gpuAuto["card"].toString() == "std");
        boxes["gpu"]->setToolTip(gpu == "std" ? (gpuStd.isEmpty() ? QString() : gpuStd + '\n') + tr("One display. Ignores the resolution setting.") : gpu == "auto" ? gpuAuto["why"].toString() : QString());
        boxes["resolution"]->setEnabled(!making && sized);
        boxes["resolution"]->setToolTip(sized ? QString() : tr("Standard VGA ignores it. Needs virtio-gpu"));
        // the summary
        const QString n = name->text().trimmed();
        QStringList rows{profiles()[profileNow()].name, tr("%1 GB RAM, %2 vCPUs").arg(ram->value()).arg(cpus->value())};
        rows << (size->isEnabled() || making ? tr("%1 GB virtual disk").arg(size->value()) : tr("Disk image used in place"));
        rows << (boxes["gpu"]->currentText() == tr("Automatic") ? tr("Graphics adapter: automatic") : boxes["gpu"]->currentText()) << source->currentText();
        summary->say(n.isEmpty() ? tr("New virtual machine") : n, rows);
        // the buttons
        back->setVisible(step > 0);
        quick->setVisible(step < 2 && chosen() != "import");
        next->setText(making ? tr("Creating…") : step == 2 ? (chosen() == "install" ? tr("Continue") : tr("Create")) : tr("Next"));
        for (QPushButton *b : {cancel, back})
            b->setEnabled(!making);
        quick->setEnabled(!making && complete());
        next->setEnabled(!making && !n.isEmpty() && !taken() && (step < 2 || complete()));
        nameTaken->setText(tr("A virtual machine named \"%1\" already exists.").arg(n));
        nameTaken->setVisible(!making && taken());
    }

    void forward()
    {
        if (making || !next->isEnabled())
            return;
        steps->currentIndex() < 2 ? goTo(steps->currentIndex() + 1) : make();
    }
    void leave()
    {
        if (!making && onCancel)
            onCancel();
    }

    // ---- making it

    QJsonObject settings() const
    {
        QJsonObject s = profiles()[profileNow()].settings;
        s.insert("cpus", QString::number(cpus->value()));
        s.insert("memory", QStringLiteral("%1G").arg(ram->value()));
        // (only what is not the default: a default that changes later reaches this machine too)
        for (auto it = boxes.cbegin(); it != boxes.cend(); ++it)
            if (it.value()->isEnabled() && it.value()->currentData() != it.value()->property("usual"))
                s.insert(it.key(), it.value()->currentData().toString());
        return s;
    }

    // one line of what the making says, from the worker's thread to this one
    static void line(const char *text, void *user)
    {
        auto *d = static_cast<Page *>(user);
        const QString t = QString::fromUtf8(text);
        QMetaObject::invokeMethod(d, [d, t] { d->said->appendPlainText(t); }, Qt::QueuedConnection);
    }

    void make()
    {
        if (making || !complete())
            return;
        const QString called = name->text().trimmed(), size = QStringLiteral("%1G").arg(this->size->value()), layout = QString::fromLatin1(profiles()[profileNow()].layout);
        QJsonObject options{{"name", called}, {"settings", settings()}};
        if (chosen() == "install") {
            options.insert("disk_size", size);
            options.insert("layout", layout);
            if (onInstall)
                onInstall(options);
            return;
        }
        if (chosen() == "import") {
            options.insert("disk", diskFile->text().trimmed());
            options.insert("stick", stickFile->text().trimmed());
            options.insert("disk_from", from->currentData().toString());
            options.insert("kind", kind->currentData().toString());
        } else if (chosen() == "installer") {
            options.insert("disk_from", "installer");
            options.insert("kind", "installer");
        } else {
            // (an overlay on the system's disk, a copy of its boot image)
            const QJsonObject s = system();
            for (const char *k : {"disk", "stick", "kind"})
                options.insert(QLatin1String(k), s[QLatin1String(k)]);
            options.insert("disk_from", s["kind"] == "installer" ? "installer" : "overlay");
        }
        if (this->size->isEnabled() && this->size->value() > ofImage)
            options.insert("disk_size", size);
        const QByteArray o = QJsonDocument(options).toJson(QJsonDocument::Compact);
        goTo(2);
        making = true;
        wrong->hide();
        said->clear();
        said->show();
        const auto lock = [this](bool on) {
            source->setEnabled(!on);
            files->setEnabled(!on);
            for (QComboBox *c : std::as_const(boxes))
                c->setEnabled(!on);
            draw();
        };
        lock(true);
        // (the page stays while the launcher is open; the launcher does not close while `making`)
        async(this, [this, o] { return take(anthem_create_json(o.constData(), &Page::line, this)); }, [this, lock, layout](const QJsonObject &r) {
            making = false;
            lock(false);
            if (r["ok"].toBool()) {
                said->hide();
                const QString id = r["id"].toString();
                keepLayout(take(anthem_status_json(id.toUtf8().constData()))["folder"].toString(), layout);
                if (onMade)
                    onMade(id);
                return;
            }
            said->setVisible(!said->toPlainText().isEmpty());
            const shell::Look l = shell::look();
            QPalette p = wrong->palette();
            p.setColor(QPalette::WindowText, l.badText);
            wrong->setPalette(p);
            wrong->setText(r["error"].toString(tr("Something went wrong.")));
            wrong->show();
        });
    }

    Summary *summary;
    QList<QFrame *> barList;
    QList<QLabel *> barNames;
    QLabel *title, *wrong, *about, *nameTaken;
    QStackedWidget *steps;
    QList<ProfileCard *> cards;
    QLineEdit *name, *diskFile, *stickFile;
    Amount *ram, *cpus, *size;
    ChoiceBox *source, *from, *kind;
    QHash<QString, QComboBox *> boxes;      // the devices: by the setting's key
    QFrame *files;
    QPlainTextEdit *said;
    QPushButton *cancel, *back, *quick, *next = nullptr;
    QList<QJsonObject> systems;             // those set-up made
    QString devicesOf;                      // the source the boxes of the devices were filled for
    QString gpuStd;                         // why its default is Standard VGA; empty: it is not, or nothing is known
    QJsonObject gpuAuto;                    // what gpu=auto takes there: {"card", "why"}
    QJsonObject host;                       // anthem_resources_json
    int ofImage = 0;                        // the size of the image it is made from, in GB (0: none, or not known)
    bool sizeChosen = false;                // the virtual disk's size was set by hand
    bool making = false;
};

} // namespace newmachine
