#!/bin/sh
# Compile le greffon « coche » de Konsole (case à cocher des fenêtres Claude) et l'installe,
# avec la table de touches claude.keytab (Ctrl+Z = annuler).
#   sh konsole/construire.sh            compile, essaie hors écran, installe dans ~/.local/lib/qt6/plugins
#   sh konsole/construire.sh --essai    compile et essaie seulement
#   sh konsole/construire.sh --retirer  enlève le greffon installé
# Konsole ignore un greffon dont la version ne commence pas comme la sienne : on en
# fabrique un pour la version installée et un pour chacune des deux suivantes.
# Seules les fenêtres Claude ouvertes après l'installation ont la case.
set -e
cd "$(dirname "$(readlink -f "$0")")"
dest=$HOME/.local/lib/qt6/plugins/konsoleplugins
moc=/usr/lib/qt6/moc
b=build

if [ "$1" = "--retirer" ]; then
    rm -f "$dest"/coche-*.so "$HOME/.local/share/konsole/claude.keytab"
    echo "Greffon et table de touches retirés (les Konsole déjà ouvertes le gardent jusqu'à leur fermeture)."
    exit 0
fi

actuelle=$(konsole --version | awk '{print $2}' | cut -d. -f1,2)
an=${actuelle%.*}
mois=${actuelle#*.}
suivante() {
    case "$mois" in
    04) mois=08 ;;
    08) mois=12 ;;
    *) mois=04; an=$((an + 1)) ;;
    esac
}
versions=$actuelle
suivante; versions="$versions $an.$mois"
suivante; versions="$versions $an.$mois"

cflags=$(pkg-config --cflags Qt6Widgets)
libs=$(pkg-config --libs Qt6Widgets)
rm -rf "$b"
for v in $versions; do
    mkdir -p "$b/$v"
    printf '{ "KPlugin": { "Name": "Case à cocher des fenêtres Claude", "Version": "%s.0" } }\n' "$v" > "$b/$v/coche.json"
    $moc -I "$b/$v" coche.cpp -o "$b/$v/coche.moc"
    g++ -O2 -fPIC -shared -std=c++17 -Wall -Wextra $cflags -I "$b/$v" coche.cpp -o "$b/coche-$v.so" $libs
done

sh essai.sh "$b/coche-$actuelle.so" "$PWD/$b/essai"
[ "$1" = "--essai" ] && exit 0

mkdir -p "$dest"
rm -f "$dest"/coche-*.so
for v in $versions; do
    install -m 644 "$b/coche-$v.so" "$dest/"
done
mkdir -p "$HOME/.local/share/konsole"
install -m 644 claude.keytab "$HOME/.local/share/konsole/claude.keytab"
echo "Installé dans $dest : $versions, et la table de touches claude.keytab"
