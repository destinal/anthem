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
        // a system set-up made, where there is one: the usual way to a machine. Of which macOS is asked only
        // where there is more than one; else it is said.
        for (const auto &x : take(anthem_versions_json())["versions"].toArray())
            if (const QJsonObject o = x.toObject(); !o["systems"].toArray().isEmpty())
                versions.append(o);
        if (!versions.isEmpty()) {
            // (each in a row of the form: a note of several lines gets its height there)
            auto *first = new QWidget;
            auto *fl = new QHBoxLayout(first);
            fl->setContentsMargins(0, 0, 0, 0);
            fromSetup = new QRadioButton(tr("The system set-up made"));
            fromSetup->setObjectName("from-setup");
            fromSetup->setChecked(true);
            fl->addWidget(fromSetup);
            if (versions.size() == 1)
                fromSetup->setText(tr("The system set-up made: %1").arg(versions[0].toObject()["label"].toString()));
            whichSystem = new QComboBox;
            whichSystem->setObjectName("system");
            fl->addWidget(whichSystem);
            fl->addStretch(1);
            form->addRow(tr("Made from:"), first);
            fromSetup->setToolTip(tr("It keeps only what it changes: the system disk is not written to"));
            whichMacos = new QComboBox;
            whichMacos->setObjectName("macos");
            for (const auto &x : std::as_const(versions)) {
                const QJsonObject o = x.toObject();
                whichMacos->addItem(o["label"].toString(), o);
                if (o["default"].toBool())
                    whichMacos->setCurrentIndex(whichMacos->count() - 1);
            }
            macosRow = form->rowCount();
            form->addRow(tr("macOS:"), whichMacos);
            macosNote = new QLabel;
            macosNote->setWordWrap(true);
            macosNote->setTextFormat(Qt::PlainText);
            form->addRow(QString(), macosNote);
            connect(whichMacos, &QComboBox::currentIndexChanged, this, [this] { followMacos(); });
            followMacos();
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
        disk->setPlaceholderText(tr("an Anathema build's target disk"));
        stick = new QLineEdit;
        stick->setObjectName("stick");
        form->addRow(tr("Stick image:"), picker(stick, tr("Stick image"), tr("Stick images (*.img *.raw);;All files (*)")));
        stick->setPlaceholderText(tr("its stick.img"));
        kind = new QComboBox;
        kind->setObjectName("kind");
        kind->addItem(tr("The macOS desktop"), QStringLiteral("desktop"));
        kind->addItem(tr("No desktop (headless)"), QStringLiteral("headless"));
        kind->addItem(tr("Not known"), QString());
        kind->setToolTip(tr("Only said in the list of machines"));
        form->addRow(tr("Starts into:"), kind);
        v->addLayout(form);

        // how the machine gets its disk from the image (anthem help, create: disk_from)
        how = new QGroupBox(tr("The machine's disk"));
        auto *hl = new QVBoxLayout(how);
        hl->setSpacing(4);
        // (each said in its own line: anthem help, create)
        const struct {
            const char *key;
            QString label, means;
        } ways[] = {
            {"overlay", tr("An overlay: the image is never written to, and stays where it is"), tr("A new file that keeps only what differs from the image")},
            {"copy", tr("A copy of the image"), tr("A reflink where the file system has them")},
            {"link", tr("The image itself, written to"), tr("In its place: the machine writes to it")},
        };
        for (const auto &w : ways) {
            auto *b = new QRadioButton(w.label);
            b->setObjectName(QStringLiteral("from-") + QLatin1String(w.key));
            b->setProperty("from", QString::fromLatin1(w.key));
            b->setToolTip(w.means);
            b->setChecked(from.isEmpty());
            from << b;
            hl->addWidget(b);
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

    // For pictures and tests: "name TEXT", "source setup|files", "macos BUILD", "disk FILE", "stick FILE", "kind desktop|headless|",
    // "from overlay|copy|link", "make"
    void play(const QString &what, const QString &arg)
    {
        if (what == "name")
            name->setText(arg);
        else if (what == "source" && fromSetup)
            (arg == "files" ? fromFiles : fromSetup)->setChecked(true);
        else if (what == "macos" && whichMacos) {
            for (int n = 0; n < whichMacos->count(); n++)
                if (whichMacos->itemData(n).toJsonObject()["build"].toString() == arg)
                    whichMacos->setCurrentIndex(n);
        } else if (what == "disk")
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

    // the systems there are of the macOS chosen, and a sentence about it
    void followMacos()
    {
        const shell::Look l = shell::look();
        const QJsonObject v = whichMacos->currentData().toJsonObject();
        systems = v["systems"].toArray();
        whichSystem->clear();
        for (const auto &s : std::as_const(systems)) {
            const QString k = s.toObject()["kind"].toString();
            whichSystem->addItem(k == "desktop" ? tr("with the macOS desktop") : k == "headless" ? tr("without a desktop (headless)") : k);
        }
        whichSystem->setVisible(systems.size() > 1);
        const bool tested = v["tested"].toBool();
        macosNote->setText(tested ? v["about"].toString() : v["about"].toString() + ' ' + tr("Nobody has started it with Anthem yet: it may not work."));
        QPalette p = macosNote->palette();
        p.setColor(QPalette::WindowText, tested ? l.soft : l.waitText);
        macosNote->setPalette(p);
        if (create)
            fit();
    }

    void follow()
    {
        // (the files, and what is done with them, only where the machine is made from files)
        for (int row = ownFrom; row < form->rowCount(); row++)
            form->setRowVisible(row, !ofSetup());
        how->setVisible(!ofSetup());
        if (whichSystem) {
            whichSystem->setEnabled(ofSetup());
            // (one version: said with the choice above it; its sentence only where it warns)
            form->setRowVisible(macosRow, ofSetup() && versions.size() > 1);
            form->setRowVisible(macosRow + 1, ofSetup() && (versions.size() > 1 || !whichMacos->currentData().toJsonObject()["tested"].toBool()));
        }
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
    QJsonArray versions;                    // the versions of macOS set-up has made a system of
    QJsonArray systems;                     // ... and the system disks of the one chosen
    QComboBox *whichMacos = nullptr;
    QLabel *macosNote = nullptr;
    int macosRow = 0;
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
    QPushButton *create = nullptr, *cancel = nullptr;
    bool making = false;
};
