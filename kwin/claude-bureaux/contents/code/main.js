// Desktops are named after their place, so that removing one doesn't leave two « Bureau 5 ».
function renumeroter() {
    workspace.desktops.forEach((d, i) => {
        const nom = "Bureau " + (i + 1);
        if (d.name !== nom)
            d.name = nom;
    });
}

function claude(w) {
    return String(w.resourceClass).startsWith("claude-code-") && !w.minimized && w.normalWindow
        && (w.onAllDesktops || w.desktops.some(d => d.id === workspace.currentDesktop.id));
}

// The Claude windows of the desktop shown go to the free quarters, the one on top first;
// a window already in a quarter stays there, unless another one above it has the same
// quarter: then it goes to a free one too. Those left over don't move.
function coins() {
    const fenetres = workspace.stackingOrder.filter(claude).reverse();
    if (!fenetres.length)
        return;
    const a = workspace.clientArea(KWin.MaximizeArea, fenetres[0]);
    const lw = Math.round(a.width / 2), th = Math.round(a.height / 2);
    const quarts = [
        {x: a.x, y: a.y, width: lw, height: th},
        {x: a.x + lw, y: a.y, width: a.width - lw, height: th},
        {x: a.x, y: a.y + th, width: lw, height: a.height - th},
        {x: a.x + lw, y: a.y + th, width: a.width - lw, height: a.height - th},
    ];
    const marge = Math.round(Math.min(lw, th) / 8);
    const dans = (w, q) => {
        const g = w.frameGeometry;
        return Math.abs(g.x - q.x) <= marge && Math.abs(g.y - q.y) <= marge
            && Math.abs(g.width - q.width) <= marge && Math.abs(g.height - q.height) <= marge;
    };
    const pris = new Set();
    const aRanger = [];
    for (const w of fenetres) {
        const q = quarts.find(q => dans(w, q));
        if (q && !pris.has(q))
            pris.add(q);
        else
            aRanger.push(w);
    }
    const libres = quarts.filter(q => !pris.has(q));
    for (const w of aRanger) {
        if (!libres.length)
            break;
        if (w.fullScreen)
            w.fullScreen = false;
        w.setMaximize(false, false);
        w.frameGeometry = libres.shift();
    }
}

workspace.desktopsChanged.connect(renumeroter);
renumeroter();
registerShortcut("claude-coins", "Fenêtres Claude dans les coins libres", "Meta+Shift+Q", coins);

// The org.glime.bureaux widget draws the desktops: where each window is, and how many
// Claude windows each desktop has. Sent through its settings, at most every half second.
let envoye = "";

function etat() {
    const ecran = workspace.activeScreen.geometry;
    const b = {};
    for (const d of workspace.desktops)
        b[d.id] = {n: 0, f: []};
    for (const w of workspace.stackingOrder) {
        if (w.minimized || w.skipPager || !(w.normalWindow || w.dialog))
            continue;
        const g = w.frameGeometry;
        const place = [g.x - ecran.x, g.y - ecran.y, g.width, g.height, w.active ? 1 : 0];
        const claude = String(w.resourceClass).startsWith("claude-code-");
        for (const d of (w.onAllDesktops ? workspace.desktops : w.desktops)) {
            if (!b[d.id])
                continue;
            b[d.id].f.push(place);
            if (claude)
                b[d.id].n++;
        }
    }
    return JSON.stringify({l: ecran.width, h: ecran.height, b: b});
}

function envoyer() {
    const texte = etat();
    if (texte === envoye)
        return;
    envoye = texte;
    callDBus("org.kde.plasmashell", "/PlasmaShell", "org.kde.PlasmaShell", "evaluateScript",
        "const t = " + JSON.stringify(texte) + ";\n"
        + "for (const p of panels()) for (const w of p.widgets(\"org.glime.bureaux\")) {"
        + " w.currentConfigGroup = [\"General\"]; w.writeConfig(\"etat\", t); }");
}

const attente = new QTimer();
attente.singleShot = true;
attente.interval = 500;
attente.timeout.connect(envoyer);
function plusTard() {
    if (!attente.active)
        attente.start();
}

function suivre(w) {
    w.frameGeometryChanged.connect(plusTard);
    w.minimizedChanged.connect(plusTard);
    w.desktopsChanged.connect(plusTard);
}

workspace.windowList().forEach(suivre);
workspace.windowAdded.connect(w => { suivre(w); plusTard(); });
workspace.windowRemoved.connect(plusTard);
workspace.windowActivated.connect(plusTard);
workspace.desktopsChanged.connect(plusTard);
workspace.screensChanged.connect(plusTard);
plusTard();
