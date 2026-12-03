#!/bin/bash
# Windows put back in their place after a reopening, with a real KWin (nested, without a
# screen) and real Konsoles, in a throwaway home and on a private D-Bus: nothing shows up
# on the desktop. Built binaries in target/release.
#
#   tools/test-placement.sh
#
# 8 windows reopen at once on 4 desktops, as at login. Then KWin is made to send two of
# them back to its own spot: essai-vert once, essai-bleu again and again. Then 4 new
# windows open at once on desktop 1, where 3 quarters are free.

ROOT=$(cd "$(dirname "$0")/.." && pwd)
if [ -z "$TEST_PLACEMENT_BUS" ]; then
    T=$(mktemp -d -t test-placement-XXXXXX)
    cat > "$T/bus.conf" <<'EOF'
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <auth>EXTERNAL</auth>
  <policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy>
</busconfig>
EOF
    # no service activation: no portal left behind on a bus that is gone
    TEST_PLACEMENT_BUS=1 T=$T timeout -k 3 75 nice -n 10 dbus-run-session --config-file="$T/bus.conf" -- "$0" < /dev/null
    code=$?
    if [ $code = 0 ]; then case $T in */test-placement-??????) rm -rf -- "$T" ;; esac; fi
    exit $code
fi

H=$T/home
RUN=$T/run
REC=$H/.local/state/claude-window/fenetres
COLORS="bleu cyan jaune lime orange rose rouge vert"
mkdir -p "$H/.local/bin" "$H/.config" "$REC" "$H/.local/share" "$H/.claude/projects/-essai"
mkdir -m 700 -p "$RUN"
for b in claude-window claude-launcher claude-hook claude-menu claude-focus; do ln -s "$ROOT/target/release/$b" "$H/.local/bin/$b"; done
printf '#!/bin/bash\nexec -a "$0" sleep 40\n' > "$H/.local/bin/claude"
chmod +x "$H/.local/bin/claude"
cp -r ~/.config/claude-window "$H/.config/"
: > "$H/.config/claude-window/couleurs"
for c in $COLORS; do
    echo "essai-$c 59,130,246" >> "$H/.config/claude-window/couleurs"
    cp ~/.config/claude-window/style-$c.qss "$H/.config/claude-window/style-essai-$c.qss"
done
for n in 1 2 3 4; do
    echo "essai-n$n 160,98,45" >> "$H/.config/claude-window/couleurs"
    cp ~/.config/claude-window/style-marron.qss "$H/.config/claude-window/style-essai-n$n.qss"
done
cp ~/.config/kwinrc ~/.config/kwinrulesrc ~/.config/konsolerc "$H/.config/"
# none of the KWin scripts (keep-rapide, palmguard…) may run in a nested KWin: they act on the real desktop
sed -i '/^\[Plugins\]/,/^\[/s/Enabled=true$/Enabled=false/' "$H/.config/kwinrc"
sed -i 's/^Order=/Order=essai,/' "$H/.config/kwinrulesrc"
printf '\n[essai]\nDescription=essai\ndecorationpolicy=none\ndecorationpolicyrule=2\nwmclass=claude-code-essai\nwmclassmatch=2\n' >> "$H/.config/kwinrulesrc"
cp ~/.local/state/konsolestaterc "$H/.local/state/"
cp -r ~/.local/share/konsole "$H/.local/share/"
desk() { sed -n "/^\[Desktops\]/,/^\[/s/^Id_$1=//p" "$H/.config/kwinrc"; }

i=0
while read -r c x y d; do
    i=$((i + 1))
    sid=$(printf '%08d-0000-4000-8000-000000000000' $i)
    printf '{"type":"user","message":{"role":"user","content":"Essai %s"},"cwd":"%s","sessionId":"%s"}\n' "$c" "$H" "$sid" \
        > "$H/.claude/projects/-essai/$sid.jsonl"
    printf '%s\nfini\n{"desktops":["%s"],"full":false,"h":561.875,"maxh":false,"maxv":false,"w":900.0,"x":%s,"y":%s}\n' \
        "$sid" "$(desk "$d")" "$x" "$y" > "$REC/essai-$c"
done <<EOF
bleu 0.0 0.0 1
cyan 0.0 0.0 4
jaune 0.0 0.0 3
lime 900.0 0.0 3
orange 900.0 0.0 2
rose 0.0 563.0 3
rouge 900.0 563.0 3
vert 900.0 563.0 1
EOF

export HOME=$H XDG_RUNTIME_DIR=$RUN PATH=$H/.local/bin:$PATH
unset XDG_CONFIG_HOME XDG_STATE_HOME XDG_DATA_HOME XDG_CACHE_HOME WAYLAND_DISPLAY DISPLAY CLAUDE_FRAME_COLOR CLAUDE_KONSOLE_PID CLAUDE_REPRISE
kwin_wayland --virtual --width 1800 --height 1125 --no-lockscreen --no-global-shortcuts --no-kactivities --socket wl-essai \
    < /dev/null > "$T/kwin.log" 2>&1 &
KW=$!
for k in $(seq 50); do [ -S "$RUN/wl-essai" ] && break; sleep 0.1; done
sleep 0.5
export WAYLAND_DISPLAY=wl-essai QT_QPA_PLATFORM=wayland

t0=$(date +%s%N)
ms() { echo $(( ($(date +%s%N) - t0) / 1000000 )); }
at() { while [ "$(ms)" -lt "$1" ]; do sleep 0.1; done; }
R=$RUN/claude-couleurs
pid_of() { head -1 "$R/essai-$1" 2>/dev/null; }
kwin_spot() { sed -n 2p "$R/essai-$1.place-kwin" 2>/dev/null; }
now() { timeout 3 claude-focus --place "$(pid_of "$1")" 2>/dev/null | jq -c '[.x,.y]'; }
recorded() { sed -n 3p "$REC/essai-$1" 2>/dev/null | jq -c '[.x,.y]' 2>/dev/null; }
hook() {
    echo '{"hook_event_name":"Stop","last_assistant_message":"essai"}' |
        CLAUDE_FRAME_COLOR=essai-$1 CLAUDE_KONSOLE_PID=$(pid_of "$1") CLAUDE_REPRISE=1 claude-hook fini
}
declare -A want
for c in $COLORS; do want[$c]=$(recorded "$c"); done

claude-window --reprise < /dev/null > /dev/null 2>&1
(
    while [ ! -s "$R/essai-vert.place-kwin" ]; do sleep 0.05; done
    sleep 1.5
    timeout 3 claude-focus --placer "$(pid_of vert)" "$(kwin_spot vert)"
) &
(
    while [ ! -s "$R/essai-bleu.place-kwin" ]; do sleep 0.05; done
    for k in $(seq 40); do timeout 3 claude-focus --placer "$(pid_of bleu)" "$(kwin_spot bleu)"; sleep 0.4; done
) &
(at 7000; hook bleu) &
(at 12500; timeout 3 claude-focus --placer "$(pid_of cyan)" '{"x":900,"y":563,"w":900,"h":561.875,"desktops":[]}'; hook cyan) &

failures=0
check() {
    if [ "$2" = "$3" ]; then echo "OK    $1"; else echo "ÉCHEC $1  — $2 au lieu de $3"; failures=$((failures + 1)); fi
}
at 17000
for c in jaune lime orange rose rouge; do
    check "$c remise à sa place" "$(now "$c")" "${want[$c]}"
    check "$c : place enregistrée inchangée" "$(recorded "$c")" "${want[$c]}"
done
check "vert renvoyée une fois par KWin : remise quand même" "$(now vert)" "${want[vert]}"
check "vert : place enregistrée inchangée" "$(recorded vert)" "${want[vert]}"
check "bleu laissée par KWin à son endroit" "$(now bleu)" "$(kwin_spot bleu | jq -c '[.x,.y]')"
check "bleu : cet endroit n'est pas enregistré (hook ni relevé)" "$(recorded bleu)" "${want[bleu]}"
check "cyan déplacée à la main : enregistrée" "$(recorded cyan)" "[900.0,563.0]"
log=$H/.local/state/claude-launcher.log
check "journal : vert remise en 2 essais" "$(grep -c 'remise à sa place 900.0,563.0 .*(KWin.*2 essais)' "$log")" 1
check "journal : bleu pas restée" "$(grep -c 'pas restée à sa place' "$log")" 1

for n in 1 2 3 4; do claude-window < /dev/null > /dev/null 2>&1 & done
at 31000
check "fenêtres neuves : les 3 quarts libres du bureau 1" \
    "$(for n in 1 2 3 4; do now "n$n"; done | grep -v '^\[[4-8]' | sort | tr '\n' ' ')" "[0.0,0.0] [0.0,563.0] [900.0,0.0] "
check "4e fenêtre neuve laissée au centre" "$(grep -c 'aucun quart libre' "$log")" 1
check "journal : 3 fenêtres neuves restées dans leur quart" "$(grep -c 'fenêtre neuve mise dans un quart libre' "$log")" 3

pkill -f "$H/" 2>/dev/null
sleep 0.5
kill $KW 2>/dev/null
wait 2>/dev/null
check "aucun processus restant" "$(pgrep -f "$H/" | wc -l)$(kill -0 $KW 2>/dev/null && echo ' + KWin')" 0
[ $failures = 0 ] && echo "tout est bon" || echo "$failures échec(s), dossier : $T"
exit $failures
