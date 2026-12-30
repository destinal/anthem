// The "Files" page of a machine: this computer's files beside the guest's, and copying between
// them through the guest's adb daemon (anthem_files_..., anthem_copy_...). It shares the connection
// of the adb page - one for the shell and the files, made when asked.
// Everything that waits for the machine runs on a worker thread (`async`); copies run on
// threads of the library's own and are looked at by a timer.
// From scribbler's files.h (same author, GPL-2.0-or-later), with the machine's words.
#pragma once
#include "widgets.h"
#include "terminal.h"

namespace files {

inline QString sizeText(double n)
{
    if (n < 1024)
        return QObject::tr("%1 B").arg(qint64(n));
    if (n < 1048576)
        return QObject::tr("%1 KiB").arg(n / 1024, 0, 'f', 1);
    if (n < 1073741824)
        return QObject::tr("%1 MiB").arg(n / 1048576, 0, 'f', 1);
    return QObject::tr("%1 GiB").arg(n / 1073741824, 0, 'f', 2);
}

// "1 name", "5 names"
inline QString many(qint64 n, const QString &one, const QString &more) { return n == 1 ? one : more.arg(n); }

inline QString joined(const QString &folder, const QString &name)
{
    return folder.endsWith('/') ? folder + name : folder + '/' + name;
}

inline QString parentOf(const QString &path)
{
    const int at = path.lastIndexOf('/');
    return at <= 0 ? QStringLiteral("/") : path.left(at);
}

// what a drag from the machine's side carries: {"machine": id, "paths": [...]}
static const char *const remoteMime = "application/x-anthem-machine-files";

struct Row {
    QString name, kind, modeText, target;
    double size = 0, mtime = 0;
    bool nameOk = true;
};

// A folder of the machine.
class RemoteModel : public QAbstractTableModel
{
public:
    using QAbstractTableModel::QAbstractTableModel;
    QString machine, folder;

    void set(const QJsonArray &entries)
    {
        all.clear();
        for (const auto &v : entries) {
            const QJsonObject o = v.toObject();
            all.append({o["name"].toString(), o["kind"].toString(), o["mode_text"].toString(), o["target"].toString(), o["size"].toDouble(), o["mtime"].toDouble(), o["name_ok"].toBool()});
        }
        apply();
    }
    void setHidden(bool on)
    {
        hidden = on;
        apply();
    }
    int total() const { return all.size(); }
    const Row &row(int r) const { return rows[r]; }
    int find(const QString &name) const
    {
        for (int i = 0; i < rows.size(); i++)
            if (rows[i].name == name)
                return i;
        return -1;
    }

    int rowCount(const QModelIndex &parent = {}) const override { return parent.isValid() ? 0 : rows.size(); }
    int columnCount(const QModelIndex & = {}) const override { return 4; }
    QVariant headerData(int section, Qt::Orientation o, int role) const override
    {
        if (o != Qt::Horizontal || role != Qt::DisplayRole)
            return {};
        return QStringList{QObject::tr("Name"), QObject::tr("Size"), QObject::tr("Changed"), QObject::tr("Permissions")}.value(section);
    }
    QVariant data(const QModelIndex &i, int role) const override
    {
        if (!i.isValid() || i.row() >= rows.size())
            return {};
        const Row &r = rows[i.row()];
        if (role == Qt::DisplayRole) {
            switch (i.column()) {
            case 0: return r.target.isEmpty() ? r.name : r.name + QStringLiteral(" → ") + r.target;
            case 1: return r.kind == "file" ? sizeText(r.size) : QString();
            case 2: return r.mtime > 0 ? QLocale().toString(QDateTime::fromSecsSinceEpoch(qint64(r.mtime)), QStringLiteral("yyyy-MM-dd HH:mm")) : QString();
            default: return r.modeText;
            }
        }
        if (role == Qt::DecorationRole && i.column() == 0) {
            static QFileIconProvider icons;
            if (r.kind == "dir")
                return icons.icon(QFileIconProvider::Folder);
            if (r.kind == "link")
                return qApp->style()->standardIcon(QStyle::SP_FileLinkIcon);
            return icons.icon(QFileIconProvider::File);
        }
        if (role == Qt::TextAlignmentRole && i.column() == 1)
            return int(Qt::AlignRight | Qt::AlignVCenter);
        if (role == Qt::ToolTipRole) {
            if (!r.nameOk)
                return QObject::tr("This name is not valid UTF-8: it is shown as closely as possible, and cannot be copied, renamed or deleted here.");
            if (r.kind == "file")
                return QObject::tr("%1 bytes").arg(QLocale().toString(qint64(r.size)));
            if (r.kind == "link")
                return QObject::tr("A link to %1").arg(r.target.isEmpty() ? QObject::tr("(unknown)") : r.target);
            if (r.kind == "other")
                return QObject::tr("Not a file or folder (a device, pipe or socket)");
        }
        if (role == Qt::ForegroundRole && !r.nameOk)
            return QBrush(Qt::gray);
        return {};
    }
    Qt::ItemFlags flags(const QModelIndex &i) const override
    {
        if (!i.isValid())
            return Qt::NoItemFlags;
        return rows[i.row()].nameOk ? Qt::ItemIsEnabled | Qt::ItemIsSelectable | Qt::ItemIsDragEnabled : Qt::ItemIsEnabled;
    }
    void sort(int column, Qt::SortOrder order) override
    {
        sortColumn = column;
        sortOrder = order;
        apply();
    }
    QStringList mimeTypes() const override { return {QString::fromLatin1(remoteMime)}; }
    Qt::DropActions supportedDragActions() const override { return Qt::CopyAction; }
    QMimeData *mimeData(const QModelIndexList &indexes) const override
    {
        QJsonArray paths;
        for (const QModelIndex &i : indexes)
            if (i.column() == 0)
                paths.append(joined(folder, rows[i.row()].name));
        auto *m = new QMimeData;
        m->setData(QString::fromLatin1(remoteMime), QJsonDocument(QJsonObject{{"machine", machine}, {"paths", paths}}).toJson(QJsonDocument::Compact));
        return m;
    }

private:
    // folders first, then by the column; names without regard to case
    void apply()
    {
        beginResetModel();
        rows.clear();
        for (const Row &r : all)
            if (hidden || !r.name.startsWith('.'))
                rows.append(r);
        const int c = sortColumn;
        const bool up = sortOrder == Qt::AscendingOrder;
        std::stable_sort(rows.begin(), rows.end(), [c, up](const Row &a, const Row &b) {
            if ((a.kind == "dir") != (b.kind == "dir"))
                return a.kind == "dir";
            int d = 0;
            if (c == 1)
                d = a.size < b.size ? -1 : a.size > b.size ? 1 : 0;
            else if (c == 2)
                d = a.mtime < b.mtime ? -1 : a.mtime > b.mtime ? 1 : 0;
            else if (c == 3)
                d = a.modeText.compare(b.modeText);
            if (d == 0)
                d = a.name.compare(b.name, Qt::CaseInsensitive);
            if (d == 0)
                d = a.name.compare(b.name);
            return up ? d < 0 : d > 0;
        });
        endResetModel();
    }
    QVector<Row> all, rows;
    bool hidden = false;
    int sortColumn = 0;
    Qt::SortOrder sortOrder = Qt::AscendingOrder;
};

// This computer's files: dragged out as copies only (a drag that "moves" would have Qt remove them here).
class LocalModel : public QFileSystemModel
{
public:
    using QFileSystemModel::QFileSystemModel;
    Qt::DropActions supportedDragActions() const override { return Qt::CopyAction; }
};

// A list that takes drops of what `takes` says yes to, and hands them to `dropped`.
class DropTree : public QTreeView
{
public:
    using QTreeView::QTreeView;
    std::function<bool(const QMimeData *)> takes;
    std::function<void(const QMimeData *)> dropped;

protected:
    void dragEnterEvent(QDragEnterEvent *e) override { answer(e); }
    void dragMoveEvent(QDragMoveEvent *e) override { answer(e); }
    void dragLeaveEvent(QDragLeaveEvent *e) override { e->accept(); }
    void dropEvent(QDropEvent *e) override
    {
        if (!takes || !takes(e->mimeData())) {
            e->ignore();
            return;
        }
        e->setDropAction(Qt::CopyAction);
        e->accept();
        if (dropped)
            dropped(e->mimeData());
    }

private:
    template <class E>
    void answer(E *e)
    {
        if (takes && takes(e->mimeData())) {
            e->setDropAction(Qt::CopyAction);
            e->accept();
        } else {
            e->ignore();
        }
    }
};

} // namespace files

class FilesPage : public QWidget
{
public:
    explicit FilesPage(const QString &id, QWidget *parent = nullptr) : QWidget(parent), id(id), hold(id)
    {
        using namespace files;
        auto *l = new QVBoxLayout(this);
        l->setContentsMargins(0, 0, 0, 0);
        l->setSpacing(0);

        // the connection: the same as the adb page's
        auto *top = new QHBoxLayout;
        top->setContentsMargins(6, 4, 6, 4);
        connectButton = new QPushButton;
        connectButton->setProperty("shell", "plain");
        connectLabel = new QLabel;
        connectLabel->setTextInteractionFlags(Qt::TextSelectableByMouse);
        // (a sentence must not set the window's smallest width: it is cut where there is no room)
        connectLabel->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
        connectLabel->setMinimumWidth(0);
        top->addWidget(connectButton);
        top->addWidget(connectLabel, 1);
        l->addLayout(top);
        connect(connectButton, &QPushButton::clicked, this, [this] { state == 2 ? disconnectNow() : connectNow(); });

        // what can be done
        auto *bar = new QToolBar;
        bar->setIconSize(QSize(18, 18));
        bar->setToolButtonStyle(Qt::ToolButtonTextBesideIcon);
        upload = bar->addAction(themed("go-next", QStyle::SP_ArrowRight), tr("Upload"), this, [this] { uploadSelected(); });
        upload->setToolTip(tr("Copy the selected files on the host to the guest folder shown"));
        download = bar->addAction(themed("go-previous", QStyle::SP_ArrowLeft), tr("Download"), this, [this] { downloadSelected(); });
        download->setToolTip(tr("Copy the selected files on the guest to the folder shown on the host"));
        bar->addSeparator();
        newFolder = bar->addAction(themed("folder-new", QStyle::SP_FileDialogNewFolder), tr("New folder"), this, [this] { makeFolder(); });
        newFolder->setToolTip(tr("Create a folder in the guest folder shown"));
        rename = bar->addAction(themed("edit-rename", QStyle::SP_FileDialogDetailedView), tr("Rename"), this, [this] { renameSelected(); });
        rename->setToolTip(tr("Rename the selected item on the guest (F2)"));
        remove = bar->addAction(themed("edit-delete", QStyle::SP_TrashIcon), tr("Delete"), this, [this] { deleteSelected(); });
        remove->setToolTip(tr("Delete the selected items on the guest, including folder contents (Del)"));
        copyPath = bar->addAction(themed("edit-copy", QStyle::SP_FileIcon), tr("Copy path"), this, [this] { copyPaths(); });
        copyPath->setToolTip(tr("Copy the path of the selected items on the guest (or of the folder shown) to the clipboard"));
        bar->addSeparator();
        hidden = new QCheckBox(tr("Hidden files"));
        hidden->setToolTip(tr("Also show files whose names start with a dot, on both sides"));
        hidden->setChecked(QSettings().value("files/hidden", false).toBool());
        bar->addWidget(hidden);
        l->addWidget(bar);

        // this computer
        auto *left = new QWidget;
        auto *ll = new QVBoxLayout(left);
        ll->setContentsMargins(6, 2, 3, 0);
        ll->setSpacing(3);
        auto *lrow = new QHBoxLayout;
        auto *lup = new QToolButton;
        lup->setIcon(themed("go-up", QStyle::SP_ArrowUp));
        lup->setToolTip(tr("Up one folder"));
        auto *lhome = new QToolButton;
        lhome->setIcon(themed("go-home", QStyle::SP_DirHomeIcon));
        lhome->setToolTip(tr("Your home folder"));
        localPath = new QLineEdit;
        localPath->setToolTip(tr("The folder on the host shown below"));
        lrow->addWidget(new QLabel(tr("<b>This computer</b>")));
        lrow->addWidget(lup);
        lrow->addWidget(lhome);
        lrow->addWidget(localPath, 1);
        ll->addLayout(lrow);
        fsm = new LocalModel(this);
        fsm->setRootPath(QString());
        localView = new DropTree;
        localView->setModel(fsm);
        prepare(localView);
        localView->setSortingEnabled(true);
        localView->sortByColumn(0, Qt::AscendingOrder);
        localView->hideColumn(2);      // the kind, in words: the name says it
        ll->addWidget(localView, 1);
        connect(lup, &QToolButton::clicked, this, [this] {
            QDir d(localFolder);
            if (d.cdUp())
                localGo(d.absolutePath());
            else
                localGo(QString());     // above a drive (Windows): the drives
        });
        connect(lhome, &QToolButton::clicked, this, [this] { localGo(QDir::homePath()); });
        connect(localPath, &QLineEdit::returnPressed, this, [this] { localGo(localPath->text()); });
        connect(localView, &QTreeView::activated, this, [this](const QModelIndex &i) {
            if (fsm->isDir(i))
                localGo(fsm->filePath(i));
        });
        localView->takes = [this](const QMimeData *m) { return state == 2 && m->hasFormat(QString::fromLatin1(remoteMime)) && !localFolder.isEmpty(); };
        localView->dropped = [this](const QMimeData *m) {
            // what was dragged over from the machine's side: download it to the folder shown
            const QJsonObject o = QJsonDocument::fromJson(m->data(QString::fromLatin1(remoteMime))).object();
            QStringList paths;
            for (const auto &v : o["paths"].toArray())
                paths << v.toString();
            if (o["machine"].toString() == this->id && !paths.isEmpty())
                QTimer::singleShot(0, this, [this, paths] { startCopy(false, paths, localFolder); });
        };
        localView->setContextMenuPolicy(Qt::CustomContextMenu);
        connect(localView, &QTreeView::customContextMenuRequested, this, [this](const QPoint &at) {
            QMenu menu;
            menu.addAction(upload);
            menu.addAction(tr("Copy path"), this, [this] {
                QStringList paths = localSelection();
                if (paths.isEmpty())
                    paths << localFolder;
                QApplication::clipboard()->setText(QDir::toNativeSeparators(paths.join('\n')));
            });
            menu.addAction(tr("Open in the file manager"), this, [this] { QDesktopServices::openUrl(QUrl::fromLocalFile(localFolder)); })->setEnabled(!localFolder.isEmpty());
            menu.exec(localView->viewport()->mapToGlobal(at));
        });

        // the machine
        auto *right = new QWidget;
        auto *rl = new QVBoxLayout(right);
        rl->setContentsMargins(3, 2, 6, 0);
        rl->setSpacing(3);
        auto *rrow = new QHBoxLayout;
        up = new QToolButton;
        up->setIcon(themed("go-up", QStyle::SP_ArrowUp));
        up->setToolTip(tr("Up one folder (Backspace)"));
        reload = new QToolButton;
        reload->setIcon(themed("view-refresh", QStyle::SP_BrowserReload));
        reload->setToolTip(tr("Refresh (F5)"));
        places = new QToolButton;
        places->setText(tr("Places"));
        places->setToolTip(tr("Folders of the guest worth a shortcut"));
        places->setPopupMode(QToolButton::InstantPopup);
        places->setMenu(new QMenu(places));
        remotePath = new QLineEdit;
        remotePath->setToolTip(tr("The folder on the guest shown below"));
        rrow->addWidget(new QLabel(tr("<b>Machine</b>")));
        rrow->addWidget(up);
        rrow->addWidget(reload);
        rrow->addWidget(places);
        rrow->addWidget(remotePath, 1);
        rl->addLayout(rrow);
        model = new RemoteModel(this);
        model->machine = id;
        remoteView = new DropTree;
        remoteView->setModel(model);
        prepare(remoteView);
        remoteView->setSortingEnabled(true);
        remoteView->sortByColumn(0, Qt::AscendingOrder);
        rl->addWidget(remoteView, 1);
        remoteNote = new QLabel;
        remoteNote->setWordWrap(true);
        remoteNote->setTextInteractionFlags(Qt::TextSelectableByMouse);
        rl->addWidget(remoteNote);
        connect(up, &QToolButton::clicked, this, [this] { go(parentOf(model->folder)); });
        connect(reload, &QToolButton::clicked, this, [this] { go(model->folder); });
        connect(remotePath, &QLineEdit::returnPressed, this, [this] { go(remotePath->text()); });
        connect(remoteView, &QTreeView::activated, this, [this](const QModelIndex &i) {
            const Row &r = model->row(i.row());
            // (a link may lead to a folder: asking shows)
            if (r.nameOk && (r.kind == "dir" || r.kind == "link"))
                go(joined(model->folder, r.name));
        });
        remoteView->takes = [this](const QMimeData *m) { return state == 2 && m->hasUrls() && !model->folder.isEmpty(); };
        remoteView->dropped = [this](const QMimeData *m) {
            // files of this computer - from the other side, or from the desktop's file manager: upload them to the folder shown
            QStringList paths;
            for (const QUrl &u : m->urls())
                if (u.isLocalFile())
                    paths << u.toLocalFile();
            if (!paths.isEmpty())
                QTimer::singleShot(0, this, [this, paths] { startCopy(true, paths, model->folder); });
        };
        remoteView->setContextMenuPolicy(Qt::CustomContextMenu);
        connect(remoteView, &QTreeView::customContextMenuRequested, this, [this](const QPoint &at) {
            QMenu menu;
            menu.addAction(download);
            menu.addSeparator();
            menu.addAction(rename);
            menu.addAction(remove);
            menu.addAction(newFolder);
            menu.addAction(copyPath);
            menu.addSeparator();
            menu.addAction(tr("Refresh"), this, [this] { go(model->folder); });
            menu.exec(remoteView->viewport()->mapToGlobal(at));
        });
        auto key = [this](const QKeySequence &k, std::function<void()> f) {
            auto *s = new QShortcut(k, remoteView);
            s->setContext(Qt::WidgetWithChildrenShortcut);
            connect(s, &QShortcut::activated, this, f);
        };
        key(QKeySequence::Delete, [this] { if (remove->isEnabled()) deleteSelected(); });
        key(Qt::Key_F2, [this] { if (rename->isEnabled()) renameSelected(); });
        key(Qt::Key_F5, [this] { if (state == 2) go(model->folder); });
        key(Qt::Key_Backspace, [this] { if (state == 2) go(parentOf(model->folder)); });

        // the copies
        auto *below = new QWidget;
        auto *bl = new QVBoxLayout(below);
        bl->setContentsMargins(6, 2, 6, 4);
        bl->setSpacing(3);
        auto *brow = new QHBoxLayout;
        overall = new QProgressBar;
        overall->setRange(0, 1000);
        overall->setTextVisible(false);
        overall->setFixedWidth(180);
        overallLabel = new QLabel;
        overallLabel->setTextFormat(Qt::PlainText);
        overallLabel->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);      // (as the connection's line)
        overallLabel->setMinimumWidth(0);
        cancel = new QPushButton(tr("Cancel"));
        cancel->setProperty("shell", "plain");
        cancel->setToolTip(tr("Stop the selected copy - or, if none is selected, all running copies"));
        clear = new QPushButton(tr("Clear finished"));
        clear->setProperty("shell", "plain");
        clear->setToolTip(tr("Remove finished copies from the list"));
        brow->addWidget(overall);
        brow->addWidget(overallLabel, 1);
        brow->addWidget(cancel);
        brow->addWidget(clear);
        bl->addLayout(brow);
        list = new QTreeWidget;
        list->setHeaderLabels({tr("Name"), tr("Copied"), tr("Progress"), tr("Status")});
        list->setRootIsDecorated(true);
        list->setUniformRowHeights(false);
        list->setSelectionMode(QAbstractItemView::ExtendedSelection);
        list->setTextElideMode(Qt::ElideMiddle);
        list->header()->setStretchLastSection(true);
        list->setColumnWidth(0, 220);
        list->setColumnWidth(1, 260);
        list->setColumnWidth(2, 130);
        bl->addWidget(list, 1);
        connect(cancel, &QPushButton::clicked, this, [this] { cancelCopies(); });
        connect(clear, &QPushButton::clicked, this, [this] { clearFinished(); });

        auto *panes = new QSplitter(Qt::Horizontal);
        panes->addWidget(left);
        panes->addWidget(right);
        panes->setChildrenCollapsible(false);
        auto *split = new QSplitter(Qt::Vertical);
        split->addWidget(panes);
        split->addWidget(below);
        split->setStretchFactor(0, 3);
        split->setStretchFactor(1, 1);
        split->setChildrenCollapsible(false);
        l->addWidget(split, 1);

        connect(hidden, &QCheckBox::toggled, this, [this](bool on) {
            QSettings().setValue("files/hidden", on);
            applyHidden();
        });
        applyHidden();
        connect(remoteView->selectionModel(), &QItemSelectionModel::selectionChanged, this, [this] { enable(); });
        connect(localView->selectionModel(), &QItemSelectionModel::selectionChanged, this, [this] { enable(); });
        const QString last = QSettings().value("files/local-folder").toString();
        localGo(!last.isEmpty() && QDir(last).exists() ? last : QDir::homePath());

        // (the program going away with a copy under way: stopped properly first, so that no half file stays)
        connect(qApp, &QCoreApplication::aboutToQuit, this, [this] { stopCopies(); });
        auto *t = new QTimer(this);
        connect(t, &QTimer::timeout, this, [this] { look(); });
        t->start(150);
        look();
    }
    ~FilesPage() override { stopCopies(); }

    // whether the machine runs, as the window knows it: for what is said while not connected
    void setRunning(bool on)
    {
        if (on != machineOn) {
            machineOn = on;
            look();
        }
    }
    // connected when asked, as by its button (the tests' "connect")
    void connectAsked() { connectNow(); }

    // For the selftest's pictures (MachineWindow::play, the launcher's): things done to this page without a
    // mouse. Dialogs these open are answered by "fill" and "press"; true if the word was ours.
    bool play(const QString &what, const QString &arg)
    {
        const QStringList names = arg.split(QStringLiteral(";;"), Qt::SkipEmptyParts);     // ("|" is between the selftest's steps)
        if (what == "remote") {
            go(arg);
        } else if (what == "local") {
            localGo(arg);
        } else if (what == "hidden") {
            hidden->setChecked(arg == "on");
        } else if (what == "select") {
            remoteView->clearSelection();
            for (const QString &n : names)
                if (int r = model->find(n); r >= 0)
                    remoteView->selectionModel()->select(model->index(r, 0), QItemSelectionModel::Select | QItemSelectionModel::Rows);
        } else if (what == "lselect") {
            localView->clearSelection();
            for (const QString &n : names)
                localView->selectionModel()->select(fsm->index(QDir(localFolder).filePath(n)), QItemSelectionModel::Select | QItemSelectionModel::Rows);
        } else if (what == "upload") {
            uploadSelected();
        } else if (what == "download") {
            downloadSelected();
        } else if (what == "newfolder") {
            makeFolder();
        } else if (what == "rename") {
            renameSelected();
        } else if (what == "delete") {
            deleteSelected();
        } else if (what == "copypath") {
            copyPaths();
        } else if (what == "drop") {            // as if these files of this computer were dropped on the machine's side
            startCopy(true, names, model->folder);
        } else if (what == "dropback") {        // as if these names of the machine's folder were dropped on this computer's side
            QStringList paths;
            for (const QString &n : names)
                paths << files::joined(model->folder, n);
            startCopy(false, paths, localFolder);
        } else if (what == "cancel") {
            cancelCopies();
        } else if (what == "clear") {
            clearFinished();
        } else if (what == "sort") {
            remoteView->sortByColumn(arg.section(' ', 0, 0).toInt(), arg.section(' ', 1, 1) == "down" ? Qt::DescendingOrder : Qt::AscendingOrder);
        } else if (what == "fill") {            // the dialog in front: its line of text, and OK
            if (auto *d = qobject_cast<QInputDialog *>(QApplication::activeModalWidget())) {
                d->setTextValue(arg);
                d->accept();
            }
        } else if (what == "press") {           // the dialog in front: its button of that name
            if (QWidget *d = QApplication::activeModalWidget())
                for (QAbstractButton *b : d->findChildren<QAbstractButton *>())
                    if (QString(b->text()).remove('&') == arg) {
                        b->click();
                        break;
                    }
        } else if (what == "grabdialog") {
            if (QWidget *d = QApplication::activeModalWidget())
                d->grab().save(arg);
        } else {
            return false;
        }
        return true;
    }

private:
    struct Job {
        anthem_copy *copy = nullptr;       // null once it is over
        bool upload = false;
        QString dest;
        QList<QTreeWidgetItem *> rows;  // one for each thing asked to be copied
        QList<QProgressBar *> bars;
        QVector<int> said;              // how many remarks each row has under it already
        double bytes = 0, total = 0;
        QString current;
        bool failed = false;
    };

    void prepare(QTreeView *v)
    {
        v->setRootIsDecorated(false);
        v->setItemsExpandable(false);
        v->setUniformRowHeights(true);
        v->setAllColumnsShowFocus(true);
        v->setSelectionMode(QAbstractItemView::ExtendedSelection);
        v->setSelectionBehavior(QAbstractItemView::SelectRows);
        v->setEditTriggers(QAbstractItemView::NoEditTriggers);
        v->setDragEnabled(true);
        v->setAcceptDrops(true);
        v->setDragDropMode(QAbstractItemView::DragDrop);
        v->setDefaultDropAction(Qt::CopyAction);
        v->setDropIndicatorShown(false);
        v->setTextElideMode(Qt::ElideMiddle);
        v->header()->setStretchLastSection(false);
        v->header()->setSectionResizeMode(0, QHeaderView::Stretch);
        for (int c = 1; c < 4; c++)
            v->header()->setSectionResizeMode(c, QHeaderView::ResizeToContents);
    }

    // ---- the connection

    void connectNow()
    {
        if (state != 0 || asking)
            return;
        asking = true;
        QByteArray i = id.toUtf8();
        async(this, [i] { return take(anthem_adb_connect_json(i.constData())); }, [this](const QJsonObject &) {
            asking = false;
            look();
        });
        look();
    }
    void disconnectNow()
    {
        anthem_adb_disconnect(id.toUtf8().constData());
        look();
    }

    // The timer: the connection's state, and how the copies go.
    void look()
    {
        const QJsonObject s = take(anthem_adb_state_json(id.toUtf8().constData()));
        const int now = asking ? 1 : s["state"].toInt();
        const QString why = s["why"].toString();
        connectButton->setText(now == 2 ? tr("Disconnect") : tr("Connect"));
        connectButton->setEnabled(now != 1 && (machineOn || now == 2));
        connectLabel->setText(now == 2 ? tr("Connected")
                              : now == 1 ? tr("Connecting…")
                              : !machineOn ? tr("The VM is powered off")
                              : why.isEmpty() ? tr("Not connected") : tr("Not connected: %1").arg(why));
        if (now != state) {
            const bool came = now == 2, went = state == 2;
            state = now;
            if (came) {
                loadPlaces();
                const QString last = QSettings().value("files/remote-folder/" + id).toString();
                go(last.isEmpty() ? QStringLiteral("/") : last, true);
            } else if (went) {
                seq++;
                model->folder.clear();
                model->set({});
                remotePath->clear();
                note(QString(), false);
            }
            enable();
        }
        watchCopies();
    }

    void enable()
    {
        const bool on = state == 2 && !model->folder.isEmpty();
        const int marked = remoteSelection().size();
        remoteView->setEnabled(on);
        for (QWidget *w : {static_cast<QWidget *>(up), static_cast<QWidget *>(reload), static_cast<QWidget *>(places), static_cast<QWidget *>(remotePath)})
            w->setEnabled(state == 2);
        upload->setEnabled(on && !localSelection().isEmpty());
        download->setEnabled(on && marked > 0 && !localFolder.isEmpty());
        newFolder->setEnabled(on);
        rename->setEnabled(on && marked == 1);
        remove->setEnabled(on && marked > 0);
        copyPath->setEnabled(on);
    }

    void note(const QString &text, bool bad)
    {
        remoteNote->setText(text);
        remoteNote->setStyleSheet(bad ? QStringLiteral("color: #c0392b;") : QString());
        remoteNote->setVisible(!text.isEmpty());
    }

    // ---- the machine's side

    void loadPlaces()
    {
        QByteArray i = id.toUtf8();
        async(this, [i] { return take(anthem_files_places_json(i.constData())); }, [this](const QJsonObject &r) {
            places->menu()->clear();
            for (const auto &v : r["places"].toArray()) {
                const QString path = v.toObject()["path"].toString();
                // (the names are the library's)
                places->menu()->addAction(QStringLiteral("%1   %2").arg(v.toObject()["name"].toString(), path), this, [this, path] { go(path); });
            }
        });
    }

    // Shows a folder of the machine. `fallback`: if it cannot be read, the top folder instead (the folder remembered from last time).
    void go(const QString &path, bool fallback = false, const QString &mark = QString())
    {
        if (state != 2 || path.isEmpty())
            return;
        const quint64 mine = ++seq;
        note(tr("Reading %1 …").arg(path), false);
        QByteArray i = id.toUtf8(), p = path.toUtf8();
        async(this, [i, p] { return take(anthem_files_list_json(i.constData(), p.constData())); }, [this, mine, path, fallback, mark](const QJsonObject &r) {
            if (mine != seq || state != 2)
                return;
            if (!r["ok"].toBool()) {
                if (fallback && path != "/") {
                    go(QStringLiteral("/"));
                    return;
                }
                // what is shown stays; the reason stays readable under it
                remotePath->setText(model->folder);
                note(r["error"].toString(), true);
                return;
            }
            const QStringList kept = mark.isEmpty() && r["path"].toString() == model->folder ? remoteNames() : QStringList{mark};
            model->folder = r["path"].toString();
            model->set(r["entries"].toArray());
            remotePath->setText(model->folder);
            QSettings().setValue("files/remote-folder/" + id, model->folder);
            for (const QString &n : kept)
                if (int row = model->find(n); row >= 0)
                    remoteView->selectionModel()->select(model->index(row, 0), QItemSelectionModel::Select | QItemSelectionModel::Rows);
            const int shown = model->rowCount(), all = model->total();
            const QString count = shown == all ? files::many(all, tr("1 name"), tr("%1 names")) : tr("%1, %2 of them hidden").arg(files::many(all, tr("1 name"), tr("%1 names"))).arg(all - shown);
            note(count, false);
            enable();
            // how much room is left there
            QByteArray i = id.toUtf8(), p = model->folder.toUtf8();
            async(this, [i, p] { return take(anthem_files_do_json(i.constData(), "space", p.constData(), "")); }, [this, mine, count](const QJsonObject &r) {
                if (mine == seq && r["ok"].toBool() && r["total"].toDouble() > 0)
                    note(tr("%1 · %2 free of %3").arg(count, files::sizeText(r["free"].toDouble()), files::sizeText(r["total"].toDouble())), false);
            });
        });
    }

    QStringList remoteNames() const
    {
        QStringList names;
        for (const QModelIndex &i : remoteView->selectionModel()->selectedRows())
            names << model->row(i.row()).name;
        return names;
    }
    QStringList remoteSelection() const
    {
        QStringList paths;
        for (const QString &n : remoteNames())
            paths << files::joined(model->folder, n);
        return paths;
    }

    // One thing done to the machine's files; the folder is read again after it, and what went wrong is said.
    void act(const QByteArray &what, const QString &a, const QString &b, const QString &mark = QString())
    {
        QByteArray i = id.toUtf8(), pa = a.toUtf8(), pb = b.toUtf8();
        async(this, [i, what, pa, pb] { return take(anthem_files_do_json(i.constData(), what.constData(), pa.constData(), pb.constData())); }, [this, mark](const QJsonObject &r) {
            go(model->folder, false, mark);
            if (!r["ok"].toBool())
                QMessageBox::warning(this, tr("Files on the guest"), r["error"].toString());
        });
    }

    bool goodName(const QString &name)
    {
        if (name.isEmpty() || name == "." || name == ".." || name.contains('/') || name.contains(QChar(0))) {
            QMessageBox::warning(this, tr("Files on the guest"), tr("\"%1\" is not a valid name: it must not contain \"/\" or be \".\" or \"..\".").arg(name));
            return false;
        }
        return true;
    }

    void makeFolder()
    {
        if (state != 2 || model->folder.isEmpty())
            return;
        bool ok = false;
        QPointer<FilesPage> me(this);
        const QString folder = model->folder;
        const QString name = QInputDialog::getText(this, tr("New folder"), tr("Name of the new folder in %1 on the guest:").arg(folder), QLineEdit::Normal, tr("New folder"), &ok);
        if (me && ok && goodName(name))
            act("mkdir", files::joined(folder, name), QString(), name);
    }

    void renameSelected()
    {
        const QStringList names = remoteNames();
        if (state != 2 || names.size() != 1)
            return;
        bool ok = false;
        QPointer<FilesPage> me(this);
        const QString folder = model->folder;
        const QString name = QInputDialog::getText(this, tr("Rename"), tr("New name for \"%1\":").arg(names[0]), QLineEdit::Normal, names[0], &ok);
        if (me && ok && name != names[0] && goodName(name))
            act("rename", files::joined(folder, names[0]), files::joined(folder, name), name);
    }

    // Asks first - and counts first, so that the question can say how much a folder holds.
    void deleteSelected()
    {
        const QStringList paths = remoteSelection();
        if (state != 2 || paths.isEmpty())
            return;
        QByteArray i = id.toUtf8();
        note(tr("Counting items to delete…"), false);
        async(this, [i, paths] {
            double entries = 0;
            bool more = false;
            QString error;
            for (const QString &p : paths) {
                const QJsonObject r = take(anthem_files_do_json(i.constData(), "count", p.toUtf8().constData(), ""));
                if (!r["ok"].toBool())
                    error = r["error"].toString();
                entries += r["entries"].toDouble();
                more = more || r["more"].toBool();
            }
            return QJsonObject{{"entries", entries}, {"more", more}, {"error", error}};
        }, [this, paths](const QJsonObject &r) {
            note(QString(), false);
            if (!r["error"].toString().isEmpty()) {
                QMessageBox::warning(this, tr("Files on the guest"), r["error"].toString());
                return;
            }
            const int entries = int(r["entries"].toDouble());
            const QString what = paths.size() == 1 ? tr("\"%1\"").arg(paths[0]) : files::many(paths.size(), tr("the selected item"), tr("the %1 selected items"));
            QString text;
            if (entries <= paths.size())
                text = tr("Delete %1 from the guest?").arg(what);
            else if (r["more"].toBool())
                text = tr("Delete %1 from the guest, including everything in it - more than %2 files and folders?").arg(what).arg(entries);
            else
                text = tr("Delete %1 from the guest, including everything in it - %2 in total?").arg(what, files::many(entries, tr("1 file or folder"), tr("%1 files and folders")));
            QPointer<FilesPage> me(this);
            QMessageBox box(QMessageBox::Warning, tr("Delete"), text, QMessageBox::NoButton, this);
            box.setInformativeText(tr("This cannot be undone: the guest has no trash."));
            QPushButton *yes = box.addButton(tr("Delete"), QMessageBox::DestructiveRole);
            box.addButton(QMessageBox::Cancel);
            box.setDefaultButton(QMessageBox::Cancel);
            box.exec();
            if (!me || box.clickedButton() != yes)
                return;
            QByteArray i = id.toUtf8();
            async(this, [i, paths] {
                QStringList errors;
                for (const QString &p : paths) {
                    const QJsonObject r = take(anthem_files_do_json(i.constData(), "delete", p.toUtf8().constData(), ""));
                    if (!r["ok"].toBool())
                        errors << r["error"].toString();
                }
                return QJsonObject{{"error", errors.join('\n')}};
            }, [this](const QJsonObject &r) {
                go(model->folder);
                if (!r["error"].toString().isEmpty())
                    QMessageBox::warning(this, tr("Files on the guest"), tr("Some items could not be deleted. The guest reported:\n%1").arg(r["error"].toString()));
            });
        });
    }

    void copyPaths()
    {
        QStringList paths = remoteSelection();
        if (paths.isEmpty())
            paths << model->folder;
        QApplication::clipboard()->setText(paths.join('\n'));
    }

    // ---- this computer's side

    void localGo(const QString &path)
    {
        if (!path.isEmpty() && !QDir(path).exists()) {
            localPath->setText(QDir::toNativeSeparators(localFolder));
            return;
        }
        localFolder = path.isEmpty() ? QString() : QDir(path).absolutePath();
        localView->setRootIndex(fsm->index(localFolder));
        localView->clearSelection();
        localPath->setText(QDir::toNativeSeparators(localFolder));
        if (!localFolder.isEmpty())
            QSettings().setValue("files/local-folder", localFolder);
        enable();
    }
    QStringList localSelection() const
    {
        QStringList paths;
        for (const QModelIndex &i : localView->selectionModel()->selectedRows())
            paths << fsm->filePath(i);
        return paths;
    }
    void applyHidden()
    {
        fsm->setFilter(QDir::AllEntries | QDir::NoDotAndDotDot | (hidden->isChecked() ? QDir::Hidden | QDir::System : QDir::Filters()));
        model->setHidden(hidden->isChecked());
        if (state == 2 && !model->folder.isEmpty())
            note(model->rowCount() == model->total() ? files::many(model->total(), tr("1 name"), tr("%1 names")) : tr("%1, %2 of them hidden").arg(files::many(model->total(), tr("1 name"), tr("%1 names"))).arg(model->total() - model->rowCount()), false);
    }

    // ---- copies

    void uploadSelected()
    {
        if (state == 2 && !model->folder.isEmpty() && !localSelection().isEmpty())
            startCopy(true, localSelection(), model->folder);
    }
    void downloadSelected()
    {
        if (state == 2 && !localFolder.isEmpty() && !remoteSelection().isEmpty())
            startCopy(false, remoteSelection(), localFolder);
    }

    void startCopy(bool upload, const QStringList &sources, const QString &dest)
    {
        if (state != 2 || sources.isEmpty() || dest.isEmpty())
            return;
        Job j;
        j.upload = upload;
        j.dest = dest;
        j.copy = anthem_copy_start(id.toUtf8().constData(), upload, QJsonDocument(QJsonArray::fromStringList(sources)).toJson(QJsonDocument::Compact).constData(), dest.toUtf8().constData());
        for (const QString &s : sources) {
            auto *row = new QTreeWidgetItem(list);
            const QString name = upload ? QFileInfo(s).fileName() : s.section('/', -1);
            row->setText(0, name.isEmpty() ? s : name);
            row->setIcon(0, upload ? themed("go-next", QStyle::SP_ArrowRight) : themed("go-previous", QStyle::SP_ArrowLeft));
            row->setText(1, upload ? tr("to the guest: %1").arg(dest) : tr("to this computer: %1").arg(QDir::toNativeSeparators(dest)));
            row->setToolTip(0, s);
            row->setToolTip(1, row->text(1));
            row->setText(3, tr("Waiting"));
            auto *bar = new QProgressBar;
            bar->setRange(0, 1000);
            bar->setTextVisible(false);
            bar->setMaximumHeight(14);
            list->setItemWidget(row, 2, bar);
            j.rows << row;
            j.bars << bar;
            j.said << 0;
        }
        list->scrollToItem(j.rows.last());
        jobs.append(j);
        watchCopies();
    }

    void say(QTreeWidgetItem *row, const QString &text, bool bad)
    {
        row->setText(3, text);
        row->setToolTip(3, text);
        row->setForeground(3, bad ? QBrush(QColor(0xc0, 0x39, 0x2b)) : QBrush());
    }

    void watchCopies()
    {
        // (a question to the user is open: its copy waits, the others are looked at again when it is answered)
        if (questioning)
            return;
        double bytes = 0, total = 0;
        int running = 0;
        QString current;
        for (int n = 0; n < jobs.size(); n++) {
            if (!jobs[n].copy)
                continue;
            const QJsonObject s = take(anthem_copy_state_json(jobs[n].copy));
            const QJsonArray items = s["items"].toArray();
            const bool over = s["over"].toBool();
            const QString fatal = !s["error"].toString().isEmpty() ? s["error"].toString() : s["fatal"].toString();
            for (int k = 0; k < jobs[n].rows.size(); k++) {
                QTreeWidgetItem *row = jobs[n].rows[k];
                const QJsonObject it = items.at(k).toObject();
                const QString st = it["state"].toString();
                const double b = it["bytes"].toDouble(), bt = it["bytes_total"].toDouble();
                const int f = it["files"].toInt(), ft = it["files_total"].toInt(), skipped = it["skipped"].toInt();
                const QJsonArray errors = it["errors"].toArray(), notes = it["notes"].toArray();
                if (st != "failed" && st != "cancelled")     // (those keep how far they came)
                    jobs[n].bars[k]->setValue(bt > 0 ? int(1000 * b / bt) : st == "done" ? 1000 : 0);
                // what was not copied and why stays in the list, under its row
                for (int e = jobs[n].said[k]; e < errors.size() + notes.size(); e++) {
                    const bool bad = e < errors.size();
                    auto *child = new QTreeWidgetItem(row);
                    child->setFirstColumnSpanned(true);
                    child->setText(0, bad ? errors.at(e).toString() : notes.at(e - errors.size()).toString());
                    child->setToolTip(0, child->text(0));
                    child->setForeground(0, bad ? QBrush(QColor(0xc0, 0x39, 0x2b)) : QBrush(Qt::gray));
                    child->setFlags(Qt::ItemIsEnabled);
                    row->setExpanded(true);
                }
                // (notes come before the copying begins, errors after: counted together only once both are final)
                if (over || errors.size() + notes.size() < jobs[n].said[k])
                    jobs[n].said[k] = errors.size() + notes.size();
                else if (st == "waiting" || st.isEmpty())
                    jobs[n].said[k] = 0, qDeleteAll(row->takeChildren());
                else
                    jobs[n].said[k] = errors.size() + notes.size();
                const QString amount = ft > 0 ? tr("%1 of %2, file %3 of %4").arg(files::sizeText(b), files::sizeText(bt)).arg(qMin(f + skipped + 1, ft)).arg(ft) : QString();
                const QString tail = (skipped > 0 ? tr(", %1 skipped (already there)").arg(skipped) : QString()) + (notes.isEmpty() ? QString() : tr(", %1 skipped").arg(notes.size()));
                if (!fatal.isEmpty() && st != "done")
                    say(row, tr("Failed: %1").arg(fatal), true);
                else if (st == "failed")
                    say(row, tr("Failed (%1 copied): %2").arg(files::many(f, tr("1 file"), tr("%1 files")), errors.size() == 1 ? errors.at(0).toString() : tr("%1 items were not copied, listed below").arg(errors.size())), true);
                else if (st == "cancelled")
                    say(row, tr("Cancelled after %1").arg(files::many(f, tr("1 file"), tr("%1 files"))), true);
                else if (st == "skipped")
                    say(row, tr("Skipped (already there)"), false);
                else if (st == "done")
                    say(row, tr("Done: %1, %2").arg(files::many(f, tr("1 file"), tr("%1 files")), files::sizeText(b)) + tail, false);
                else if (st == "copying")
                    say(row, amount, false);
                else
                    say(row, s["phase"].toString() == "looking" ? tr("Preparing the copy…") : tr("Waiting"), false);
            }
            if (over) {
                if (s["cancelled"].toBool() && !s["left"].toString().isEmpty() && !jobs[n].rows.isEmpty()) {
                    auto *child = new QTreeWidgetItem(jobs[n].rows.last());
                    child->setFirstColumnSpanned(true);
                    child->setText(0, s["left"].toString());
                    child->setToolTip(0, child->text(0));
                    child->setFlags(Qt::ItemIsEnabled);
                    jobs[n].rows.last()->setExpanded(true);
                }
                anthem_copy_free(jobs[n].copy);
                jobs[n].copy = nullptr;
                // what it brought is to be seen
                if (jobs[n].upload && jobs[n].dest == model->folder)
                    go(model->folder);
                continue;
            }
            running++;
            bytes += s["bytes"].toDouble();
            total += s["bytes_total"].toDouble();
            if (current.isEmpty())
                current = s["current"].toString();
            if (!s["asking"].isNull() && !questioning) {
                ask(n, s["asking"].toObject());
                return;     // (the list may have changed under the question)
            }
        }
        int failed = 0;
        for (const Job &j : jobs)
            for (QTreeWidgetItem *row : j.rows)
                failed += row->foreground(3) != QBrush() ? 1 : 0;
        overall->setValue(running == 0 ? 0 : total > 0 ? int(1000 * bytes / total) : 0);
        overall->setEnabled(running > 0);
        const QString bad = failed ? tr(" · %1 failed").arg(failed) : QString();
        overallLabel->setText(running == 0 ? (jobs.isEmpty() ? tr("Drag files across, or use Upload and Download.") : tr("Nothing is being copied") + bad)
                              : tr("%1 of %2 · %3").arg(files::sizeText(bytes), files::sizeText(total), QFontMetrics(overallLabel->font()).elidedText(current, Qt::ElideLeft, 420)) + bad);
        cancel->setEnabled(running > 0);
        clear->setEnabled(running < jobs.size());
    }

    // A file that is there already: replace it, leave it, or stop - once or for all of this copy.
    void ask(int n, const QJsonObject &q)
    {
        questioning = true;
        anthem_copy *copy = jobs[n].copy;
        QPointer<FilesPage> me(this);
        QMessageBox box(QMessageBox::Question, tr("Already exists"), jobs[n].upload ? tr("The guest already has\n%1").arg(q["to"].toString()) : tr("This computer already has\n%1").arg(QDir::toNativeSeparators(q["to"].toString())),
                        QMessageBox::NoButton, this);
        box.setInformativeText(tr("Replace it with %1?").arg(jobs[n].upload ? QDir::toNativeSeparators(q["from"].toString()) : q["from"].toString()));
        QPushButton *replace = box.addButton(tr("Replace"), QMessageBox::AcceptRole);
        QPushButton *replaceAll = box.addButton(tr("Replace all"), QMessageBox::AcceptRole);
        QPushButton *skip = box.addButton(tr("Skip"), QMessageBox::RejectRole);
        QPushButton *skipAll = box.addButton(tr("Skip all"), QMessageBox::RejectRole);
        QPushButton *stop = box.addButton(tr("Stop the copy"), QMessageBox::DestructiveRole);
        box.setDefaultButton(skip);
        box.setEscapeButton(stop);
        box.exec();
        if (!me)
            return;     // (the window went, and the copies with it)
        QAbstractButton *b = box.clickedButton();
        anthem_copy_answer(copy, b == replace || b == replaceAll ? 0 : b == skip || b == skipAll ? 1 : 2, b == replaceAll || b == skipAll);
        Q_UNUSED(stop);
        questioning = false;
        // the answer has to arrive before the next look, or the same question is found again
        QThread::msleep(30);
    }

    void stopCopies()
    {
        for (Job &j : jobs)
            if (j.copy)
                anthem_copy_cancel(j.copy);
        for (Job &j : jobs)
            if (j.copy) {
                anthem_copy_free(j.copy);
                j.copy = nullptr;
            }
    }

    void cancelCopies()
    {
        QSet<QTreeWidgetItem *> marked;
        for (QTreeWidgetItem *i : list->selectedItems())
            marked << (i->parent() ? i->parent() : i);
        bool any = false;
        for (Job &j : jobs)
            if (j.copy)
                for (QTreeWidgetItem *row : j.rows)
                    any = any || marked.contains(row);
        for (Job &j : jobs) {
            if (!j.copy)
                continue;
            bool mine = !any;
            for (QTreeWidgetItem *row : j.rows)
                mine = mine || marked.contains(row);
            if (mine)
                anthem_copy_cancel(j.copy);
        }
    }

    void clearFinished()
    {
        for (int n = jobs.size() - 1; n >= 0; n--)
            if (!jobs[n].copy) {
                qDeleteAll(jobs[n].rows);
                jobs.removeAt(n);
            }
        watchCopies();
    }

    QString id, localFolder;
    AdbHold hold;                   // (the connection is kept while this page lives: terminal.h)
    bool machineOn = true;          // the machine runs, as the window knows it
    int state = 0;
    bool asking = false, questioning = false;
    quint64 seq = 0;
    QPushButton *connectButton, *cancel, *clear;
    QLabel *connectLabel, *remoteNote, *overallLabel;
    QAction *upload, *download, *newFolder, *rename, *remove, *copyPath;
    QCheckBox *hidden;
    QLineEdit *localPath, *remotePath;
    QToolButton *up, *reload, *places;
    files::LocalModel *fsm;
    files::RemoteModel *model;
    files::DropTree *localView, *remoteView;
    QProgressBar *overall;
    QTreeWidget *list;
    QList<Job> jobs;
};
