// Konsole plugin, only in Claude windows (CLAUDE_FRAME_COLOR is set): a box at the right
// end of the title bar. A click checks or unchecks the window's conversation
// (claude-focus --cocher); the box shows ☑ while $RUN/<color>.coche exists, nothing
// while the window is still on its menu (no .session yet). A contour-N window also gets
// its number in a badge at the left end of the bar.
//
// COCHE_ESSAI=folder: after showing the box, saves the window before and after a click
// there, presses Ctrl+Z in the terminal (claude.keytab turns it into Ctrl+_), then quits
// (tests, offscreen).

#include <QApplication>
#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QFileInfo>
#include <QFileSystemWatcher>
#include <QFontMetricsF>
#include <QMouseEvent>
#include <QPainter>
#include <QPainterPath>
#include <QProcess>
#include <QTabBar>
#include <QTimer>

namespace
{

const QColor violet(0x61, 0x00, 0x8a);
const QColor violetSurvol(0x8a, 0x3c, 0xff);

// COCHE_JOURNAL=file: what the plugin sees and when (ms since Konsole started)
void journal(const QString &texte)
{
    static const QString chemin = qEnvironmentVariable("COCHE_JOURNAL");
    if (chemin.isEmpty()) {
        return;
    }
    QFile f(chemin);
    if (f.open(QIODevice::Append | QIODevice::Text)) {
        static QElapsedTimer depuis;
        if (!depuis.isValid()) {
            depuis.start();
        }
        f.write(QStringLiteral("%1 %2\n").arg(depuis.elapsed()).arg(texte).toUtf8());
    }
}

class Etat : public QObject
{
    Q_OBJECT
public:
    explicit Etat(const QString &color, QObject *parent)
        : QObject(parent)
    {
        dossier = qEnvironmentVariable("XDG_RUNTIME_DIR") + QStringLiteral("/claude-couleurs");
        fichierSession = dossier + QLatin1Char('/') + color + QStringLiteral(".session");
        fichierCoche = dossier + QLatin1Char('/') + color + QStringLiteral(".coche");
        // created, removed or renamed files only: not the state written every second
        connect(&veille, &QFileSystemWatcher::directoryChanged, this, &Etat::relire);
        relire();
    }

    bool conversation = false;
    bool coche = false;

    void basculer()
    {
        const QString outil = QDir::homePath() + QStringLiteral("/.local/bin/claude-focus");
        QProcess::startDetached(outil, {QStringLiteral("--cocher"), QString::number(QCoreApplication::applicationPid())});
    }

Q_SIGNALS:
    void change();

private:
    void relire()
    {
        if (veille.directories().isEmpty() && QFileInfo::exists(dossier)) {
            veille.addPath(dossier);
        }
        const bool c = QFileInfo::exists(fichierSession);
        const bool k = QFileInfo::exists(fichierCoche);
        if (c != conversation || k != coche) {
            conversation = c;
            coche = k;
            journal(QStringLiteral("conversation=%1 coche=%2 veille=%3").arg(c).arg(k).arg(veille.directories().size()));
            Q_EMIT change();
        }
    }

    QString dossier, fichierSession, fichierCoche;
    QFileSystemWatcher veille;
};

class Case : public QWidget
{
public:
    Case(QTabBar *barre, Etat *etat)
        : QWidget(barre)
        , barre(barre)
        , etat(etat)
    {
        setObjectName(QStringLiteral("claude-coche"));
        setCursor(Qt::PointingHandCursor);
        setAttribute(Qt::WA_Hover);
        barre->installEventFilter(this);
        connect(etat, &Etat::change, this, &Case::suivre);
        suivre();
    }

protected:
    bool eventFilter(QObject *, QEvent *event) override
    {
        if (event->type() == QEvent::Resize || event->type() == QEvent::Show) {
            placer();
        }
        return false;
    }

    void paintEvent(QPaintEvent *) override
    {
        // between the tab's 2 px top border and Claude's state stripe, which Konsole draws
        // 4 px high at the tab bar's font height + 6 (DetachableTabBar::paintEvent)
        const qreal bande = barre->fontMetrics().height() + 6;
        const qreal haut = 2, bas = bande - 2;
        const qreal cote = qRound((bas - haut) * 0.86);
        const QRectF boite(width() - 2 - 14 - cote, haut + (bas - haut - cote) / 2, cote, cote);
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        QRectF fond = boite.adjusted(-6, -2, 6, 2); // a long title goes under it, not the stripe
        fond.setTop(qMax(fond.top(), haut));
        fond.setBottom(qMin(fond.bottom(), bande - 1));
        p.fillRect(fond, Qt::black);
        QPen trait(underMouse() ? violetSurvol : violet, qMax(1.6, cote / 8));
        trait.setCapStyle(Qt::RoundCap);
        trait.setJoinStyle(Qt::RoundJoin);
        p.setPen(trait);
        p.drawRoundedRect(boite, cote * 0.2, cote * 0.2);
        if (etat->coche) {
            trait.setWidthF(qMax(2.0, cote / 6.5));
            p.setPen(trait);
            QPainterPath v;
            v.moveTo(boite.left() + cote * 0.24, boite.top() + cote * 0.52);
            v.lineTo(boite.left() + cote * 0.43, boite.top() + cote * 0.71);
            v.lineTo(boite.left() + cote * 0.78, boite.top() + cote * 0.30);
            p.drawPath(v);
        }
    }

    void mousePressEvent(QMouseEvent *event) override
    {
        if (event->button() == Qt::LeftButton) {
            etat->basculer();
        }
        event->accept();
    }

    // kept from the tab bar: no tab rename on double click, no tab drag
    void mouseDoubleClickEvent(QMouseEvent *event) override { event->accept(); }
    void mouseReleaseEvent(QMouseEvent *event) override { event->accept(); }
    void mouseMoveEvent(QMouseEvent *event) override { event->accept(); }

private:
    void suivre()
    {
        setVisible(etat->conversation);
        placer();
        update();
        journal(QStringLiteral("case visible=%1 en %2,%3 %4×%5")
                    .arg(isVisible())
                    .arg(x())
                    .arg(y())
                    .arg(width())
                    .arg(height()));
    }

    // a wide click area: the right end of the bar, about four times its height
    void placer()
    {
        const int h = barre->height();
        const int w = qMin(barre->width() / 3, qMax(h * 4, 120));
        setGeometry(barre->width() - w, 0, w, h);
        raise();
    }

    QTabBar *barre;
    Etat *etat;
};

// Windows opened once every color is taken (contour-N): their number in a badge at the
// left end of the bar, in the frame color, darker while the window isn't focused.
class Numero : public QWidget
{
public:
    Numero(QTabBar *barre, const QString &numero)
        : QWidget(barre)
        , barre(barre)
        , numero(numero)
    {
        setObjectName(QStringLiteral("claude-numero"));
        setAttribute(Qt::WA_TransparentForMouseEvents);
        const QStringList rgb = qEnvironmentVariable("CLAUDE_FRAME_RGB").split(QLatin1Char(','));
        if (rgb.size() == 3) {
            couleur = QColor(rgb[0].toInt(), rgb[1].toInt(), rgb[2].toInt());
        }
        barre->installEventFilter(this);
        barre->window()->installEventFilter(this);
        placer();
        show();
    }

protected:
    bool eventFilter(QObject *, QEvent *event) override
    {
        if (event->type() == QEvent::Resize || event->type() == QEvent::Show) {
            placer();
        } else if (event->type() == QEvent::ActivationChange) {
            update();
        }
        return false;
    }

    void paintEvent(QPaintEvent *) override
    {
        // between the tab's 2 px top border and Claude's state stripe, like the box
        const qreal bande = barre->fontMetrics().height() + 6;
        const qreal haut = 2, bas = bande - 2;
        const qreal cote = qRound(bas - haut);
        QFont police = font();
        police.setBold(true);
        police.setPixelSize(qRound(cote * 0.72));
        const qreal large = qMax(cote, QFontMetricsF(police).horizontalAdvance(numero) + cote * 0.55);
        const QRectF pastille(2 + 10, haut + (bas - haut - cote) / 2, large, cote);
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        QRectF fond = pastille.adjusted(-6, -2, 6, 2); // a long title goes under it, not the stripe
        fond.setTop(qMax(fond.top(), haut));
        fond.setBottom(qMin(fond.bottom(), bande - 1));
        p.fillRect(fond, Qt::black);
        p.setPen(Qt::NoPen);
        p.setBrush(window()->isActiveWindow() ? couleur : couleur.darker(133));
        p.drawRoundedRect(pastille, cote * 0.22, cote * 0.22);
        p.setFont(police);
        p.setPen(Qt::black);
        p.drawText(pastille, Qt::AlignCenter, numero);
    }

private:
    void placer()
    {
        const int h = barre->height();
        setGeometry(0, 0, qMin(barre->width() / 4, h * 3), h);
        raise();
    }

    QTabBar *barre;
    QString numero;
    QColor couleur{0xa8, 0x55, 0xf7};
};

void essai(QTabBar *barre, const QString &dossier)
{
    auto sauver = [barre, dossier](const QString &nom) {
        barre->window()->grab().save(dossier + QLatin1Char('/') + nom);
        auto *c = barre->findChild<QWidget *>(QStringLiteral("claude-coche"));
        QFile infos(dossier + QStringLiteral("/infos.txt"));
        if (infos.open(QIODevice::Append | QIODevice::Text)) {
            const QRect g = c ? c->geometry() : QRect();
            infos.write(QStringLiteral("%1 barre=%2x%3 case=%4,%5 %6x%7 visible=%8\n")
                            .arg(nom)
                            .arg(barre->width())
                            .arg(barre->height())
                            .arg(g.x())
                            .arg(g.y())
                            .arg(g.width())
                            .arg(g.height())
                            .arg(c && c->isVisible())
                            .toUtf8());
        }
    };
    QTimer::singleShot(1500, barre, [=] {
        sauver(QStringLiteral("avant.png"));
        if (auto *c = barre->findChild<QWidget *>(QStringLiteral("claude-coche"))) {
            const QPointF centre(c->width() - 30, c->height() / 2.0);
            QMouseEvent appui(QEvent::MouseButtonPress, centre, c->mapToGlobal(centre), Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
            QApplication::sendEvent(c, &appui);
        }
        for (QWidget *w : QApplication::allWidgets()) {
            if (w->inherits("Konsole::TerminalDisplay")) {
                QKeyEvent ctrlZ(QEvent::KeyPress, Qt::Key_Z, Qt::ControlModifier, QStringLiteral("\x1a"));
                QApplication::sendEvent(w, &ctrlZ);
                break;
            }
        }
    });
    QTimer::singleShot(2500, barre, [=] {
        sauver(QStringLiteral("apres.png"));
        QCoreApplication::quit();
    });
}

class Accroche : public QObject
{
public:
    explicit Accroche(const QString &color, QObject *parent)
        : QObject(parent)
        , etat(new Etat(color, this))
    {
        // On Wayland the bar is often already shown when Konsole loads the plugin: its Show
        // event is gone, so look for it too.
        for (const int ms : {0, 500, 2000}) {
            QTimer::singleShot(ms, this, [this, ms] {
                int barres = 0;
                for (QWidget *w : QApplication::allWidgets()) {
                    if (auto *b = qobject_cast<QTabBar *>(w)) {
                        barres++;
                        journal(QStringLiteral("recherche %1 ms : barre visible=%2 parent=%3")
                                    .arg(ms)
                                    .arg(b->isVisible())
                                    .arg(b->parent() ? QString::fromLatin1(b->parent()->metaObject()->className()) : QStringLiteral("aucun")));
                        if (b->isVisible()) {
                            accrocher(b);
                        }
                    }
                }
                if (!barres) {
                    journal(QStringLiteral("recherche %1 ms : aucune barre").arg(ms));
                }
            });
        }
    }

protected:
    bool eventFilter(QObject *object, QEvent *event) override
    {
        if (event->type() == QEvent::Show) {
            accrocher(qobject_cast<QTabBar *>(object));
        }
        return false;
    }

private:
    void accrocher(QTabBar *barre)
    {
        if (!barre || !barre->parent() || !barre->parent()->inherits("Konsole::TabbedViewContainer")
            || barre->findChild<QWidget *>(QStringLiteral("claude-coche"))) {
            return;
        }
        journal(QStringLiteral("case ajoutée (barre %1×%2)").arg(barre->width()).arg(barre->height()));
        new Case(barre, etat);
        const QString couleur = qEnvironmentVariable("CLAUDE_FRAME_COLOR");
        if (couleur.startsWith(QStringLiteral("contour-"))) {
            new Numero(barre, couleur.mid(8));
        }
        const QString dossier = qEnvironmentVariable("COCHE_ESSAI");
        if (!dossier.isEmpty()) {
            essai(barre, dossier);
        }
    }

    Etat *etat;
};

}

namespace
{
// Not a static inside the constructor: GCC makes such a variable one symbol for the whole
// process (STB_GNU_UNIQUE), shared with any other plugin whose class has the same name,
// and the first plugin loaded then kept the other one off.
bool installe = false;
}

class GreffonCoche : public QObject
{
    Q_OBJECT
    Q_PLUGIN_METADATA(IID "org.glime.coche" FILE "coche.json")
public:
    GreffonCoche()
    {
        const QString color = qEnvironmentVariable("CLAUDE_FRAME_COLOR");
        journal(QStringLiteral("greffon créé (%1, déjà=%2)").arg(color, installe ? QStringLiteral("oui") : QStringLiteral("non")));
        if (installe || color.isEmpty()) {
            return;
        }
        if (auto *app = qobject_cast<QApplication *>(QCoreApplication::instance())) {
            app->installEventFilter(new Accroche(color, app));
            installe = true;
        }
    }
};

#include "coche.moc"
