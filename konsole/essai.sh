#!/bin/sh
# Essai hors écran du greffon dans un vrai Konsole, avec le style d'une fenêtre Claude :
# la case est là quand la fenêtre a une conversation, un clic appelle claude-focus --cocher
# et ☑ s'affiche ; Ctrl+Z arrive en Ctrl+_ (claude.keytab). Rien n'apparaît à l'écran ;
# les images restent dans le dossier d'essai.
#   sh essai.sh build/coche-26.08.so [dossier]
set -e
so=$(readlink -f "$1")
T=${2:-$(mktemp -d -t essai-coche-XXXXXX)}
conf=$HOME/.config/claude-window
rm -rf "$T"
mkdir -p "$T/plugins/konsoleplugins" "$T/data/konsole" "$T/home/.local/bin" "$T/home/.local/share" "$T/run/claude-couleurs" "$T/config" "$T/sortie"
cp "$so" "$T/plugins/konsoleplugins/"
cp "$(dirname "$(readlink -f "$0")")/claude.keytab" "$T/data/konsole/"
ln -s "$HOME/.local/share/fonts" "$T/home/.local/share/fonts"
[ -f "$HOME/.config/kdeglobals" ] && cp "$HOME/.config/kdeglobals" "$T/config/"
cat > "$T/home/.local/bin/claude-focus" <<EOF
#!/bin/sh
echo "\$*" >> "$T/appels"
touch "$T/run/claude-couleurs/essai.coche"
EOF
chmod +x "$T/home/.local/bin/claude-focus"
echo 11111111-1111-4111-8111-111111111111 > "$T/run/claude-couleurs/essai.session"

env -i HOME="$T/home" PATH=/usr/bin:/bin XDG_RUNTIME_DIR="$T/run" XDG_CONFIG_HOME="$T/config" \
    XDG_STATE_HOME="$T/state" XDG_CACHE_HOME="$T/cache" XDG_DATA_HOME="$HOME/.local/share" \
    XDG_DATA_DIRS="$T/data:/usr/share" \
    XDG_CONFIG_DIRS="$conf/defaults:/etc/xdg" DBUS_SESSION_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" \
    LANG="${LANG:-fr_FR.UTF-8}" QT_QPA_PLATFORM=offscreen QT_SCALE_FACTOR=1.6 QT_PLUGIN_PATH="$T/plugins" \
    CLAUDE_FRAME_COLOR=essai COCHE_ESSAI="$T/sortie" \
    timeout 25 konsole --separate -stylesheet="$conf/style-orange.qss" --hide-toolbars --show-tabbar \
    --notransparency -p ColorScheme=ClaudeOLED -p "Font=JetBrains Mono,10.5,-1,5,400,0,0,0,0,0,0,0,0,0,0,1" \
    -p LocalTabTitleFormat=%w -p RemoteTabTitleFormat=%w -p KeyBindings=claude \
    -e sh -c 'printf "\033]2;✓ Opus 5.5 · high │ Révision maths ✓\007"; stty raw -echo
              dd bs=1 count=1 2>/dev/null | od -An -tx1 > "$0"; sleep 20' "$T/octet" >"$T/konsole.log" 2>&1 || true

ok=1
grep -q "visible=1" "$T/sortie/infos.txt" 2>/dev/null || { echo "ÉCHEC case absente"; ok=0; }
grep -q -- "--cocher" "$T/appels" 2>/dev/null || { echo "ÉCHEC le clic n'a pas appelé claude-focus"; ok=0; }
octet=$(tr -d ' \n' < "$T/octet" 2>/dev/null)
[ "$octet" = 1f ] || { echo "ÉCHEC Ctrl+Z envoie « $octet » au lieu de 1f (Ctrl+_)"; ok=0; }
cat "$T/sortie/infos.txt" 2>/dev/null
echo "images : $T/sortie/avant.png $T/sortie/apres.png"
[ $ok = 1 ] && echo "essai réussi" || { tail -5 "$T/konsole.log"; exit 1; }
