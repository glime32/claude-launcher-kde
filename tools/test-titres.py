#!/usr/bin/env python3
"""Short titles from Haiku, in a throwaway home with a fake claude.

    python3 tools/test-titres.py [work dir]      (built binaries in target/release)
"""
import json, os, pty, re, select, shutil, signal, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = os.path.join(ROOT, "target/release")
T = sys.argv[1] if len(sys.argv) > 1 else tempfile.mkdtemp(prefix="test-titres-")
HOME, RUN, STATE = f"{T}/home", f"{T}/run", f"{T}/state"
TITLES = f"{STATE}/claude-window/titres"
A, B, NEW = "aaaaaaaa-0000-4000-8000-000000000001", "bbbbbbbb-0000-4000-8000-000000000002", "cccccccc-0000-4000-8000-000000000003"
failures = 0


def report(name, ok, detail=""):
    global failures
    failures += not ok
    print(("OK    " if ok else "ÉCHEC ") + name + (f"  — {detail}" if detail else ""))


def write(path, text, mode=0o644):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write(text)
    os.chmod(path, mode)


def conv(sid, first, title_rec=None):
    lines = [{"type": "user", "message": {"role": "user", "content": first}, "cwd": HOME, "sessionId": sid},
             {"type": "assistant", "message": {"role": "assistant", "content": [{"type": "text", "text": "D'accord."}]}, "cwd": HOME}]
    if title_rec:
        lines.append(title_rec)
    write(f"{HOME}/.claude/projects/-test/{sid}.jsonl", "".join(json.dumps(l) + "\n" for l in lines))


def setup():
    shutil.rmtree(T, ignore_errors=True)
    os.makedirs(f"{HOME}/.local/bin")
    for b in ("claude-menu", "claude-hook", "claude-launcher", "claude-titre"):
        os.symlink(f"{BIN}/{b}", f"{HOME}/.local/bin/{b}")
    write(f"{HOME}/.config/claude-window/couleurs", "essai1 34,197,94\n")
    conv(A, "Peux-tu réparer la veille de mon portable qui plante depuis la mise à jour ?",
         {"type": "ai-title", "aiTitle": "Réparation de la veille du portable après mise à jour"})
    conv(B, "Révise avec moi la géométrie pour le CC1", {"type": "custom-title", "customTitle": "géo CC1"})
    # fake claude: -p = Haiku, answering from fake/reponse; otherwise an interactive session
    write(f"{T}/fake/claude", f"""#!/bin/bash
if [ "$1" = -p ]; then
  {{ printf 'appel'; printf ' [%s]' "$@"; echo; echo "variables=$(env | grep -c '^CLAUDE')"; }} >> {T}/appels.txt
  sleep 0.3
  cat {T}/reponse
  exit $(cat {T}/code)
fi
for i in $(seq 80); do sleep 0.1; done
""", 0o755)
    write(f"{T}/reponse", '{"titre": "Veille du portable", "sous_titre": "Réparer la mise en veille qui plante depuis la dernière mise à jour."}\n')
    write(f"{T}/code", "0")


def env(**extra):
    e = {"HOME": HOME, "XDG_RUNTIME_DIR": RUN, "XDG_STATE_HOME": STATE, "XDG_CACHE_HOME": f"{T}/cache",
         "PATH": f"{T}/fake:/usr/bin:/bin", "TERM": "xterm-256color", "CLAUDE_FRAME_COLOR": "essai1",
         "CLAUDE_FRAME_RGB": "34,197,94", "CLAUDE_CODE_ENTRYPOINT": "cli"}
    e.update(extra)
    return e


def calls():
    try:
        return open(f"{T}/appels.txt").read().count("appel")
    except OSError:
        return 0


def titles(sid):
    try:
        return json.load(open(f"{TITLES}/{sid}.json"))
    except (OSError, ValueError):
        return None


def wait_for(cond, seconds=5):
    end = time.time() + seconds
    while time.time() < end and not cond():
        time.sleep(0.1)
    return cond()


def strip(s):
    return re.sub(r"\x1b\[[0-9;]*m", "", s)


def hook(payload):
    subprocess.run([f"{BIN}/claude-hook", "travail"], input=json.dumps(payload).encode(), env=env(), stdout=subprocess.PIPE)


def leftovers():
    out = subprocess.run(["pgrep", "-af", T], capture_output=True, text=True).stdout.splitlines()
    return [l for l in out if "test-titres.py" not in l]


setup()
os.makedirs(f"{RUN}/claude-couleurs", exist_ok=True)

# background pass over existing conversations
subprocess.run([f"{BIN}/claude-titre", "--tout"], env=env())
report("passe de fond : un titre par conversation", titles(A) and titles(B) and calls() == 2, f"{calls()} appels")
log = open(f"{T}/appels.txt").read()
report("appel à Haiku sans session ni outils", all(f in log for f in ("[--model] [haiku]", "[--no-session-persistence]", "[--tools] []")), log.split("\n")[0][:120])
report("aucune variable CLAUDE_* transmise", re.findall(r"variables=(\d+)", log) == ["0", "0"], str(re.findall(r"variables=(\d+)", log)))
report("le premier message est envoyé", "réparer la veille" in log)
subprocess.run([f"{BIN}/claude-titre", "--tout"], env=env())
report("passe de fond : rien à refaire", calls() == 2, f"{calls()} appels")

menu = strip(subprocess.run([f"{BIN}/claude-menu", "list"], env=env(), capture_output=True, text=True).stdout)
report("menu : titre court de Haiku", "\tVeille du portable" in menu, menu.split("\n")[1][-40:])
report("menu : ton titre passe avant", "\tgéo CC1" in menu)
prev = strip(subprocess.run([f"{BIN}/claude-menu", "preview", A], env=env(FZF_PREVIEW_COLUMNS="60"), capture_output=True, text=True).stdout)
report("aperçu : sous-titre sous le titre", prev.startswith("Veille du portable\nRéparer la mise en veille"), prev[:90].replace("\n", " | "))

# first prompt of a new conversation, through the hook
hook({"hook_event_name": "UserPromptSubmit", "session_id": NEW, "prompt": "Donne des titres courts à mes conversations"})
report("hook : titre demandé dès le premier message", wait_for(lambda: titles(NEW) is not None) and calls() == 3, f"{calls()} appels")
hook({"hook_event_name": "UserPromptSubmit", "session_id": NEW, "prompt": "et un sous-titre"})
hook({"hook_event_name": "PostToolUse", "session_id": "dddddddd-0000-4000-8000-000000000004", "tool_response": "UserPromptSubmit"})
hook({"hook_event_name": "UserPromptSubmit", "session_id": "eeeeeeee-0000-4000-8000-000000000005", "prompt": "/model"})
time.sleep(1)
report("hook : pas de second appel, ni pour un outil ou une commande /", calls() == 3, f"{calls()} appels")

# failures
write(f"{T}/code", "1")
conv("ffffffff-0000-4000-8000-000000000006", "Premier essai hors ligne")
conv("ffffffff-0000-4000-8000-000000000007", "Second essai hors ligne")
subprocess.run([f"{BIN}/claude-titre", "--tout"], env=env())
report("hors ligne : rien d'enregistré, la passe s'arrête au premier échec",
       calls() == 4 and titles("ffffffff-0000-4000-8000-000000000006") is None, f"{calls()} appels")
write(f"{T}/code", "0")
write(f"{T}/reponse", "Je ne peux pas.\n")
subprocess.run([f"{BIN}/claude-titre", "--tout"], env=env())
t6 = titles("ffffffff-0000-4000-8000-000000000006")
report("réponse illisible : gardée vide, pas redemandée", t6 == {"titre": "", "sous_titre": ""}, str(t6))

# window bar: Haiku's title replaces « Nouvelle conversation » / Claude's own title
conv("99999999-0000-4000-8000-000000000009", "Une conversation sans titre court")
pid, fd = pty.fork()
if pid == 0:
    os.execve(f"{BIN}/claude-launcher", ["claude-launcher"], env(CLAUDE_RESUME_SID="99999999-0000-4000-8000-000000000009"))
out, start, wrote = b"", time.time(), False
while time.time() - start < 6:
    r, _, _ = select.select([fd], [], [], 0.05)
    if r:
        try:
            out += os.read(fd, 65536)
        except OSError:
            break
    if not wrote and time.time() - start > 1:
        write(f"{TITLES}/99999999-0000-4000-8000-000000000009.json", '{"titre": "Titre court", "sous_titre": "x"}')
        wrote = True
os.kill(pid, signal.SIGKILL)
os.waitpid(pid, 0)
bar = [t.decode() for t in re.findall(rb"\x1b\]2;([^\x07]*)\x07", out)]
report("barre : le titre court arrive dans les 3 s", bar[-1:] == ["Titre court"], str(bar))
subprocess.run(["pkill", "-f", f"{T}/fake/claude"])

time.sleep(0.5)
left = leftovers()
report("aucun processus restant", not left, str(left))
print("tout est bon" if failures == 0 else f"{failures} échec(s)")
sys.exit(failures != 0)
