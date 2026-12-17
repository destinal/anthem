// SPDX-License-Identifier: MIT
// "Straight into shared pages" against "rendered on the card, then copied": both halves drawn from the shared
// pages
#include <QApplication>
#include <QHBoxLayout>
#include <QKeyEvent>
#include <QLabel>
#include <QMutex>
#include <QPainter>
#include <QPushButton>
#include <QThread>
#include <QVBoxLayout>
#include <QElapsedTimer>
#include <QTimer>
#include <algorithm>
#include <atomic>
#include <cstring>
#include <deque>
#include <functional>
#include <vector>
static std::atomic<bool> failed{false};
extern "C" {
void core_init(void);
double core_frame(int path, double time, double layers, int small);
const uint8_t *core_pages(int path);
}
enum { W = 1920, H = 1080 };
static std::atomic<int> wantLayers{5};
static std::atomic<bool> small{false}, stop{false};
struct Half {
    QImage img{W / 2, H / 2, QImage::Format_RGB32};
    QString text;
};
static Half shown[2];
static QMutex lock;

static void halve(const uint8_t *from, QImage &to) {
    for (int y = 0; y < H / 2; y++) {
        const uint8_t *a = from + size_t(y) * 2 * W * 4, *b = a + W * 4;
        uint8_t *o = to.scanLine(y);
        for (int x = 0; x < W / 2; x++)
            for (int c = 0; c < 4; c++)
                o[x * 4 + c] = (a[x * 8 + c] + a[x * 8 + 4 + c] + b[x * 8 + c] + b[x * 8 + 4 + c] + 2) >> 2;
    }
}

class Work : public QThread {
  public:
    std::function<void()> ready;
    void run() override {
        core_init();
        QElapsedTimer clock;
        clock.start();
        double layers = wantLayers, last = 0, fpsAt = 0;
        int frames = 0, fps = 0;
        std::deque<double> ms[2];
        bool frozen[2] = {};
        QImage back[2] = {QImage(W / 2, H / 2, QImage::Format_RGB32),
                          QImage(W / 2, H / 2, QImage::Format_RGB32)};
        int bad = 0;
        bool wasSmall = false;
        while (!stop) {
            const double t = clock.nsecsElapsed() / 1e9, dt = t - last;
            last = t;
            const double want = wantLayers;
            layers += std::clamp(want - layers, -dt * 3, dt * 3);
            const bool s = small;
            if (s != wasSmall) {
                wasSmall = s;
                ms[0].clear();
                ms[1].clear();
            }
            if (s)
                layers = want;
            double sum = 0;
            for (int p = 0; p < 2; p++)
                if (!frozen[p]) {
                    const double g = core_frame(p, t, layers, s);
                    if (g < 0) {
                        failed = true;
                        frozen[0] = frozen[1] = true;
                        break;
                    }
                    ms[p].push_back(g);
                    if (ms[p].size() > 45)
                        ms[p].pop_front();
                    sum += g;
                }
            if (!frozen[0] && !frozen[1]) {
                const uint8_t *a = core_pages(0), *b = core_pages(1);
                size_t n = 0;
                if (memcmp(a, b, size_t(W) * H * 4))
                    for (size_t i = 0; i < size_t(W) * H * 4; i++)
                        n += abs(a[i] - b[i]) > 2;
                if (n > 200) {
                    failed = true;
                    frozen[0] = true;
                    bad = int(n);
                }
            }
            for (int p = 0; p < 2; p++)
                if (!frozen[p])
                    halve(core_pages(p), back[p]);
            frames++;
            if (t - fpsAt >= 1) {
                fps = qRound(frames / (t - fpsAt));
                frames = 0;
                fpsAt = t;
            }
            {
                QMutexLocker l(&lock);
                for (int p = 0; p < 2; p++) {
                    if (!frozen[p])
                        std::swap(shown[p].img, back[p]);
                    double m = 0;
                    if (!ms[p].empty()) {
                        std::vector<double> v(ms[p].begin(), ms[p].end());
                        std::nth_element(v.begin(), v.begin() + v.size() / 2, v.end());
                        m = v[v.size() / 2];
                    }
                    shown[p].text =
                        frozen[p] ? QString(bad ? "Stopped at its last good picture: %1 channels came out "
                                                  "different from the other half"
                                                : "Stopped: the graphics card gave an error")
                                        .arg(bad)
                                  : QString("%1 ms of graphics card time per frame  (alone: up to %2 "
                                            "frames/s)  ·  %3 frames/s here  ·  %4")
                                        .arg(m, 0, 'f', 2)
                                        .arg(m > 0 ? qRound(1000 / m) : 0)
                                        .arg(fps)
                                        .arg(s           ? QString("small update over a still picture")
                                             : want == 1 ? QString("1 layer + blur pane")
                                                         : QString("%1 layers + blur pane").arg(int(want)));
                }
            }
            ready();
            const double used = (clock.nsecsElapsed() / 1e9 - t) * 1e3,
                         period = std::max(1000 / 60.0, sum / .7);
            if (used < period)
                usleep(useconds_t((period - used) * 1000));
            if (frozen[0] && frozen[1])
                return;
        }
    }
    static void usleep(unsigned long us) { QThread::usleep(us); }
    using useconds_t = unsigned long;
};

class View : public QWidget {
  public:
    int p;
    explicit View(int n) : p(n) {
        setMinimumSize(480, 270);
        setAttribute(Qt::WA_OpaquePaintEvent);
    }
    QSize sizeHint() const override { return {W / 2, H / 2}; }
    void paintEvent(QPaintEvent *) override {
        QPainter g(this);
        g.setRenderHint(QPainter::SmoothPixmapTransform);
        g.fillRect(rect(), palette().window());
        QSizeF s(W, H);
        s.scale(size(), Qt::KeepAspectRatio);
        QMutexLocker l(&lock);
        g.drawImage(QRectF(QPointF((width() - s.width()) / 2, (height() - s.height()) / 2), s), shown[p].img);
    }
};

class Window : public QWidget {
  public:
    View *v[2];
    QLabel *l[2];
    QList<QPushButton *> b;
    Work work;
    Window() {
        setWindowTitle("Drawing into shared memory: directly, or with one copy");
        auto *all = new QVBoxLayout(this);
        QVBoxLayout *c[2];
        auto *halves = new QHBoxLayout;
        const char *title[] = {"Drawn straight into the shared memory",
                               "Drawn on the graphics card, then copied"};
        for (int p = 0; p < 2; p++) {
            c[p] = new QVBoxLayout;
            auto *t = new QLabel(QString("<b>%1</b>").arg(title[p]));
            l[p] = new QLabel("starting");
            v[p] = new View(p);
            c[p]->addWidget(t);
            c[p]->addWidget(v[p], 1);
            c[p]->addWidget(l[p]);
            halves->addLayout(c[p], 1);
            shown[p].img.fill(QColor(60, 78, 110));
        }
        auto *row = new QHBoxLayout;
        const QPair<QString, int> k[] = {
            {"1 layer  (1)", 1}, {"5 layers  (5)", 5}, {"10 layers  (0)", 10}, {"Small update  (S)", -1}};
        for (const auto &x : k) {
            auto *q = new QPushButton(x.first);
            q->setCheckable(true);
            q->setFocusPolicy(Qt::NoFocus);
            connect(q, &QPushButton::clicked, this, [this, n = x.second] { pick(n); });
            row->addWidget(q);
            b << q;
        }
        row->addStretch();
        row->addWidget(new QLabel("1920x1080 each, shown at half size. Both are read back from the shared "
                                  "memory and take turns, so they run at the same rate."));
        all->addLayout(halves, 1);
        all->addLayout(row);
        mark();
        work.ready = [this] {
            QMetaObject::invokeMethod(
                this,
                [this] {
                    for (int p = 0; p < 2; p++) {
                        v[p]->update();
                        QMutexLocker g(&lock);
                        if (l[p]->text() != shown[p].text && !l[p]->property("held").toBool()) {
                            l[p]->setText(shown[p].text);
                            l[p]->setProperty("held", true);
                            QTimer::singleShot(400, l[p], [x = l[p]] { x->setProperty("held", false); });
                        }
                    }
                },
                Qt::QueuedConnection);
        };
        work.start();
    }
    ~Window() override {
        stop = true;
        work.wait();
    }
    void pick(int n) {
        if (n < 0)
            small = !small;
        else
            wantLayers = n;
        mark();
    }
    void mark() {
        b[0]->setChecked(wantLayers == 1);
        b[1]->setChecked(wantLayers == 5);
        b[2]->setChecked(wantLayers == 10);
        b[3]->setChecked(small);
    }
    void keyPressEvent(QKeyEvent *e) override {
        switch (e->key()) {
        case Qt::Key_1:
            pick(1);
            break;
        case Qt::Key_5:
            pick(5);
            break;
        case Qt::Key_0:
            pick(10);
            break;
        case Qt::Key_S:
            pick(-1);
            break;
        default:
            QWidget::keyPressEvent(e);
        }
    }
};

int main(int argc, char **argv) {
    QApplication a(argc, argv);
    Window w;
    w.resize(1960, 680);
    w.show();
    // DEMO_PLAY="SECONDS 1|5|10|s|shot FILE|quit;...": for tests without a screen
    for (const QString &s : qEnvironmentVariable("DEMO_PLAY").split(';', Qt::SkipEmptyParts)) {
        const QStringList p = s.split(' ', Qt::SkipEmptyParts);
        if (p.size() < 2 || (p[1] == "shot" && p.size() < 3))
            return 2;
        QTimer::singleShot(int(p[0].toDouble() * 1000), &w, [&w, &a, p] {
            if (p[1] == "quit")
                a.quit();
            else if (p[1] == "shot") {
                if (!w.grab().save(p[2])) failed = true;
                printf("%s | %s\n", qPrintable(w.l[0]->text()), qPrintable(w.l[1]->text()));
                fflush(stdout);
            } else
                w.pick(p[1] == "s" ? -1 : p[1].toInt());
        });
    }
    int result = a.exec();
    stop = true;
    w.work.wait();
    return failed ? 1 : result;
}
