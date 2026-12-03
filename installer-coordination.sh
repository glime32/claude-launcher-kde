#!/bin/bash
# Installe la couleur de la coordination côté bureau : raccourci Meta+Maj+C, script KWin
# des bureaux (noms par place, Meta+Maj+Q pour les coins), widget de la barre 1.6.
set -e
ici=$(dirname "$(readlink -f "$0")")

sed "s|/home/glime|$HOME|g" "$ici/applications/claude-coordination.desktop" > ~/.local/share/applications/claude-coordination.desktop
kbuildsycoca6 >/dev/null 2>&1

if kpackagetool6 --type=KWin/Script -s claude-bureaux >/dev/null 2>&1; then
    kpackagetool6 --type=KWin/Script -u "$ici/kwin/claude-bureaux"
else
    kpackagetool6 --type=KWin/Script -i "$ici/kwin/claude-bureaux"
fi
kwriteconfig6 --file kwinrc --group Plugins --key claude-bureauxEnabled true
qdbus6 org.kde.KWin /KWin reconfigure

# le widget de la barre lui-même : install.sh (il y remplace les chemins)
systemctl --user restart plasma-plasmashell

sleep 3
echo
echo "Bureaux : $(busctl --user get-property org.kde.KWin /VirtualDesktopManager org.kde.KWin.VirtualDesktopManager desktops | grep -o '"Bureau [0-9]*"' | tr -d '"' | paste -sd, -)"
echo "Essaie Meta+Maj+C (coordination devant) et Meta+Maj+Q (Claude dans les coins)."
