// The dialog for a new machine: its name, and what it is made from - a system set-up made (where
// there is one: the plan's "systems"), or image files of the user's: the system disk and the
// stick it starts from (an Anathema build's target disk and stick.img), what the disk starts
// into, and how the machine gets its disk from the image. Create runs anthem_create_json on a
// worker thread and shows what it says.
#pragma once
#include "widgets.h"
#include "shell.h"

class NewMachineDialog : public QDialog
{
public:
    QString made;       // the id of the machine made

    explicit NewMachineDialog(QWidget *parent) : QDialog(parent)
    {
        const shell::Look l = shell::look();
        setWindowTitle(tr("New machine"));
        auto *v = new QVBoxLayout(this);
        v->setSpacing(12);
        form = new QFormLayout;
        form->setFieldGrowthPolicy(QFormLayout::AllNonFixedFieldsGrow);
        form->setVerticalSpacing(10);
        name = new QLineEdit;
        name->setObjectName("name");
        name->setPlaceholderText(tr("Desktop"));
        form->addRow(tr("Name:"), name);
        // a system set-up made, where there is one: the usual way to a machine
        systems = take(anthem_setup_plan_json())["systems"].toArray();
        if (!systems.isEmpty()) {
            // (each in a row of the form: a note of several lines gets its height there)
            auto *first = new QWidget;
            auto *fl = new QHBoxLayout(first);
            fl->setContentsMargins(0, 0, 0, 0);
            fromSetup = new QRadioButton(tr("The system set-up made"));
            fromSetup->setObjectName("from-setup");
            fromSetup->setChecked(true);
            fl->addWidget(fromSetup);
            whichSystem = new QComboBox;
            whichSystem->setObjectName("system");
            for (const auto &v : std::as_const(systems)) {
                const QString k = v.toObject()["kind"].toString();
                whichSystem->addItem(k == "desktop" ? tr("with the macOS desktop") : k == "headless" ? tr("without a desktop (headless)") : k);
            }
            whichSystem->setVisible(systems.size() > 1);
            fl->addWidget(whichSystem);
            fl->addStretch(1);
            form->addRow(tr("Made from:"), first);
            QLabel *means = small(tr("The machine keeps only what it changes: the system disk is not written to, and any number of machines share it."));
            means->setContentsMargins(style()->pixelMetric(QStyle::PM_ExclusiveIndicatorWidth) + style()->pixelMetric(QStyle::PM_RadioButtonLabelSpacing), 0, 0, 0);
            form->addRow(QString(), means);
            fromFiles = new QRadioButton(tr("Image files of my own"));
            fromFiles->setObjectName("from-files");
            form->addRow(QString(), fromFiles);
            // (the two are one choice, though each is in a row of its own)
            auto *either = new QButtonGroup(this);
            either->addButton(fromSetup);
            either->addButton(fromFiles);
            connect(fromSetup, &QRadioButton::toggled, this, [this] { follow(); });
        }
        ownFrom = form->rowCount();
        disk = new QLineEdit;
        disk->setObjectName("disk");
        form->addRow(tr("System disk image:"), picker(disk, tr("System disk image"), tr("Disk images (*.qcow2 *.img *.raw);;All files (*)")));
        form->addRow(QString(), small(tr("A disk with macOS 27 on it: an Anathema build's target disk.")));
        stick = new QLineEdit;
        stick->setObjectName("stick");
        form->addRow(tr("Stick image:"), picker(stick, tr("Stick image"), tr("Stick images (*.img *.raw);;All files (*)")));
        form->addRow(QString(), small(tr("What the machine starts from: Anathema's loader, the kernel and the kext collection (stick.img). The machine gets a copy of its own.")));
        kind = new QComboBox;
        kind->setObjectName("kind");
        kind->addItem(tr("The macOS desktop"), QStringLiteral("desktop"));
        kind->addItem(tr("No desktop (headless)"), QStringLiteral("headless"));
        kind->addItem(tr("Not known"), QString());
        kind->setToolTip(tr("What the disk image starts into. It is only said in the list of machines; nothing is changed by it."));
        form->addRow(tr("Starts into:"), kind);
        v->addLayout(form);

        // how the machine gets its disk from the image (anthem help, create: disk_from)
        how = new QGroupBox(tr("The machine's disk"));
        auto *hl = new QVBoxLayout(how);
        hl->setSpacing(4);
        const struct {
            const char *key;
            QString label, means;
        } ways[] = {
            {"overlay", tr("An overlay on the image"), tr("A new file that keeps only what differs from the image, which is never written to and has to stay where it is.")},
            {"copy", tr("A copy of the image"), tr("A copy of its own (a reflink where the file system has them).")},
            {"link", tr("The image itself"), tr("The image in its place, written to by the machine.")},
        };
        for (const auto &w : ways) {
            auto *b = new QRadioButton(w.label);
            b->setObjectName(QStringLiteral("from-") + QLatin1String(w.key));
            b->setProperty("from", QString::fromLatin1(w.key));
            b->setChecked(from.isEmpty());
            from << b;
            hl->addWidget(b);
            QLabel *m = small(w.means);
            m->setContentsMargins(style()->pixelMetric(QStyle::PM_ExclusiveIndicatorWidth) + style()->pixelMetric(QStyle::PM_RadioButtonLabelSpacing), 0, 0, 6);
            hl->addWidget(m);
        }
        v->addWidget(how);

        // what the making says, and what went wrong
        said = new QPlainTextEdit;
        said->setReadOnly(true);
        said->setFont(QFontDatabase::systemFont(QFontDatabase::FixedFont));
        said->setFixedHeight(fontMetrics().height() * 5);
        said->hide();
        v->addWidget(said);
        wrong = new QLabel;
        wrong->setWordWrap(true);
        wrong->setTextFormat(Qt::PlainText);
        wrong->setTextInteractionFlags(Qt::TextSelectableByMouse);
        QPalette wp = wrong->palette();
        wp.setColor(QPalette::WindowText, l.badText);
        wrong->setPalette(wp);
        wrong->hide();
        v->addWidget(wrong);
        v->addStretch(1);

        auto *bb = new QDialogButtonBox;
        create = bb->addButton(tr("Create"), QDialogButtonBox::AcceptRole);
        cancel = bb->addButton(QDialogButtonBox::Cancel);
        create->setDefault(true);
        connect(create, &QPushButton::clicked, this, [this] { make(); });
        connect(bb, &QDialogButtonBox::rejected, this, &QDialog::reject);
        v->addWidget(bb);
        for (QLineEdit *e : {name, disk, stick})
            connect(e, &QLineEdit::textChanged, this, [this] { follow(); });
        follow();
        setMinimumWidth(620);
        shownOfSetup = -1;
        follow();
    }

    // (while the machine is made the dialog stays: the work goes on whatever becomes of the window)
    void reject() override
    {
        if (!making)
            QDialog::reject();
    }

    // For pictures and tests: "name TEXT", "source setup|files", "disk FILE", "stick FILE", "kind desktop|headless|",
    // "from overlay|copy|link", "make"
    void play(const QString &what, const QString &arg)
    {
        if (what == "name")
            name->setText(arg);
        else if (what == "source" && fromSetup)
            (arg == "files" ? fromFiles : fromSetup)->setChecked(true);
        else if (what == "disk")
            disk->setText(arg);
        else if (what == "stick")
            stick->setText(arg);
        else if (what == "kind")
            kind->setCurrentIndex(qMax(0, kind->findData(arg)));
        else if (what == "from") {
            for (QRadioButton *b : std::as_const(from))
                if (b->property("from").toString() == arg)
                    b->setChecked(true);
        } else if (what == "make")
            make();
    }

private:
    QLabel *small(const QString &text)
    {
        auto *w = new QLabel(text);
        w->setWordWrap(true);
        w->setEnabled(false);       // (a note: in the theme's colour for one)
        return w;
    }

    // a field for a file with Browse… beside it; the folder looked in last is where the next look starts
    QWidget *picker(QLineEdit *field, const QString &title, const QString &kinds)
    {
        auto *w = new QWidget;
        auto *h = new QHBoxLayout(w);
        h->setContentsMargins(0, 0, 0, 0);
        h->addWidget(field, 1);
        auto *b = new QPushButton(tr("Browse…"));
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

    // made from the system set-up made (not from files of the user's)
    bool ofSetup() const { return fromSetup && fromSetup->isChecked(); }

    void follow()
    {
        // (the files, and what is done with them, only where the machine is made from files)
        for (int row = ownFrom; row < form->rowCount(); row++)
            form->setRowVisible(row, !ofSetup());
        how->setVisible(!ofSetup());
        if (whichSystem)
            whichSystem->setEnabled(ofSetup());
        create->setEnabled(!making && !name->text().trimmed().isEmpty() && (ofSetup() || (!disk->text().trimmed().isEmpty() && !stick->text().trimmed().isEmpty())));
        // (as high as what it shows now: the rows for image files come and go)
        if (shownOfSetup != int(ofSetup())) {
            shownOfSetup = ofSetup();
            fit();
        }
    }

    // The dialog as high as what it shows takes at its width (a dialog is not asked how high its notes of
    // several lines come out)
    void fit()
    {
        layout()->activate();
        const int w = qMax(width(), minimumWidth());
        resize(w, layout()->totalHeightForWidth(w));
    }

    // one line of what the making says, from the worker's thread to this one
    static void line(const char *text, void *user)
    {
        auto *d = static_cast<NewMachineDialog *>(user);
        const QString t = QString::fromUtf8(text);
        QMetaObject::invokeMethod(d, [d, t] { d->said->appendPlainText(t); }, Qt::QueuedConnection);
    }

    void make()
    {
        if (making)
            return;
        QString how = QStringLiteral("overlay");
        for (const QRadioButton *b : std::as_const(from))
            if (b->isChecked())
                how = b->property("from").toString();
        QJsonObject options{{"name", name->text().trimmed()}, {"disk", disk->text().trimmed()}, {"stick", stick->text().trimmed()},
                            {"disk_from", how}, {"kind", kind->currentData().toString()}};
        if (ofSetup()) {
            // (an overlay on the system's disk, a copy of its stick)
            const QJsonObject s = systems[qMax(0, whichSystem->currentIndex())].toObject();
            options = QJsonObject{{"name", name->text().trimmed()}, {"disk", s["disk"]}, {"stick", s["stick"]}, {"disk_from", "overlay"}, {"kind", s["kind"]}};
        }
        const QByteArray o = QJsonDocument(options).toJson(QJsonDocument::Compact);
        making = true;
        wrong->hide();
        said->clear();
        said->show();
        fit();
        create->setText(tr("Creating…"));
        cancel->setEnabled(false);
        for (QWidget *w : findChildren<QWidget *>())
            if (qobject_cast<QLineEdit *>(w) || qobject_cast<QComboBox *>(w) || qobject_cast<QRadioButton *>(w) || (qobject_cast<QPushButton *>(w) && w != create && w != cancel))
                w->setEnabled(false);
        follow();
        // (the dialog outlives the work: reject() keeps it while `making`)
        async(this, [this, o] { return take(anthem_create_json(o.constData(), &NewMachineDialog::line, this)); }, [this](const QJsonObject &r) {
            making = false;
            if (r["ok"].toBool()) {
                made = r["id"].toString();
                return accept();
            }
            wrong->setText(r["error"].toString(tr("Something went wrong.")));
            wrong->show();
            said->setVisible(!said->toPlainText().isEmpty());
            fit();
            create->setText(tr("Create"));
            cancel->setEnabled(true);
            for (QWidget *w : findChildren<QWidget *>())
                if (qobject_cast<QLineEdit *>(w) || qobject_cast<QComboBox *>(w) || qobject_cast<QRadioButton *>(w) || qobject_cast<QPushButton *>(w))
                    w->setEnabled(true);
            follow();
        });
    }

    QFormLayout *form;
    QJsonArray systems;                     // the system disks set-up made (the plan's "systems")
    QRadioButton *fromSetup = nullptr, *fromFiles = nullptr;
    QComboBox *whichSystem = nullptr;
    int ownFrom = 0;                        // the form's first row that is about image files of the user's
    int shownOfSetup = -1;                  // what the dialog's height was last fitted to (-1: not yet)
    QGroupBox *how;
    QLineEdit *name, *disk, *stick;
    QComboBox *kind;
    QList<QRadioButton *> from;
    QPlainTextEdit *said;
    QLabel *wrong;
    QPushButton *create, *cancel;
    bool making = false;
};
