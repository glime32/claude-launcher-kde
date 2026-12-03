#!/bin/bash
# Remplace le sélecteur de bureaux de KDE par org.glime.bureaux (même aspect, plus le
# nombre de fenêtres Claude de chaque bureau dans une pastille), à la même place, et
# recharge le script KWin claude-bureaux qui lui envoie les fenêtres.
# Pour revenir en arrière : clic droit sur la barre, « Ajouter des composants graphiques »,
# « Gestionnaire de bureaux virtuels ».
set -e
ici=$(dirname "$(readlink -f "$0")")

if kpackagetool6 --type=Plasma/Applet -s org.glime.bureaux >/dev/null 2>&1; then
    kpackagetool6 --type=Plasma/Applet -u "$ici/plasmoid/org.glime.bureaux"
else
    kpackagetool6 --type=Plasma/Applet -i "$ici/plasmoid/org.glime.bureaux"
fi

kpackagetool6 --type=KWin/Script -u "$ici/kwin/claude-bureaux"
# le widget « Fenêtres Claude » lui-même : install.sh (il y remplace les chemins)

systemctl --user restart plasma-plasmashell
for _ in $(seq 20); do
    qdbus6 org.kde.plasmashell /PlasmaShell >/dev/null 2>&1 && break
    sleep 0.5
done
sleep 2
qdbus6 org.kde.plasmashell /PlasmaShell org.kde.PlasmaShell.evaluateScript '
for (const p of panels()) {
    const vieux = p.widgets("org.kde.plasma.pager");
    if (!vieux.length || p.widgets("org.glime.bureaux").length)
        continue;
    const i = vieux[0].index;
    const neuf = p.addWidget("org.glime.bureaux");
    neuf.index = i;
    vieux[0].remove();
}
for (const p of panels())
    print("Barre : " + p.widgets().map(w => w.type.replace("org.kde.plasma.", "").replace("org.glime.", "glime.")).join(", "));
'
# rechargé une fois le widget en place : il lui envoie les fenêtres dès son démarrage
qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.unloadScript claude-bureaux >/dev/null || true
qdbus6 org.kde.KWin /KWin reconfigure
echo
echo "Le sélecteur doit montrer une pastille violette sur chaque bureau qui a des fenêtres Claude."
